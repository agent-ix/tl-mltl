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
    ResidualRestoreRequest, RESIDUAL_CHECKPOINT_V1,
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
}

/// Executable residual program bound to the exact original prepared property.
#[derive(Clone, Copy, Debug)]
pub struct ResidualProgram<'plan, 'graph> {
    property: PreparedProperty<'plan, 'graph>,
    instruction: ResidualInstruction,
}

impl<'plan, 'graph> PreparedProperty<'plan, 'graph> {
    /// Lowers the bounded positional future class to its executable program.
    ///
    /// Returns no program for properties outside the supported residual class.
    ///
    /// Implements: FR-044-AC-13
    pub fn residual_program(self) -> Option<ResidualProgram<'plan, 'graph>> {
        let graph = self.plan.graph;
        if !matches!(graph.extent(), DiscreteExtent::Open { .. })
            || graph.profile() == DiscreteProfile::InfiniteTraceV1
        {
            return None;
        }
        let node = |index| {
            usize::try_from(index)
                .ok()
                .and_then(|index| graph.nodes().get(index))
        };
        let DiscreteNodeKind::Future { interval, operand } = node(self.root())?.kind else {
            return None;
        };
        let DiscreteNodeKind::Atom { slot } = node(operand)?.kind else {
            return None;
        };
        if self.plan.read_order.as_slice() != [slot] {
            return None;
        }
        let end = interval.end?;
        end.checked_sub(interval.start)?.checked_add(1)?;
        let atom = graph
            .atom_slots()
            .get(usize::try_from(slot).ok()?)?
            .identity();
        Some(ResidualProgram {
            property: self,
            instruction: ResidualInstruction::ExistsOverPositions {
                atom,
                start: interval.start,
                end,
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
    /// Maximum retained candidate evidence keys.
    pub max_evidence_keys: u64,
    /// Maximum bytes in one caller-held undo, including the displaced row.
    pub max_undo_bytes: u64,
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
    /// The host refused retention storage with its original payload.
    Host(HostStop<P>),
    /// The host returned less storage than requested.
    ShortReservation { requested: u64, granted: u64 },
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
}

/// An opaque handle for one mutation of the original binding and continuation.
#[derive(Debug)]
#[must_use]
pub struct ResidualUndo {
    execution: ExecutionUndo,
    prior: Continuation,
    evidence_len: usize,
    storage: Option<StorageReservation>,
}

/// One caller-identified origin activation of a bounded positional future atom.
#[derive(Debug)]
pub struct ResidualExecution<'plan, 'graph, Activation> {
    execution: ExecutionState<'plan, 'graph>,
    activation: Activation,
    start: u64,
    end: u64,
    slot: AtomSlotIdentity,
    continuation: Continuation,
    evidence: Vec<AtomCellKey>,
    limits: ResidualLimits,
    _storage: StorageReservation,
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
        if !matches!(stream.extent, DiscreteExtent::Open { .. }) {
            return Err(ResidualError::UnsupportedProperty);
        }
        let ResidualInstruction::ExistsOverPositions { atom, start, end } = program.instruction;
        let storage = ResidualStorage::for_window(start, end, limits)?;
        let execution =
            ExecutionState::new(program.property, binding, stream, execution_limits, host)
                .map_err(ResidualError::Execution)?;
        let (evidence, storage) = storage.reserve(host)?;
        Ok(Self {
            execution,
            activation,
            start,
            end,
            slot: atom,
            continuation: Continuation {
                anchor: None,
                unknowns: 0,
                lower: UnaryReduction::new(true),
                upper: UnaryReduction::new(true),
            },
            evidence,
            limits,
            _storage: storage,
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
        let ordinal = self.execution.usage().positions;
        let in_window = (self.start..=self.end).contains(&ordinal);
        let evidence_len = self.evidence.len();
        let prior = self.continuation;
        let origin = self.execution.stream.origin;
        let limits = self.limits;
        let (result, undo) = self.execution.advance_inner(
            self.execution.property,
            input,
            true,
            |displaced_cells, host| {
                if prior.anchor.is_none() && input.position != origin {
                    return Err(ResidualError::OriginMismatch);
                }
                if in_window && evidence_len as u64 >= limits.max_evidence_keys {
                    return Err(ResidualError::EvidenceLimit);
                }
                reserve_residual_undo(limits, displaced_cells, host)
            },
            host,
        )?;
        let Some((mut undo, storage)) = undo else {
            return Ok((result, None));
        };
        // The admitted class supplies one observed cell. Keep fail-closed
        // rollback if that invariant is broken by an execution change.
        if let Err(error) = self.observe(in_window) {
            self.execution
                .rollback(&mut undo)
                .map_err(ResidualError::Rollback)?;
            return Err(error);
        }
        Ok((
            result,
            Some(ResidualUndo {
                execution: undo,
                prior,
                evidence_len,
                storage: Some(storage),
            }),
        ))
    }

    fn observe<P>(&mut self, in_window: bool) -> Result<(), ResidualError<P>> {
        let Some((row, [Some(cell)])) = self.execution.carry_row(self.execution.len - 1) else {
            return Err(ResidualError::UnsupportedProperty);
        };
        let (known, reason) = residual_cell(*cell);
        // Counts above 63 all have the identical completion refusal.
        self.continuation.unknowns =
            (self.continuation.unknowns + usize::from(known.is_none())).min(u64::BITS as usize);
        self.continuation.anchor.get_or_insert(row);
        if in_window {
            let key = AtomCellKey {
                position: row.position,
                slot: self.slot,
            };
            self.continuation
                .lower
                .observe(known.unwrap_or(false), true, reason, Some(key), false);
            self.continuation
                .upper
                .observe(known.unwrap_or(true), true, reason, Some(key), false);
            self.evidence.push(key);
        }
        Ok(())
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
    ) -> Result<
        (DiscreteEvaluationBatch<H::Payload>, Option<ResidualUndo>),
        ResidualError<H::Payload>,
    > {
        let anchor = self
            .continuation
            .anchor
            .ok_or(ResidualError::MissingAnchor)?;
        let retention = self.limits;
        let (mut undo, storage) = self.execution.close_with_undo(
            self.execution.property,
            closure,
            |host| reserve_residual_undo(retention, 0, host),
            host,
        )?;
        let evaluation = self.evaluate_closed(anchor, limits, host);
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
                            evidence_len: self.evidence.len(),
                            storage: Some(storage),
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
    /// This uses the same evaluation limits and evidence ordering as `close`.
    /// An open binding is refused before evaluating or extending it.
    /// Implements: FR-044-AC-14
    pub fn settle_closed<H: ExecutionHost>(
        &self,
        limits: DiscreteEvaluationLimits,
        host: &mut H,
    ) -> Result<DiscreteEvaluationBatch<H::Payload>, ResidualError<H::Payload>> {
        if self.execution.closure().is_none() {
            return Err(ResidualError::StillOpen);
        }
        let anchor = self
            .continuation
            .anchor
            .ok_or(ResidualError::MissingAnchor)?;
        self.evaluate_closed(anchor, limits, host)
            .map_err(ResidualError::Evaluation)
    }

    /// Applies an original handle in reverse mutation order.
    pub fn rollback(&mut self, undo: &mut ResidualUndo) -> Result<(), ExecutionRollbackError> {
        self.execution.rollback(&mut undo.execution)?;
        self.continuation = undo.prior;
        self.evidence.truncate(undo.evidence_len);
        undo.storage.take();
        Ok(())
    }

    fn evaluate_closed<H: ExecutionHost>(
        &self,
        anchor: CarriedPosition,
        limits: DiscreteEvaluationLimits,
        host: &mut H,
    ) -> Result<DiscreteEvaluationBatch<H::Payload>, DiscreteEvaluationError> {
        let count_error = DiscreteEvaluationError::CountOverflow;
        let stop = |stop| {
            Ok(DiscreteEvaluationBatch {
                completed: Vec::new(),
                stopped_at: Some((0, anchor.cursor, stop)),
            })
        };
        let limit = DiscreteEvaluationStop::Limit;
        let state_rows =
            usize::try_from(self.execution.usage().positions).map_err(|_| count_error)?;
        let row_count = state_rows
            .checked_add(usize::try_from(self.end).map_err(|_| count_error)?)
            .ok_or(count_error)?;
        if materialized_row_bytes(row_count, state_rows, 1).ok_or(count_error)?
            > limits.max_scratch_bytes
        {
            return Err(count_error);
        }
        self.execution
            .last_position
            .and_then(|last| last.checked_add(self.end))
            .ok_or(count_error)?;
        let Some(completions) = completion_count(self.continuation.unknowns)
            .filter(|count| *count <= limits.max_completions)
        else {
            return stop(limit(DiscreteEvaluationStopLimit::Completions));
        };
        let nodes = self.execution.property.plan.graph.nodes().len();
        let table =
            completion_table_bytes(nodes, row_count, completions, self.continuation.unknowns)
                .and_then(|bytes| u64::try_from(bytes).ok())
                .ok_or(count_error)?;
        if table > limits.max_scratch_bytes {
            return stop(limit(DiscreteEvaluationStopLimit::ScratchBytes));
        }
        let result_bytes = bytes_for::<DiscreteEvaluation>(1)
            .and_then(|bytes| bytes.checked_add(bytes_for::<StorageReservation>(1)?))
            .ok_or(count_error)?;
        let result_scratch = table.checked_add(result_bytes).ok_or(count_error)?;
        if result_scratch > limits.max_scratch_bytes {
            return stop(limit(DiscreteEvaluationStopLimit::ScratchBytes));
        }
        let _result_storage = match evaluation_storage(host, result_bytes) {
            Ok(storage) => storage,
            Err(error) => return stop(error),
        };
        let mut completed = Vec::new();
        completed
            .try_reserve_exact(1)
            .map_err(|_| DiscreteEvaluationError::Allocation)?;
        let mut work = u64::try_from(nodes).map_err(|_| count_error)?;
        if work > limits.max_work {
            return stop(limit(DiscreteEvaluationStopLimit::Work));
        }
        if let Err(error) = host.charge_work(work) {
            return stop(DiscreteEvaluationStop::Host(error));
        }
        if limits.max_diagnostic_polls == 0 {
            return stop(limit(DiscreteEvaluationStopLimit::DiagnosticPolls));
        }
        if let Err(error) = host.poll_cancel() {
            return stop(DiscreteEvaluationStop::Host(error));
        }
        // Preserve the batch evaluator's root/child entry and exit debits,
        // including the false extension. No old row participates in the debit.
        for _ in 0..completions {
            let candidate_visits = (self.start..=self.end).flat_map(|_| [(), ()]);
            for () in std::iter::once(())
                .chain(candidate_visits)
                .chain(std::iter::once(()))
            {
                if let Err(error) = charge_visit(host, &mut work, limits.max_work) {
                    return stop(match error {
                        EvalStop::Host(error) => DiscreteEvaluationStop::Host(error),
                        EvalStop::Work => limit(DiscreteEvaluationStopLimit::Work),
                        EvalStop::Allocation => limit(DiscreteEvaluationStopLimit::Allocation),
                    });
                }
            }
        }
        let support_units = u64::try_from(self.evidence.len()).map_err(|_| count_error)?;
        if work.checked_add(support_units).ok_or(count_error)? > limits.max_work {
            return stop(limit(DiscreteEvaluationStopLimit::Work));
        }
        let support_bytes = bytes_for::<AtomCellKey>(self.evidence.len()).ok_or(count_error)?;
        if result_scratch
            .checked_add(support_bytes)
            .ok_or(count_error)?
            > limits.max_scratch_bytes
        {
            return stop(limit(DiscreteEvaluationStopLimit::ScratchBytes));
        }
        let _support_storage = match evaluation_storage(host, support_bytes) {
            Ok(storage) => storage,
            Err(error) => return stop(error),
        };
        let mut support = Vec::new();
        if support.try_reserve_exact(self.evidence.len()).is_err() {
            return stop(limit(DiscreteEvaluationStopLimit::Allocation));
        }
        if let Err(error) = host.charge_work(support_units) {
            return stop(DiscreteEvaluationStop::Host(error));
        }
        support.extend_from_slice(&self.evidence);
        let lower = self.continuation.lower;
        let upper = self.continuation.upper;
        let possibilities = possibilities(!lower.value, upper.value);
        let decisive_atom = lower.decisive;
        completed.push(DiscreteEvaluation {
            cursor: anchor.cursor,
            position: anchor.position,
            active: anchor.active,
            possibilities,
            reason: lower.reason,
            support,
            decisive_atom,
            decisive_position: decisive_atom.map(|key| key.position),
        });
        Ok(DiscreteEvaluationBatch {
            completed,
            stopped_at: None,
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
    bytes: u64,
}

impl ResidualStorage {
    fn for_window<P>(
        start: u64,
        end: u64,
        limits: ResidualLimits,
    ) -> Result<Self, ResidualError<P>> {
        let capacity = end
            .checked_sub(start)
            .and_then(|distance| distance.checked_add(1))
            .ok_or(ResidualError::UnsupportedProperty)?
            .min(limits.max_evidence_keys);
        let capacity = usize::try_from(capacity).map_err(|_| ResidualError::Allocation)?;
        let bytes = bytes_for::<AtomCellKey>(capacity)
            .and_then(|evidence| evidence.checked_add(bytes_for::<Continuation>(1)?))
            .ok_or(ResidualError::Allocation)?;
        Ok(Self { capacity, bytes })
    }

    fn reserve<H: ExecutionHost>(
        self,
        host: &mut H,
    ) -> Result<(Vec<AtomCellKey>, StorageReservation), ResidualError<H::Payload>> {
        let storage = retention_storage(host, self.bytes)?;
        let mut evidence = Vec::new();
        evidence
            .try_reserve_exact(self.capacity)
            .map_err(|_| ResidualError::Allocation)?;
        Ok((evidence, storage))
    }
}

fn reserve_residual_undo<H: ExecutionHost>(
    limits: ResidualLimits,
    displaced_cells: usize,
    host: &mut H,
) -> Result<StorageReservation, ResidualError<H::Payload>> {
    let handle = bytes_for::<ResidualUndo>(1).ok_or(ResidualError::Allocation)?;
    let total = bytes_for::<Option<AtomCell>>(displaced_cells)
        .and_then(|bytes| bytes.checked_add(handle))
        .ok_or(ResidualError::Allocation)?;
    if total > limits.max_undo_bytes {
        return Err(ResidualError::UndoLimit);
    }
    retention_storage(host, handle)
}

fn bytes_for<T>(count: usize) -> Option<u64> {
    u64::try_from(count.checked_mul(size_of::<T>())?).ok()
}

fn retention_storage<H: ExecutionHost>(
    host: &mut H,
    bytes: u64,
) -> Result<StorageReservation, ResidualError<H::Payload>> {
    let storage = host.reserve_storage(bytes).map_err(ResidualError::Host)?;
    if storage.bytes() < bytes {
        return Err(ResidualError::ShortReservation {
            requested: bytes,
            granted: storage.bytes(),
        });
    }
    Ok(storage)
}
