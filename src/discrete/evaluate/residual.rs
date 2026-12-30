//! Bounded continuation for one closed evaluation after origin eviction.

use super::*;
use crate::discrete::{
    AdvanceInput, AdvanceResult, AtomSlotIdentity, ExecutionBindingIdentity, ExecutionCloseError,
    ExecutionClosure, ExecutionError, ExecutionLimits, ExecutionRollbackError, ExecutionStream,
    ExecutionUndo, PreparedPropertyKey,
};
use tl_syntax::formula::discrete::DiscreteExtent;

#[path = "residual/checkpoint.rs"]
mod checkpoint;
pub use checkpoint::{
    ResidualCheckpointHeader, ResidualCheckpointInput, ResidualRestoreError, ResidualRestoreHost,
    ResidualRestoreRequest, RESIDUAL_CHECKPOINT_V2,
};

/// First executable instruction set for discrete residuals.
pub const RESIDUAL_PROGRAM_V1: u16 = 1;

/// A TL-owned residual instruction from an admitted property.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResidualInstruction {
    /// Existential reduction over inclusive visit offsets from the origin.
    ///
    /// Missing and conflicting cells use the binding's shared completions.
    /// Explicit finite closure supplies false beyond the last observation.
    ExistsOverPositions {
        /// Original single slot in the prepared read order.
        atom: AtomSlotIdentity,
        /// Inclusive lower visit offset.
        start: u64,
        /// Inclusive upper visit offset.
        end: u64,
    },
    /// Universal safety over the observed prefix of an infinite origin binding.
    ForAllOpenPositions {
        /// Original single slot in the prepared read order.
        atom: AtomSlotIdentity,
    },
}

impl ResidualInstruction {
    const fn is_open_prefix(self) -> bool {
        matches!(self, Self::ForAllOpenPositions { .. })
    }

    const fn atom(self) -> AtomSlotIdentity {
        match self {
            Self::ExistsOverPositions { atom, .. } | Self::ForAllOpenPositions { atom } => atom,
        }
    }

    const fn window(self) -> (u64, Option<u64>) {
        match self {
            Self::ExistsOverPositions { start, end, .. } => (start, Some(end)),
            Self::ForAllOpenPositions { .. } => (0, None),
        }
    }

    fn admits_stream(self, stream: ExecutionStream) -> bool {
        matches!(stream.extent, DiscreteExtent::Open { .. })
            && (!self.is_open_prefix() || stream.cutoff.is_none())
    }

    fn reduction_cell(self, cell: AtomCell) -> (Option<bool>, Option<DiscreteEvaluationReason>) {
        let (known, reason) = residual_cell(cell);
        // A known false is an extension-stable existential witness in the
        // complement. Carry and validate the same witness pair in that polarity.
        (known.map(|value| value ^ self.is_open_prefix()), reason)
    }
}

/// Executable residual program bound to the exact original prepared property.
#[derive(Clone, Copy, Debug)]
pub struct ResidualProgram<'plan, 'graph> {
    property: PreparedProperty<'plan, 'graph>,
    instruction: ResidualInstruction,
}

impl<'plan, 'graph> PreparedProperty<'plan, 'graph> {
    /// Lowers an admitted bounded future or open safety origin to its program.
    ///
    /// Returns no program for properties outside the supported residual class.
    ///
    /// Implements: FR-044-AC-13
    pub fn residual_program(self) -> Option<ResidualProgram<'plan, 'graph>> {
        let graph = self.plan.graph;
        if !matches!(graph.extent(), DiscreteExtent::Open { .. }) {
            return None;
        }
        let node = |index| {
            usize::try_from(index)
                .ok()
                .and_then(|index| graph.nodes().get(index))
        };
        let (operand, window) = match node(self.root())?.kind {
            DiscreteNodeKind::Future { interval, operand }
                if graph.profile() != DiscreteProfile::InfiniteTraceV1 =>
            {
                let end = interval.end?;
                end.checked_sub(interval.start)?.checked_add(1)?;
                (operand, Some((interval.start, end)))
            }
            DiscreteNodeKind::Globally { interval, operand }
                if cfg!(feature = "infinite-trace")
                    && graph.profile() == DiscreteProfile::InfiniteTraceV1
                    && interval.start == 0
                    && interval.end.is_none() =>
            {
                (operand, None)
            }
            _ => return None,
        };
        let DiscreteNodeKind::Atom { slot } = node(operand)?.kind else {
            return None;
        };
        if self.plan.read_order.as_slice() != [slot] {
            return None;
        }
        let atom = graph
            .atom_slots()
            .get(usize::try_from(slot).ok()?)?
            .identity();
        Some(ResidualProgram {
            property: self,
            instruction: match window {
                Some((start, end)) => ResidualInstruction::ExistsOverPositions { atom, start, end },
                None => ResidualInstruction::ForAllOpenPositions { atom },
            },
        })
    }
}

