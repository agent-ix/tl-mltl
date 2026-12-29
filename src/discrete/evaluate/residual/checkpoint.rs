//! Logical checkpoints for the bounded positional future program.

use super::*;
use crate::discrete::{ExecutionCarryInput, ExecutionRestoreError};

/// First version of the bounded residual checkpoint, independent of the host codec.
pub const RESIDUAL_CHECKPOINT_V1: u16 = 1;

/// Logical continuation facts that remain available after observation eviction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResidualCheckpointHeader {
    /// Version of this checkpoint shape. Row-only legacy carry has no such shape.
    pub version: u16,
    /// Version of the executable residual instruction set.
    pub program_version: u16,
    /// Original program instruction to compare against the live prepared property.
    pub instruction: ResidualInstruction,
    /// Original observation at the activation origin, even after its row was evicted.
    pub anchor: Option<CarriedPosition>,
    /// Number of unknown cells in the committed word, saturated at 64.
    pub unknowns: u8,
    /// Earliest missing or conflicting cell reason in the candidate window.
    pub first_reason: Option<DiscreteEvaluationReason>,
    /// First true candidate when all unknown cells are assigned false.
    pub lower_decisive: Option<AtomCellKey>,
    /// First true candidate when all unknown cells are assigned true.
    pub upper_decisive: Option<AtomCellKey>,
}

/// Borrowed contents of one host-carried residual checkpoint.
#[derive(Clone, Copy, Debug)]
pub struct ResidualCheckpointInput<'a> {
    /// Residual program and continuation metadata.
    pub header: ResidualCheckpointHeader,
    /// Base execution metadata plus oldest-first row and cell slices.
    pub execution: ExecutionCarryInput<'a>,
    /// Candidate evidence keys in original visit order.
    pub evidence: &'a [AtomCellKey],
}

/// Original live context and supplied checkpoint for one resume.
#[derive(Clone, Debug)]
pub struct ResidualRestoreRequest<'a, Activation> {
    /// Live owner binding selected by the caller.
    pub binding: ExecutionBindingIdentity,
    /// Live admitted stream and origin.
    pub stream: ExecutionStream,
    /// Base execution limits for the new live state.
    pub execution_limits: ExecutionLimits,
    /// Live caller activation to compare against the saved authority.
    pub activation: Activation,
    /// Retention limits for the new live state.
    pub limits: ResidualLimits,
    /// Contents of the supplied residual checkpoint.
    pub checkpoint: ResidualCheckpointInput<'a>,
}

/// An execution host that owns residual checkpoint encoding and authentication.
pub trait ResidualRestoreHost<Activation>: ExecutionHost {
    /// Authenticates both carry and continuation as one saved payload.
    ///
    /// The host binds the exact live registry, property, binding, admitted
    /// stream and clock, and activation to their original saved authority.
    /// It checks cancellation and charges authentication before payload traversal.
    fn authenticate_residual(
        &mut self,
        property: PreparedProperty<'_, '_>,
        binding: ExecutionBindingIdentity,
        stream: ExecutionStream,
        activation: &Activation,
        checkpoint: &ResidualCheckpointInput<'_>,
    ) -> Result<(), HostStop<Self::Payload>>;
}

/// Typed refusal to resume a bounded residual.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResidualRestoreError<P> {
    /// The supplied logical checkpoint shape is unsupported.
    UnsupportedVersion {
        /// Version in the supplied residual header.
        version: u16,
    },
    /// The saved instruction or program version differs from the admitted program.
    ProgramMismatch,
    /// The anchor, completion state or support is inconsistent with the saved carry.
    InvalidContinuation,
    /// The base carry failed its typed restoration checks.
    Execution(ExecutionRestoreError<P>),
    /// The continuation retention owner refused the restore.
    Retention(ResidualError<P>),
    /// The host refused authentication, cancellation or continuation work.
    Host(HostStop<P>),
}

impl<Activation> ResidualExecution<'_, '_, Activation> {
    /// Lends the logical continuation header for host checkpoint encoding.
    ///
    /// Encode it with `checkpoint_evidence`, the logical base carry and the
    /// original host authority. No storage lease or undo identity is carried.
    /// Implements: FR-043-AC-13
    pub const fn checkpoint_header(&self) -> ResidualCheckpointHeader {
        ResidualCheckpointHeader {
            version: RESIDUAL_CHECKPOINT_V1,
            program_version: RESIDUAL_PROGRAM_V1,
            instruction: ResidualInstruction::ExistsOverPositions {
                atom: self.slot,
                start: self.start,
                end: self.end,
            },
            anchor: self.continuation.anchor,
            unknowns: self.continuation.unknowns as u8,
            first_reason: self.continuation.lower.reason,
            lower_decisive: self.continuation.lower.decisive,
            upper_decisive: self.continuation.upper.decisive,
        }
    }

    /// Lends the ordered candidate keys for host checkpoint encoding.
    pub fn checkpoint_evidence(&self) -> &[AtomCellKey] {
        &self.evidence
    }
}

impl<'plan, 'graph> ResidualProgram<'plan, 'graph> {
    /// Authenticates and reinstalls bounded residual state without reading observations.
    ///
    /// The host authenticates both the ring carry and historical continuation
    /// before either is traversed by TL or any restored storage is allocated.
    /// Implements: FR-043-AC-13
    pub fn restore<Activation, H: ResidualRestoreHost<Activation>>(
        self,
        request: ResidualRestoreRequest<'_, Activation>,
        host: &mut H,
    ) -> Result<ResidualExecution<'plan, 'graph, Activation>, ResidualRestoreError<H::Payload>>
    {
        let ResidualRestoreRequest {
            binding,
            stream,
            execution_limits,
            activation,
            limits,
            checkpoint,
        } = request;
        let header = checkpoint.header;
        if header.version != RESIDUAL_CHECKPOINT_V1 {
            return Err(ResidualRestoreError::UnsupportedVersion {
                version: header.version,
            });
        }
        if header.program_version != self.version() || header.instruction != self.instruction {
            return Err(ResidualRestoreError::ProgramMismatch);
        }
        ExecutionState::check_restore_header(
            self.property,
            stream,
            execution_limits,
            checkpoint.execution.header,
        )
        .map_err(ResidualRestoreError::Execution)?;
        host.poll_cancel().map_err(ResidualRestoreError::Host)?;
        host.authenticate_residual(self.property, binding, stream, &activation, &checkpoint)
            .map_err(ResidualRestoreError::Host)?;
        ExecutionState::validate_restore_rows(self.property, &checkpoint.execution, host)
            .map_err(ResidualRestoreError::Execution)?;

        let ResidualInstruction::ExistsOverPositions { atom, start, end } = self.instruction;
        let storage = ResidualStorage::for_window(start, end, limits)
            .map_err(ResidualRestoreError::Retention)?;
        if checkpoint.evidence.len() > storage.capacity {
            return Err(ResidualRestoreError::Retention(
                ResidualError::EvidenceLimit,
            ));
        }
        let continuation = restore_continuation(&checkpoint, atom, start, end, host)?;
        let execution = ExecutionState::install_restore_rows(
            self.property,
            binding,
            stream,
            execution_limits,
            checkpoint.execution,
            host,
        )
        .map_err(ResidualRestoreError::Execution)?;
        let (mut evidence, storage) = storage
            .reserve(host)
            .map_err(ResidualRestoreError::Retention)?;
        evidence.extend_from_slice(checkpoint.evidence);
        Ok(ResidualExecution {
            execution,
            activation,
            start,
            end,
            slot: atom,
            continuation,
            evidence,
            limits,
            _storage: storage,
        })
    }
}