impl<'plan, 'graph> ResidualProgram<'plan, 'graph> {
    /// Returns the executable instruction-set version.
    pub const fn version(self) -> u16 {
        RESIDUAL_PROGRAM_V1
    }

    /// Returns the original prepared property identity.
    pub const fn property_key(self) -> PreparedPropertyKey {
        self.property.key()
    }

    /// Returns the TL-issued instruction, with source slot and distance semantics.
    pub const fn instruction(self) -> ResidualInstruction {
        self.instruction
    }

    /// Opens one bounded execution with the caller's original binding.
    pub fn start<H: ExecutionHost, Activation>(
        self,
        binding: ExecutionBindingIdentity,
        stream: ExecutionStream,
        execution_limits: ExecutionLimits,
        activation: Activation,
        limits: ResidualLimits,
        host: &mut H,
    ) -> Result<ResidualExecution<'plan, 'graph, Activation>, ResidualError<H::Payload>> {
        ResidualExecution::start(
            self,
            binding,
            stream,
            execution_limits,
            activation,
            limits,
            host,
        )
    }
}

/// Physical retention allowances owned by the caller of a residual.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResidualLimits {
    /// Detail selected before binding. It cannot change during execution.
    pub detail: ResidualDetail,
    /// Maximum retained candidate evidence keys in ordered-support mode.
    pub max_evidence_keys: u64,
    /// Maximum bytes in one caller-held undo, including the displaced row.
    pub max_undo_bytes: u64,
}

/// Supporting evidence selected for one residual binding.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ResidualDetail {
    /// Report the outcome, reason and decisive key without collecting support.
    #[default]
    OutcomeOnly,
    /// Retain and return all original ordered candidate keys.
    OrderedSupport,
}

/// A residual evaluation and the original supporting-detail selection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResidualSettlement<P> {
    /// Outcome, diagnostics and any requested supporting keys.
    pub evaluation: DiscreteEvaluationBatch<P>,
    /// Distinguishes omitted support from an explicitly requested empty list.
    pub detail: ResidualDetail,
    /// First known-false observation that establishes an open safety breach.
    pub concrete_breach: Option<AtomCellKey>,
}

impl<P> std::ops::Deref for ResidualSettlement<P> {
    type Target = DiscreteEvaluationBatch<P>;

    fn deref(&self) -> &Self::Target {
        &self.evaluation
    }
}

/// A closed settlement and its undo, if closure was committed.
pub type ResidualCloseOutcome<P> = (ResidualSettlement<P>, Option<ResidualUndo>);

/// Structural view of the continuation staged by one observed visit.
///
/// Witness fields use the selected instruction's existential polarity: a
/// true observation for bounded future, a false observation for open safety.
/// The property and binding keys identify this view for diagnostics. Scalar
/// key equality does not authorize execution, rollback or settlement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ResidualSuccessor {
    /// The identity of the original admitted property.
    pub property: PreparedPropertyKey,
    /// The original execution binding.
    pub binding: ExecutionBindingIdentity,
    /// Metadata of this original observed visit.
    pub position: CarriedPosition,
    /// Positional offset of this visit from the first visit.
    pub offset: u64,
    /// First known witness within the window, if one has been observed.
    pub first_witness: Option<AtomCellKey>,
    /// First observed candidate that could be a witness in a completion.
    pub first_possible_witness: Option<AtomCellKey>,
    /// First reason retained for the observed window.
    pub reason: Option<DiscreteEvaluationReason>,
    /// Number of observed unknowns, saturated at the completion-count overflow threshold.
    pub observed_unknowns: usize,
}