fn restore_continuation<H: ExecutionHost>(
    checkpoint: &ResidualCheckpointInput<'_>,
    atom: AtomSlotIdentity,
    start: u64,
    end: u64,
    host: &mut H,
) -> Result<Continuation, ResidualRestoreError<H::Payload>> {
    let invalid = ResidualRestoreError::InvalidContinuation;
    let header = checkpoint.header;
    let positions = checkpoint.execution.header.usage.positions;
    let retained = checkpoint.execution.rows;
    let evicted = positions - retained.len() as u64;
    let evidence_len = u64::try_from(checkpoint.evidence.len())
        .map_err(|_| ResidualRestoreError::InvalidContinuation)?;
    let expected = end.min(positions.saturating_sub(1));
    let expected_len = if positions > start {
        expected - start + 1
    } else {
        0
    };
    if evidence_len != expected_len || u64::from(header.unknowns) > positions.min(u64::BITS.into())
    {
        return Err(invalid);
    }
    let work = evidence_len
        .checked_mul(2)
        .and_then(|work| work.checked_add(retained.len() as u64))
        .and_then(|work| work.checked_add(1))
        .ok_or(ResidualRestoreError::Retention(ResidualError::Allocation))?;
    host.poll_cancel().map_err(ResidualRestoreError::Host)?;
    host.charge_work(work).map_err(ResidualRestoreError::Host)?;
    if !valid_origin(header.anchor, &checkpoint.execution, evicted)
        || !valid_reduction_header(header)
    {
        return Err(invalid);
    }
    let retained_unknowns = checkpoint
        .execution
        .cells
        .iter()
        .flatten()
        .filter(|cell| !matches!(cell, AtomCell::Known(_)))
        .count() as u64;
    let unknowns = check_support(checkpoint, atom, start, evicted)
        .ok_or(ResidualRestoreError::InvalidContinuation)?;
    if !unknowns.can_explain(header, retained_unknowns, evicted) {
        return Err(invalid);
    }
    Ok(Continuation {
        anchor: header.anchor,
        unknowns: usize::from(header.unknowns),
        lower: reducer(header.first_reason, header.lower_decisive),
        upper: reducer(header.first_reason, header.upper_decisive),
    })
}

fn valid_origin(
    anchor: Option<CarriedPosition>,
    carry: &ExecutionCarryInput<'_>,
    evicted: u64,
) -> bool {
    match (anchor, carry.rows.first()) {
        (None, None) => carry.header.usage.positions == 0 && carry.header.closure.is_none(),
        (Some(anchor), Some(first)) => {
            #[cfg(feature = "infinite-trace")]
            if anchor.closes_loop || anchor.loop_start.is_some() {
                return false;
            }
            anchor.position == carry.header.stream.origin
                && anchor.active == carry.header.stream.active
                && !anchor.synthetic_false
                && if evicted == 0 {
                    anchor == *first
                } else {
                    has_visit_room(anchor.position, first.position, evicted)
                        && has_visit_room(anchor.cursor, first.cursor, evicted)
                }
        }
        _ => false,
    }
}

fn has_visit_room(before: u64, after: u64, visits: u64) -> bool {
    after.checked_sub(before).is_some_and(|span| span >= visits)
}

#[derive(Default)]
struct WindowUnknowns {
    evicted_slots: u64,
    possible: u64,
    required: u64,
    first_retained: Option<DiscreteEvaluationReason>,
}

impl WindowUnknowns {
    fn observe_evicted(&mut self, key: AtomCellKey, header: ResidualCheckpointHeader) {
        self.evicted_slots += 1;
        // Before the first upper witness, every candidate was known false.
        // The first upper witness itself was unknown if it was not also the
        // first lower witness. A lower witness was known true.
        let can_be_unknown = header.first_reason.is_some()
            && header
                .upper_decisive
                .is_some_and(|upper| upper.position <= key.position)
            && header.lower_decisive != Some(key);
        self.possible += u64::from(can_be_unknown);
        self.required +=
            u64::from(header.upper_decisive == Some(key) && header.lower_decisive != Some(key));
    }