/// The current reversible advancement, with any concrete open-safety breach.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResidualAdvance {
    /// Result of visiting the caller's position.
    pub visit: AdvanceResult,
    /// Original atom and position when this observed visit is known false.
    /// Discard it if the returned advance handle is rolled back.
    pub concrete_breach: Option<AtomCellKey>,
    /// One successor for an observed visit, none otherwise. This view is
    /// provisional until the host commits the corresponding advance.
    pub successor: Option<ResidualSuccessor>,
}

/// Refusal to admit, stage or close a residual.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResidualError<P> {
    /// This property is outside the opt-in residual execution class.
    UnsupportedProperty,
    /// The first visit does not start at the original binding origin.
    OriginMismatch,
    /// There is no origin visit to evaluate.
    MissingAnchor,
    /// The original execution has no committed explicit closure.
    StillOpen,
    /// The execution owner refused the append or initialization.
    Execution(ExecutionError<P>),
    /// The execution owner refused explicit closure.
    Close(ExecutionCloseError<P>),
    /// A structural evaluation refusal occurred before settlement.
    Evaluation(DiscreteEvaluationError),
    /// The retained support allowance is exhausted.
    EvidenceLimit,
    /// The undo allowance is exhausted.
    UndoLimit,
    /// Retention size arithmetic or allocation failed.
    Allocation,
    /// The execution owner refused to undo a staged operation.
    Rollback(ExecutionRollbackError),
}

impl<P> From<ExecutionError<P>> for ResidualError<P> {
    fn from(error: ExecutionError<P>) -> Self {
        Self::Execution(error)
    }
}

impl<P> From<ExecutionCloseError<P>> for ResidualError<P> {
    fn from(error: ExecutionCloseError<P>) -> Self {
        Self::Close(error)
    }
}

#[derive(Clone, Copy, Debug)]
struct Continuation {
    anchor: Option<CarriedPosition>,
    unknowns: usize,
    lower: UnaryReduction,
    upper: UnaryReduction,
    lower_ordinal: Option<u64>,
    upper_ordinal: Option<u64>,
}

/// An opaque handle for one mutation of the original binding and continuation.
#[derive(Debug)]
#[must_use]
pub struct ResidualUndo {
    execution: ExecutionUndo,
    prior: Continuation,
    evidence_len: usize,
}

/// One caller-identified origin activation of a bounded positional future atom.
#[derive(Debug)]
pub struct ResidualExecution<'plan, 'graph, Activation> {
    execution: ExecutionState<'plan, 'graph>,
    activation: Activation,
    instruction: ResidualInstruction,
    continuation: Continuation,
    evidence: Option<Vec<AtomCellKey>>,
    limits: ResidualLimits,
}

impl<'plan, 'graph, Activation> ResidualExecution<'plan, 'graph, Activation> {
    /// Opens an opt-in residual on the original prepared property and binding.
    pub fn new<H: ExecutionHost>(
        property: PreparedProperty<'plan, 'graph>,
        binding: ExecutionBindingIdentity,
        stream: ExecutionStream,
        execution_limits: ExecutionLimits,
        activation: Activation,
        limits: ResidualLimits,
        host: &mut H,
    ) -> Result<Self, ResidualError<H::Payload>> {
        property
            .residual_program()
            .ok_or(ResidualError::UnsupportedProperty)?
            .start(binding, stream, execution_limits, activation, limits, host)
    }

    fn start<H: ExecutionHost>(
        program: ResidualProgram<'plan, 'graph>,
        binding: ExecutionBindingIdentity,
        stream: ExecutionStream,
        execution_limits: ExecutionLimits,
        activation: Activation,
        limits: ResidualLimits,
        host: &mut H,
    ) -> Result<Self, ResidualError<H::Payload>> {
        if !program.instruction.admits_stream(stream) {
            return Err(ResidualError::UnsupportedProperty);
        }
        let storage = ResidualStorage::for_instruction(program.instruction, limits)?;
        let execution = ExecutionState::new_bounded(
            program.property,
            binding,
            stream,
            execution_limits,
            host,
            false,
        )
        .map_err(ResidualError::Execution)?;
        let evidence = storage.allocate(limits.detail)?;
        Ok(Self {
            execution,
            activation,
            instruction: program.instruction,
            continuation: Continuation {
                anchor: None,
                unknowns: 0,
                lower: UnaryReduction::new(true),
                upper: UnaryReduction::new(true),
                lower_ordinal: None,
                upper_ordinal: None,
            },
            evidence,
            limits,
        })
    }

    /// Lends the opaque original caller activation.
    pub const fn activation(&self) -> &Activation {
        &self.activation
    }

    /// Lends the original execution state, including its authenticated row owner.
    pub const fn execution(&self) -> &ExecutionState<'plan, 'graph> {
        &self.execution
    }

    /// Stages one ordered original visit and retains only the continuation facts.
    ///
    /// Implements: FR-044-AC-13
    pub fn advance<H: ExecutionHost>(
        &mut self,
        input: AdvanceInput,
        host: &mut H,
    ) -> Result<(AdvanceResult, Option<ResidualUndo>), ResidualError<H::Payload>> {
        self.advance_with_breach(input, host)
            .map(|(advance, undo)| (advance.visit, undo))
    }

    /// Stages one visit and reports its known-false open-safety observation.
    ///
    /// Implements: FR-044-AC-16, FR-114-AC-3
    pub fn advance_with_breach<H: ExecutionHost>(
        &mut self,
        input: AdvanceInput,
        host: &mut H,
    ) -> Result<(ResidualAdvance, Option<ResidualUndo>), ResidualError<H::Payload>> {
        let ordinal = self.execution.usage().positions;
        #[cfg(feature = "infinite-trace")]
        if self.instruction.is_open_prefix() && (input.closes_loop || input.loop_start.is_some()) {
            return Err(ExecutionError::InvalidLoopClosure.into());
        }
        let (start, end) = self.instruction.window();
        let in_window = ordinal >= start && end.is_none_or(|end| ordinal <= end);
        let evidence_len = self.evidence.as_ref().map_or(0, Vec::len);
        let prior = self.continuation;
        let origin = self.execution.stream.origin;
        let limits = self.limits;
        let (visit, undo) = self.execution.advance_inner(
            self.execution.property,
            input,
            true,
            |displaced_cells| {
                if prior.anchor.is_none() && input.position != origin {
                    return Err(ResidualError::OriginMismatch);
                }
                if in_window
                    && limits.detail == ResidualDetail::OrderedSupport
                    && evidence_len as u64 >= limits.max_evidence_keys
                {
                    return Err(ResidualError::EvidenceLimit);
                }
                check_residual_undo(limits, displaced_cells)
            },
            host,
        )?;
        let Some(mut undo) = undo else {
            return Ok((
                ResidualAdvance {
                    visit,
                    concrete_breach: None,
                    successor: None,
                },
                None,
            ));
        };
        // The admitted class supplies one observed cell. Keep fail-closed
        // rollback if that invariant is broken by an execution change.
        let (position, concrete_breach) = match self.observe(ordinal, in_window) {
            Ok(observation) => observation,
            Err(error) => {
                self.execution
                    .rollback(&mut undo)
                    .map_err(ResidualError::Rollback)?;
                return Err(error);
            }
        };
        Ok((
            ResidualAdvance {
                visit,
                concrete_breach,
                successor: (visit == AdvanceResult::Observed).then_some(ResidualSuccessor {
                    property: self.execution.property_key(),
                    binding: self.execution.binding(),
                    position,
                    offset: ordinal,
                    first_witness: self.continuation.lower.decisive,
                    first_possible_witness: self.continuation.upper.decisive,
                    reason: self.continuation.lower.reason,
                    observed_unknowns: self.continuation.unknowns,
                }),
            },
            Some(ResidualUndo {
                execution: undo,
                prior,
                evidence_len,
            }),
        ))
    }