    fn can_explain(
        self,
        header: ResidualCheckpointHeader,
        retained_unknowns: u64,
        evicted: u64,
    ) -> bool {
        if header.first_reason.is_none() && self.first_retained.is_some() {
            return false;
        }
        // An absent or different first retained reason needs an earlier
        // evicted window unknown. It cannot spend an unknown from outside
        // the window or one already counted on the retained side.
        let required = self
            .required
            .max(u64::from(header.first_reason != self.first_retained));
        let possible = evicted - self.evicted_slots + self.possible;
        let cap = u64::from(u64::BITS);
        required <= self.possible
            && ((retained_unknowns + required).min(cap)..=(retained_unknowns + possible).min(cap))
                .contains(&u64::from(header.unknowns))
    }
}

fn check_support(
    checkpoint: &ResidualCheckpointInput<'_>,
    atom: AtomSlotIdentity,
    start: u64,
    evicted: u64,
) -> Option<WindowUnknowns> {
    let header = checkpoint.header;
    let mut previous = None;
    let mut lower_found = header.lower_decisive.is_none();
    let mut upper_found = header.upper_decisive.is_none();
    let mut unknowns = WindowUnknowns::default();
    for (offset, key) in checkpoint.evidence.iter().copied().enumerate() {
        let ordinal = start + offset as u64;
        let anchor = header.anchor?;
        if key.slot != atom
            || (ordinal == 0 && key.position != anchor.position)
            || !has_visit_room(anchor.position, key.position, ordinal)
            || previous.is_some_and(|position| position >= key.position)
        {
            return None;
        }
        previous = Some(key.position);
        let retained = if let Some(index) = ordinal.checked_sub(evicted) {
            let index = index as usize;
            if checkpoint
                .execution
                .rows
                .get(index)
                .is_none_or(|row| row.position != key.position)
            {
                return None;
            }
            checkpoint.execution.cells[index]
        } else {
            let first = checkpoint.execution.rows.first()?;
            if !has_visit_room(key.position, first.position, evicted - ordinal) {
                return None;
            }
            unknowns.observe_evicted(key, header);
            None
        };
        if let Some(cell) = retained {
            let (known, reason) = residual_cell(cell);
            unknowns.first_retained = unknowns.first_retained.or(reason);
            if !agrees_with_retained_candidate(key, known == Some(true), header.lower_decisive)
                || !agrees_with_retained_candidate(key, known != Some(false), header.upper_decisive)
            {
                return None;
            }
        }
        lower_found |= Some(key) == header.lower_decisive;
        upper_found |= Some(key) == header.upper_decisive;
    }
    (lower_found && upper_found).then_some(unknowns)
}

fn agrees_with_retained_candidate(
    key: AtomCellKey,
    candidate: bool,
    decisive: Option<AtomCellKey>,
) -> bool {
    if candidate {
        decisive.is_some_and(|first| first.position <= key.position)
    } else {
        decisive != Some(key)
    }
}

fn valid_reduction_header(header: ResidualCheckpointHeader) -> bool {
    match header.first_reason {
        None => header.lower_decisive == header.upper_decisive,
        Some(DiscreteEvaluationReason::MissingCell | DiscreteEvaluationReason::ConflictingCell) => {
            header.unknowns > 0
                && header.upper_decisive.is_some_and(|upper| {
                    header
                        .lower_decisive
                        .is_none_or(|lower| upper.position <= lower.position)
                })
        }
        Some(_) => false,
    }
}

fn reducer(
    reason: Option<DiscreteEvaluationReason>,
    decisive: Option<AtomCellKey>,
) -> UnaryReduction {
    // This opcode only observes stable, closed candidates. Reconstitute the
    // reducer through the same operation rather than populating derived flags.
    let mut reduction = UnaryReduction::new(true);
    reduction.observe(decisive.is_some(), true, reason, decisive, false);
    reduction
}