    fn observe<P>(
        &mut self,
        ordinal: u64,
        in_window: bool,
    ) -> Result<(CarriedPosition, Option<AtomCellKey>), ResidualError<P>> {
        let Some((row, [Some(cell)])) = self.execution.carry_row(self.execution.len - 1) else {
            return Err(ResidualError::UnsupportedProperty);
        };
        let (known, reason) = self.instruction.reduction_cell(*cell);
        // Counts above 63 all have the identical completion refusal.
        self.continuation.unknowns =
            (self.continuation.unknowns + usize::from(known.is_none())).min(u64::BITS as usize);
        self.continuation.anchor.get_or_insert(row);
        if in_window {
            let key = AtomCellKey {
                position: row.position,
                slot: self.instruction.atom(),
            };
            self.continuation
                .lower
                .observe(known.unwrap_or(false), true, reason, Some(key), false);
            self.continuation
                .upper
                .observe(known.unwrap_or(true), true, reason, Some(key), false);
            if known == Some(true) {
                self.continuation.lower_ordinal.get_or_insert(ordinal);
            }
            if known != Some(false) {
                self.continuation.upper_ordinal.get_or_insert(ordinal);
            }
            if let Some(evidence) = &mut self.evidence {
                evidence.push(key);
            }
            // Open safety normalizes false to the existential breach polarity.
            let breach = (self.instruction.is_open_prefix() && known == Some(true)).then_some(key);
            return Ok((row, breach));
        }
        Ok((row, None))
    }

    /// Explicitly closes and settles one origin. A stopped evaluation reverses
    /// the staged closure and returns no handle.
    ///
    /// Implements: FR-044-AC-13
    pub fn close<H: ExecutionHost>(
        &mut self,
        closure: ExecutionClosure,
        limits: DiscreteEvaluationLimits,
        host: &mut H,
    ) -> Result<ResidualCloseOutcome<H::Payload>, ResidualError<H::Payload>> {
        if self.instruction.is_open_prefix() {
            return Err(ExecutionCloseError::NotFiniteOpen.into());
        }
        let anchor = self
            .continuation
            .anchor
            .ok_or(ResidualError::MissingAnchor)?;
        let retention = self.limits;
        let mut undo = self.execution.close_with_undo(
            self.execution.property,
            closure,
            || check_residual_undo(retention, 0),
            host,
        )?;
        let evaluation = self.evaluate(anchor, limits, host);
        if evaluation
            .as_ref()
            .is_ok_and(|batch| batch.stopped_at.is_none())
        {
            return evaluation
                .map(|batch| {
                    (
                        batch,
                        Some(ResidualUndo {
                            execution: undo,
                            prior: self.continuation,
                            evidence_len: self.evidence.as_ref().map_or(0, Vec::len),
                        }),
                    )
                })
                .map_err(ResidualError::Evaluation);
        }
        self.execution
            .rollback(&mut undo)
            .map_err(ResidualError::Rollback)?;
        evaluation
            .map(|batch| (batch, None))
            .map_err(ResidualError::Evaluation)
    }

    /// Settles an already closed binding without changing its carried state.
    ///
    /// This uses the same completion search bound, result-size limit and
    /// evidence ordering as `close`.
    /// An open binding is refused before evaluating or extending it.
    /// Implements: FR-044-AC-14
    pub fn settle_closed<H: ExecutionHost>(
        &self,
        limits: DiscreteEvaluationLimits,
        host: &mut H,
    ) -> Result<ResidualSettlement<H::Payload>, ResidualError<H::Payload>> {
        if self.execution.closure().is_none() {
            return Err(ResidualError::StillOpen);
        }
        let anchor = self
            .continuation
            .anchor
            .ok_or(ResidualError::MissingAnchor)?;
        self.evaluate(anchor, limits, host)
            .map_err(ResidualError::Evaluation)
    }

    /// Settles an admitted bounded-future or open-safety prefix without
    /// closing or advancing it. An explicitly closed binding is refused.
    ///
    /// Implements: FR-044-AC-15, FR-114-AC-2
    pub fn settle_open<H: ExecutionHost>(
        &self,
        limits: DiscreteEvaluationLimits,
        host: &mut H,
    ) -> Result<ResidualSettlement<H::Payload>, ResidualError<H::Payload>> {
        if self.execution.closure().is_some() {
            return Err(ResidualError::UnsupportedProperty);
        }
        let anchor = self
            .continuation
            .anchor
            .ok_or(ResidualError::MissingAnchor)?;
        self.evaluate(anchor, limits, host)
            .map_err(ResidualError::Evaluation)
    }

    /// Applies an original handle in reverse mutation order.
    pub fn rollback(&mut self, undo: &mut ResidualUndo) -> Result<(), ExecutionRollbackError> {
        self.execution.rollback(&mut undo.execution)?;
        self.continuation = undo.prior;
        if let Some(evidence) = &mut self.evidence {
            evidence.truncate(undo.evidence_len);
        }
        Ok(())
    }

    fn evaluate<H: ExecutionHost>(
        &self,
        anchor: CarriedPosition,
        limits: DiscreteEvaluationLimits,
        host: &mut H,
    ) -> Result<ResidualSettlement<H::Payload>, DiscreteEvaluationError> {
        let count_error = DiscreteEvaluationError::CountOverflow;
        let end = self.instruction.window().1;
        let open_bounded = end.filter(|_| self.execution.closure().is_none());
        let (future, has_open_suffix) = match end {
            Some(end) => (end, open_bounded.is_some()),
            None => {
                // The admitted open opcode has one atom and zero lower offset.
                // Its distinct conceptual future cells participate in the search
                // bound even though the carry never constructs them.
                let width =
                    unbounded_future_width(self.execution.property.plan.graph.nodes().len(), 0)?;
                (width, true)
            }
        };
        // The retained evaluator's common completion domain covers the
        // entire conceptual suffix, even outside this anchor's window.
        let open_unknowns = if has_open_suffix {
            usize::try_from(future).map_err(|_| count_error)?
        } else {
            0
        };
        self.execution
            .last_position
            .and_then(|last| last.checked_add(future))
            .ok_or(count_error)?;
        let stop = |stop| {
            Ok(ResidualSettlement {
                detail: self.limits.detail,
                concrete_breach: None,
                evaluation: DiscreteEvaluationBatch {
                    completed: Vec::new(),
                    stopped_at: Some((0, anchor.cursor, stop)),
                },
            })
        };
        let limit = DiscreteEvaluationStop::Limit;
        if let Err(error) = host.poll_cancel() {
            return stop(DiscreteEvaluationStop::Host(error));
        }
        let unknowns = self
            .continuation
            .unknowns
            .checked_add(open_unknowns)
            .ok_or(count_error)?;
        if completion_count(unknowns).is_none_or(|count| count > limits.max_completions) {
            return stop(limit(DiscreteEvaluationStopLimit::Completions));
        }
        let evidence = self.evidence.as_deref().unwrap_or_default();
        let result_bytes = bytes_for::<DiscreteEvaluation>(1)
            .and_then(|bytes| bytes.checked_add(bytes_for::<AtomCellKey>(evidence.len())?))
            .ok_or(count_error)?;
        if result_bytes > limits.max_scratch_bytes {
            return stop(limit(DiscreteEvaluationStopLimit::ScratchBytes));
        }
        let mut completed = Vec::new();
        completed
            .try_reserve_exact(1)
            .map_err(|_| DiscreteEvaluationError::Allocation)?;
        let mut support = Vec::new();
        if let Some(evidence) = &self.evidence {
            if support.try_reserve_exact(evidence.len()).is_err() {
                return stop(limit(DiscreteEvaluationStopLimit::Allocation));
            }
            support.extend_from_slice(evidence);
        }
        let mut lower = self.continuation.lower;
        let mut upper = self.continuation.upper;
        if open_bounded.is_some_and(|end| self.execution.usage().positions <= end) {
            // At least one unobserved position still belongs to the inclusive
            // window. Its existential extremes summarize the entire eligible
            // suffix without inventing a witness or an observed support key.
            let reason = Some(DiscreteEvaluationReason::OpenBoundary);
            lower.observe(false, false, reason, None, true);
            upper.observe(true, false, reason, None, true);
        }
        let (possibilities, reason, decisive_atom, concrete_breach) =
            if self.instruction.is_open_prefix() {
                let breach = lower.decisive;
                let reason = lower
                    .reason
                    .or(Some(DiscreteEvaluationReason::OpenBoundary));
                if lower.extension_stable(false, true, true) {
                    (
                        DiscreteEvaluationPossibilities::False,
                        reason,
                        upper.decisive,
                        breach,
                    )
                } else {
                    (DiscreteEvaluationPossibilities::Both, reason, None, None)
                }
            } else {
                (
                    possibilities(!lower.value, upper.value),
                    lower.reason,
                    lower.decisive,
                    None,
                )
            };
        completed.push(DiscreteEvaluation {
            cursor: anchor.cursor,
            position: anchor.position,
            active: anchor.active,
            possibilities,
            reason,
            support,
            decisive_atom,
            decisive_position: decisive_atom.map(|key| key.position),
        });
        Ok(ResidualSettlement {
            detail: self.limits.detail,
            concrete_breach,
            evaluation: DiscreteEvaluationBatch {
                completed,
                stopped_at: None,
            },
        })
    }
}

fn residual_cell(cell: AtomCell) -> (Option<bool>, Option<DiscreteEvaluationReason>) {
    match cell {
        AtomCell::Known(value) => (Some(value), None),
        AtomCell::Missing(_) => (None, Some(DiscreteEvaluationReason::MissingCell)),
        AtomCell::Conflicting(_) => (None, Some(DiscreteEvaluationReason::ConflictingCell)),
    }
}

struct ResidualStorage {
    capacity: usize,
}

impl ResidualStorage {
    fn for_instruction<P>(
        instruction: ResidualInstruction,
        limits: ResidualLimits,
    ) -> Result<Self, ResidualError<P>> {
        if limits.detail == ResidualDetail::OutcomeOnly {
            return Ok(Self { capacity: 0 });
        }
        let (start, end) = instruction.window();
        let capacity = match end {
            Some(end) => end
                .checked_sub(start)
                .and_then(|distance| distance.checked_add(1))
                .ok_or(ResidualError::UnsupportedProperty)?
                .min(limits.max_evidence_keys),
            None => limits.max_evidence_keys,
        };
        let capacity = usize::try_from(capacity).map_err(|_| ResidualError::Allocation)?;
        Ok(Self { capacity })
    }

    fn allocate<P>(
        self,
        detail: ResidualDetail,
    ) -> Result<Option<Vec<AtomCellKey>>, ResidualError<P>> {
        if detail == ResidualDetail::OutcomeOnly {
            return Ok(None);
        }
        let mut evidence = Vec::new();
        evidence
            .try_reserve_exact(self.capacity)
            .map_err(|_| ResidualError::Allocation)?;
        Ok(Some(evidence))
    }
}

fn check_residual_undo<P>(
    limits: ResidualLimits,
    displaced_cells: usize,
) -> Result<(), ResidualError<P>> {
    let handle = bytes_for::<ResidualUndo>(1).ok_or(ResidualError::Allocation)?;
    let total = bytes_for::<Option<AtomCell>>(displaced_cells)
        .and_then(|bytes| bytes.checked_add(handle))
        .ok_or(ResidualError::Allocation)?;
    if total > limits.max_undo_bytes {
        return Err(ResidualError::UndoLimit);
    }
    Ok(())
}

fn bytes_for<T>(count: usize) -> Option<u64> {
    u64::try_from(count.checked_mul(size_of::<T>())?).ok()
}
