//! Anchor evaluation over one already admitted execution state's carried word.

use std::{
    collections::{BTreeMap, BTreeSet},
    mem::size_of,
};

use tl_syntax::formula::discrete::{DiscreteNodeKind, DiscreteProfile};

use super::{
    AtomCell, AtomCellKey, CarriedPosition, ExecutionHost, ExecutionState, HostStop,
    PreparedProperty, StorageReservation, TemporalReach,
};

#[path = "evaluate/residual.rs"]
mod residual;
pub use residual::{
    ResidualCheckpointHeader, ResidualCheckpointInput, ResidualDetail, ResidualError,
    ResidualExecution, ResidualInstruction, ResidualLimits, ResidualProgram, ResidualRestoreError,
    ResidualRestoreHost, ResidualRestoreRequest, ResidualSettlement, ResidualUndo,
    RESIDUAL_CHECKPOINT_V2, RESIDUAL_PROGRAM_V1,
};

/// Distance used by temporal intervals while traversing a word.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DistanceMode {
    /// Every adjacent stored position contributes one.
    Position,
    /// Each traversed edge contributes its admitted count bit.
    Counted,
}

/// Exact truth possibilities across common completions of missing cells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiscreteEvaluationPossibilities {
    /// Every admitted completion evaluates false.
    False,
    /// Every admitted completion evaluates true.
    True,
    /// Admitted completions disagree, or an open continuation is unresolved.
    Both,
    /// The admitted lasso has no completion satisfying all fairness premises.
    NoFairCompletion,
}

/// Why an otherwise valid result remains incomplete.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiscreteEvaluationReason {
    /// A keyed cell is missing.
    MissingCell,
    /// A keyed cell is conflicting.
    ConflictingCell,
    /// The selected open word has an unavailable future continuation.
    OpenBoundary,
    /// No common completion satisfies every fairness premise on the loop.
    NoFairCompletion,
}

/// Route-owned evaluator limits, separate from model and automaton budgets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiscreteEvaluationLimits {
    /// Diagnostic cancellation polls available to this request.
    pub max_diagnostic_polls: u64,
    /// Direct word-evaluation work units available across the whole batch.
    pub max_work: u64,
    /// Common Boolean completions available across each anchor evaluation.
    pub max_completions: u64,
    /// Maximum scratch and retained output bytes for this request.
    pub max_scratch_bytes: u64,
}

/// One completed anchor evaluation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiscreteEvaluation {
    /// Monotone visit identity selected by the caller.
    pub cursor: u64,
    /// Owner position represented by that visit.
    pub position: u64,
    /// Whether the owner marked this anchor active.
    pub active: bool,
    /// Exact truth possibilities over shared keyed completions.
    pub possibilities: DiscreteEvaluationPossibilities,
    /// First semantic incompleteness observed in support.
    pub reason: Option<DiscreteEvaluationReason>,
    /// Distinct keyed atom cells used by the evaluated root.
    pub support: Vec<AtomCellKey>,
    /// First support key in deterministic graph/word order, when present.
    pub decisive_atom: Option<AtomCellKey>,
    /// Position associated with the selected decisive atom, when present.
    pub decisive_position: Option<u64>,
}

/// Typed reason a batch stopped before its next anchor completed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DiscreteEvaluationStop<P> {
    /// The owner stopped work or cancellation with its original payload.
    Host(HostStop<P>),
    /// A distinct route-owned allowance was exhausted.
    Limit(DiscreteEvaluationStopLimit),
}

/// Route-owned stop limit identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiscreteEvaluationStopLimit {
    /// Diagnostic cancellation poll allowance.
    DiagnosticPolls,
    /// Direct evaluator work allowance.
    Work,
    /// Completion enumeration allowance.
    Completions,
    /// Scratch or output byte allowance.
    ScratchBytes,
    /// Checked size arithmetic or allocation failed.
    Allocation,
    /// A requested temporal reach cannot be materialized under this profile.
    Reach,
}

/// Ordered results through the first stopped anchor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiscreteEvaluationBatch<P> {
    /// Completed results in the caller's exact anchor order.
    pub completed: Vec<DiscreteEvaluation>,
    /// Stop and anchor attribution, if evaluation did not reach the end.
    pub stopped_at: Option<(usize, u64, DiscreteEvaluationStop<P>)>,
}

/// Input refusal found while validating an anchor sequence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiscreteEvaluationError {
    /// The prepared property does not own the supplied execution state.
    PropertyMismatch,
    /// The first anchor that is not retained by this execution state.
    AnchorNotRetained { index: usize, cursor: u64 },
    /// A supplied fairness root is outside the prepared graph.
    FairnessRootNotPrepared { root: u64 },
    /// A fairness root references an atom that the prepared plan does not read.
    FairnessInputsNotRead,
    /// Fairness premises require an admitted lasso.
    FairnessRequiresLasso,
    /// A closed finite word has not reached its declared end yet.
    ClosedWordIncomplete,
    /// The admitted profile needs unbounded past carry unavailable here.
    UnboundedPastReach,
    /// A checked size or table index overflowed.
    CountOverflow,
    /// A route-owned allocation could not be reserved.
    Allocation,
}

#[derive(Clone, Copy)]
enum RowSource {
    State { storage_index: usize },
    False,
    Open { position: u64 },
}

#[derive(Clone, Copy)]
struct EvaluationRow {
    source: RowSource,
    metadata: Option<CarriedPosition>,
    counted_edge: bool,
}

#[derive(Clone, Copy)]
struct UnknownCell {
    reason: DiscreteEvaluationReason,
}

#[derive(Clone)]
struct MemoValue {
    value: bool,
    /// Whether observed data or a continuation-safe witness fixes this value.
    extension_stable: bool,
    support: Vec<AtomCellKey>,
    reason: Option<DiscreteEvaluationReason>,
    decisive: Option<AtomCellKey>,
}

#[derive(Clone, Copy, Debug)]
struct UnaryReduction {
    existential: bool,
    value: bool,
    extension_witness: bool,
    all_stable: bool,
    has_open_candidate: bool,
    reason: Option<DiscreteEvaluationReason>,
    decisive: Option<AtomCellKey>,
}

impl UnaryReduction {
    fn new(existential: bool) -> Self {
        Self {
            existential,
            value: !existential,
            extension_witness: false,
            all_stable: true,
            has_open_candidate: false,
            reason: None,
            decisive: None,
        }
    }

    fn observe(
        &mut self,
        value: bool,
        stable: bool,
        reason: Option<DiscreteEvaluationReason>,
        decisive: Option<AtomCellKey>,
        open: bool,
    ) {
        if value == self.existential {
            self.value = value;
            self.decisive = self.decisive.or(decisive);
            self.extension_witness |= stable;
        }
        self.all_stable &= stable;
        self.has_open_candidate |= open;
        self.reason = self.reason.or(reason);
    }

    fn extension_stable(self, past: bool, open: bool, unbounded: bool) -> bool {
        if !past && open && (unbounded || self.has_open_candidate) {
            self.extension_witness
        } else {
            self.all_stable
        }
    }
}

fn possibilities(can_be_false: bool, can_be_true: bool) -> DiscreteEvaluationPossibilities {
    match (can_be_false, can_be_true) {
        (true, false) => DiscreteEvaluationPossibilities::False,
        (false, true) => DiscreteEvaluationPossibilities::True,
        _ => DiscreteEvaluationPossibilities::Both,
    }
}

/// Evaluates one cursor by using the same one-anchor engine as [`evaluate_all`].
pub fn evaluate_at<H: ExecutionHost>(
    property: PreparedProperty<'_, '_>,
    state: &ExecutionState<'_, '_>,
    cursor: u64,
    distance: DistanceMode,
    limits: DiscreteEvaluationLimits,
    host: &mut H,
) -> Result<DiscreteEvaluationBatch<H::Payload>, DiscreteEvaluationError> {
    evaluate_all(property, state, &[cursor], distance, limits, host)
}

/// Evaluates one cursor while restricting completions to those satisfying
/// every fairness premise at some position on the admitted loop.
pub fn evaluate_at_with_fairness<H: ExecutionHost>(
    property: PreparedProperty<'_, '_>,
    state: &ExecutionState<'_, '_>,
    cursor: u64,
    fairness_roots: &[u64],
    distance: DistanceMode,
    limits: DiscreteEvaluationLimits,
    host: &mut H,
) -> Result<DiscreteEvaluationBatch<H::Payload>, DiscreteEvaluationError> {
    evaluate_all_internal(
        property,
        state,
        &[cursor],
        fairness_roots,
        distance,
        limits,
        host,
    )
}

/// Evaluates anchors in order, sharing completion memo state and one allowance.
pub fn evaluate_all<H: ExecutionHost>(
    property: PreparedProperty<'_, '_>,
    state: &ExecutionState<'_, '_>,
    cursors: &[u64],
    distance: DistanceMode,
    limits: DiscreteEvaluationLimits,
    host: &mut H,
) -> Result<DiscreteEvaluationBatch<H::Payload>, DiscreteEvaluationError> {
    evaluate_all_internal(property, state, cursors, &[], distance, limits, host)
}

/// Evaluates anchors in order, applying the same lasso fairness premises to
/// every common completion at every anchor.
pub fn evaluate_all_with_fairness<H: ExecutionHost>(
    property: PreparedProperty<'_, '_>,
    state: &ExecutionState<'_, '_>,
    cursors: &[u64],
    fairness_roots: &[u64],
    distance: DistanceMode,
    limits: DiscreteEvaluationLimits,
    host: &mut H,
) -> Result<DiscreteEvaluationBatch<H::Payload>, DiscreteEvaluationError> {
    evaluate_all_internal(
        property,
        state,
        cursors,
        fairness_roots,
        distance,
        limits,
        host,
    )
}

fn evaluate_all_internal<H: ExecutionHost>(
    property: PreparedProperty<'_, '_>,
    state: &ExecutionState<'_, '_>,
    cursors: &[u64],
    fairness_roots: &[u64],
    distance: DistanceMode,
    limits: DiscreteEvaluationLimits,
    host: &mut H,
) -> Result<DiscreteEvaluationBatch<H::Payload>, DiscreteEvaluationError> {
    if property.key != state.property.key || !std::ptr::eq(property.plan, state.property.plan) {
        return Err(DiscreteEvaluationError::PropertyMismatch);
    }
    if cursors.is_empty() {
        return Ok(DiscreteEvaluationBatch {
            completed: Vec::new(),
            stopped_at: None,
        });
    }
    let state_rows = state_rows(state)?;
    let mut anchors = Vec::new();
    anchors
        .try_reserve_exact(cursors.len())
        .map_err(|_| DiscreteEvaluationError::Allocation)?;
    for (index, cursor) in cursors.iter().copied().enumerate() {
        let Some(row) = state_rows
            .iter()
            .position(|(_, metadata)| metadata.cursor == cursor)
        else {
            return Err(DiscreteEvaluationError::AnchorNotRetained { index, cursor });
        };
        anchors.push(row);
    }
    for root in fairness_roots {
        if usize::try_from(*root).map_or(true, |index| index >= property.plan.graph.nodes().len()) {
            return Err(DiscreteEvaluationError::FairnessRootNotPrepared { root: *root });
        }
    }
    let nodes = property.plan.graph.nodes();
    let slots = property.plan.graph.atom_slots();
    let (used_slots, has_past_operator, unbounded_future_nodes, future_nodes) =
        reachable_slots(property, fairness_roots)?;
    #[cfg(feature = "infinite-trace")]
    let open_unbounded_future = {
        matches!(
            state.evaluation_extent(),
            tl_syntax::formula::discrete::DiscreteExtent::Open { .. }
        ) && !state.loop_closed
            && property.plan.graph.profile() == DiscreteProfile::InfiniteTraceV1
            && matches!(property.plan.summary.lookahead, TemporalReach::Unbounded)
    };
    #[cfg(not(feature = "infinite-trace"))]
    let open_unbounded_future = false;
    if !fairness_roots.is_empty()
        && used_slots.iter().any(|slot| {
            !property
                .plan
                .read_order
                .iter()
                .any(|read| usize::try_from(*read).ok() == Some(*slot))
        })
    {
        return Err(DiscreteEvaluationError::FairnessInputsNotRead);
    }
    let setup_work = u64::try_from(nodes.len())
        .ok()
        .and_then(|nodes| {
            let rows = if distance == DistanceMode::Counted {
                u64::try_from(state_rows.len()).ok()?
            } else {
                0
            };
            nodes.checked_add(rows)
        })
        .ok_or(DiscreteEvaluationError::CountOverflow)?;
    let rows = evaluation_rows(
        property,
        state,
        &state_rows,
        fairness_roots,
        unbounded_future_nodes,
        future_nodes,
        distance,
        limits.max_scratch_bytes,
    )?;
    if !fairness_roots.is_empty() && rows.cycle.is_none() {
        return Err(DiscreteEvaluationError::FairnessRequiresLasso);
    }
    let prefix =
        usize::try_from(rows.prepend).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
    for anchor in &mut anchors {
        *anchor = anchor
            .checked_add(prefix)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
    }
    let mut required_past = property.plan.summary.past_reach;
    for root in fairness_roots {
        if let TemporalReach::Finite(required) = required_past {
            required_past = if has_unbounded_past(property, *root)? {
                TemporalReach::Unbounded
            } else {
                TemporalReach::Finite(required.max(maximum_past_offset(property, *root)?))
            };
        }
    }
    let mut unknowns = Vec::new();
    let mut unknown_indices = BTreeMap::new();
    for row in &rows.rows {
        let RowSource::State { storage_index } = row.source else {
            if let RowSource::Open { position } = row.source {
                for slot_index in used_slots.iter().copied() {
                    let slot = slots
                        .get(slot_index)
                        .ok_or(DiscreteEvaluationError::CountOverflow)?
                        .identity();
                    add_unknown(
                        AtomCellKey { position, slot },
                        DiscreteEvaluationReason::MissingCell,
                        &mut unknowns,
                        &mut unknown_indices,
                    );
                }
            }
            continue;
        };
        for slot_order in 0..state.slot_count {
            let slot_index = usize::try_from(
                *property
                    .plan
                    .read_order
                    .get(slot_order)
                    .ok_or(DiscreteEvaluationError::CountOverflow)?,
            )
            .map_err(|_| DiscreteEvaluationError::CountOverflow)?;
            if !used_slots.contains(&slot_index) {
                continue;
            }
            let cell_index = storage_index
                .checked_mul(state.slot_count)
                .and_then(|base| base.checked_add(slot_order))
                .ok_or(DiscreteEvaluationError::CountOverflow)?;
            let Some(cell) = state.cells.get(cell_index).copied().flatten() else {
                continue;
            };
            let reason = match cell {
                AtomCell::Known(_) => continue,
                AtomCell::Missing(_) => DiscreteEvaluationReason::MissingCell,
                AtomCell::Conflicting(_) => DiscreteEvaluationReason::ConflictingCell,
            };
            let slot = slots
                .get(slot_index)
                .ok_or(DiscreteEvaluationError::CountOverflow)?
                .identity();
            let position = row
                .metadata
                .ok_or(DiscreteEvaluationError::CountOverflow)?
                .position;
            add_unknown(
                AtomCellKey { position, slot },
                reason,
                &mut unknowns,
                &mut unknown_indices,
            );
        }
    }
    let mut completed = Vec::new();
    let mut stop = None;
    let Some(completion_count) = completion_count(unknowns.len()) else {
        return Ok(DiscreteEvaluationBatch {
            completed,
            stopped_at: Some((
                0,
                cursors[0],
                DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::Completions),
            )),
        });
    };
    if completion_count > limits.max_completions {
        return Ok(DiscreteEvaluationBatch {
            completed,
            stopped_at: Some((
                0,
                cursors[0],
                DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::Completions),
            )),
        });
    }
    let table_entries = nodes
        .len()
        .checked_mul(rows.rows.len())
        .and_then(|count| count.checked_mul(usize::try_from(completion_count).ok()?))
        .ok_or(DiscreteEvaluationError::CountOverflow)?;
    let table_bytes = table_entries
        .checked_mul(size_of::<Option<MemoValue>>())
        .and_then(|bytes| {
            rows.rows
                .len()
                .checked_mul(size_of::<EvaluationRow>())
                .and_then(|row_bytes| bytes.checked_add(row_bytes))
        })
        .and_then(|bytes| {
            unknowns
                .len()
                .checked_mul(size_of::<UnknownCell>())
                .and_then(|unknown_bytes| bytes.checked_add(unknown_bytes))
        })
        .and_then(|bytes| {
            if distance == DistanceMode::Counted {
                state_rows
                    .len()
                    .checked_add(1)?
                    .checked_mul(size_of::<u64>())
                    .and_then(|prefix_bytes| bytes.checked_add(prefix_bytes))
            } else {
                Some(bytes)
            }
        })
        .ok_or(DiscreteEvaluationError::CountOverflow)?;
    let table_bytes_u64 =
        u64::try_from(table_bytes).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
    if table_bytes_u64 > limits.max_scratch_bytes {
        return Ok(DiscreteEvaluationBatch {
            completed,
            stopped_at: Some((
                0,
                cursors[0],
                DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::ScratchBytes),
            )),
        });
    }
    let reservation = match host.reserve_storage(table_bytes_u64) {
        Ok(reservation) if reservation.bytes() >= table_bytes_u64 => reservation,
        Ok(_) => {
            return Ok(DiscreteEvaluationBatch {
                completed,
                stopped_at: Some((
                    0,
                    cursors[0],
                    DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::ScratchBytes),
                )),
            });
        }
        Err(stop) => {
            return Ok(DiscreteEvaluationBatch {
                completed,
                stopped_at: Some((0, cursors[0], DiscreteEvaluationStop::Host(stop))),
            });
        }
    };
    let _reservation = reservation;
    let counted_prefix = if distance == DistanceMode::Counted {
        let mut prefix = Vec::new();
        prefix
            .try_reserve_exact(
                state_rows
                    .len()
                    .checked_add(1)
                    .ok_or(DiscreteEvaluationError::CountOverflow)?,
            )
            .map_err(|_| DiscreteEvaluationError::Allocation)?;
        prefix.push(0_u64);
        for (index, (_, row)) in state_rows.iter().enumerate() {
            let prior = *prefix
                .last()
                .ok_or(DiscreteEvaluationError::CountOverflow)?;
            let edge = if index == 0 {
                0
            } else {
                u64::from(row.counted_edge)
            };
            prefix.push(
                prior
                    .checked_add(edge)
                    .ok_or(DiscreteEvaluationError::CountOverflow)?,
            );
        }
        Some(prefix)
    } else {
        None
    };
    let mut output_reservations = Vec::new();
    let mut memos = Vec::new();
    memos
        .try_reserve_exact(
            usize::try_from(completion_count)
                .map_err(|_| DiscreteEvaluationError::CountOverflow)?,
        )
        .map_err(|_| DiscreteEvaluationError::Allocation)?;
    for _ in 0..completion_count {
        let mut values = Vec::new();
        values
            .try_reserve_exact(
                nodes
                    .len()
                    .checked_mul(rows.rows.len())
                    .ok_or(DiscreteEvaluationError::CountOverflow)?,
            )
            .map_err(|_| DiscreteEvaluationError::Allocation)?;
        values.resize_with(nodes.len() * rows.rows.len(), || None);
        memos.push(values);
    }
    let mut work = 0_u64;
    let mut completion_work = 0_u64;
    let mut retained_support_bytes = 0_u64;
    for (anchor_index, (&cursor, &anchor_row)) in cursors.iter().zip(&anchors).enumerate() {
        let result_bytes = u64::try_from(
            size_of::<DiscreteEvaluation>()
                .checked_add(size_of::<StorageReservation>())
                .ok_or(DiscreteEvaluationError::CountOverflow)?,
        )
        .map_err(|_| DiscreteEvaluationError::CountOverflow)?;
        let next_result_scratch = table_bytes_u64
            .checked_add(retained_support_bytes)
            .and_then(|value| value.checked_add(result_bytes))
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        if next_result_scratch > limits.max_scratch_bytes {
            stop = Some((
                anchor_index,
                cursor,
                DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::ScratchBytes),
            ));
            break;
        }
        let result_reservation = match host.reserve_storage(result_bytes) {
            Ok(reservation) if reservation.bytes() >= result_bytes => reservation,
            Ok(_) => {
                stop = Some((
                    anchor_index,
                    cursor,
                    DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::ScratchBytes),
                ));
                break;
            }
            Err(host_stop) => {
                stop = Some((
                    anchor_index,
                    cursor,
                    DiscreteEvaluationStop::Host(host_stop),
                ));
                break;
            }
        };
        completed
            .try_reserve(1)
            .map_err(|_| DiscreteEvaluationError::Allocation)?;
        let next_setup_work = work
            .checked_add(setup_work)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        if next_setup_work > limits.max_work {
            stop = Some((
                anchor_index,
                cursor,
                DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::Work),
            ));
            break;
        }
        if setup_work > 0 {
            if let Err(host_stop) = host.charge_work(setup_work) {
                stop = Some((
                    anchor_index,
                    cursor,
                    DiscreteEvaluationStop::Host(host_stop),
                ));
                break;
            }
        }
        work = next_setup_work;
        let retained_anchor = anchor_row.saturating_sub(prefix);
        let available_past = match distance {
            DistanceMode::Position => u64::try_from(retained_anchor).unwrap_or(u64::MAX),
            DistanceMode::Counted => *counted_prefix
                .as_ref()
                .and_then(|prefix| prefix.get(retained_anchor.saturating_add(1)))
                .ok_or(DiscreteEvaluationError::CountOverflow)?,
        };
        let history_missing = has_past_operator
            && state_rows
                .first()
                .is_some_and(|(_, first)| first.position > state.stream.origin)
            && match required_past {
                // Keep one extra counted position before the requested reach:
                // an evicted row can tie the oldest retained row when uncounted
                // edges precede it, and traversal order distinguishes those rows.
                TemporalReach::Finite(required) => match distance {
                    DistanceMode::Position => available_past < required,
                    DistanceMode::Counted => {
                        available_past < required
                            || (available_past == required
                                && !state_rows
                                    .first()
                                    .is_some_and(|(_, first)| first.counted_edge))
                    }
                },
                TemporalReach::Unbounded => true,
            };
        if history_missing {
            stop = Some((
                anchor_index,
                cursor,
                DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::Reach),
            ));
            break;
        }
        if u64::try_from(anchor_index).unwrap_or(u64::MAX) >= limits.max_diagnostic_polls {
            stop = Some((
                anchor_index,
                cursor,
                DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::DiagnosticPolls),
            ));
            break;
        }
        if let Err(host_stop) = host.poll_cancel() {
            stop = Some((
                anchor_index,
                cursor,
                DiscreteEvaluationStop::Host(host_stop),
            ));
            break;
        }
        let next_completion_work = completion_work
            .checked_add(completion_count)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        if next_completion_work > limits.max_completions {
            stop = Some((
                anchor_index,
                cursor,
                DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::Completions),
            ));
            break;
        }
        completion_work = next_completion_work;
        let mut can_be_false = false;
        let mut can_be_true = false;
        let mut extension_stable = true;
        let mut admitted_completions = 0_u64;
        let mut support = BTreeSet::new();
        let mut reason = None;
        let mut decisive = None;
        for (completion, memo) in memos.iter_mut().enumerate() {
            if let Some(cycle) = rows.cycle {
                let mut fair = true;
                let settled_cycle_start = cycle
                    .start
                    .checked_add(cycle.settle_rows)
                    .ok_or(DiscreteEvaluationError::CountOverflow)?;
                for root in fairness_roots {
                    let mut premise_holds = false;
                    for offset in 0..cycle.length {
                        let at = settled_cycle_start
                            .checked_add(offset)
                            .ok_or(DiscreteEvaluationError::CountOverflow)?;
                        match evaluate_node(
                            property,
                            *root,
                            state,
                            &rows.rows,
                            rows.cycle,
                            rows.open_limit,
                            at,
                            distance,
                            completion as u64,
                            &unknown_indices,
                            &unknowns,
                            memo,
                            &mut work,
                            limits.max_work,
                            host,
                        ) {
                            Ok(value) => premise_holds |= value.value,
                            Err(EvalStop::Host(host_stop)) => {
                                stop = Some((
                                    anchor_index,
                                    cursor,
                                    DiscreteEvaluationStop::Host(host_stop),
                                ));
                                break;
                            }
                            Err(EvalStop::Work) => {
                                stop = Some((
                                    anchor_index,
                                    cursor,
                                    DiscreteEvaluationStop::Limit(
                                        DiscreteEvaluationStopLimit::Work,
                                    ),
                                ));
                                break;
                            }
                            Err(EvalStop::Allocation) => {
                                stop = Some((
                                    anchor_index,
                                    cursor,
                                    DiscreteEvaluationStop::Limit(
                                        DiscreteEvaluationStopLimit::Allocation,
                                    ),
                                ));
                                break;
                            }
                        }
                        if premise_holds || stop.is_some() {
                            break;
                        }
                    }
                    if stop.is_some() {
                        break;
                    }
                    fair &= premise_holds;
                    if !fair {
                        break;
                    }
                }
                if stop.is_some() {
                    break;
                }
                if !fair {
                    continue;
                }
            }
            admitted_completions = admitted_completions
                .checked_add(1)
                .ok_or(DiscreteEvaluationError::CountOverflow)?;
            match evaluate_node(
                property,
                property.root(),
                state,
                &rows.rows,
                rows.cycle,
                rows.open_limit,
                anchor_row,
                distance,
                completion as u64,
                &unknown_indices,
                &unknowns,
                memo,
                &mut work,
                limits.max_work,
                host,
            ) {
                Ok(value) => {
                    can_be_true |= value.value;
                    can_be_false |= !value.value;
                    extension_stable &= value.extension_stable;
                    decisive = decisive.or(value.decisive);
                    support.extend(value.support);
                    reason = reason.or(value.reason);
                }
                Err(EvalStop::Host(host_stop)) => {
                    stop = Some((
                        anchor_index,
                        cursor,
                        DiscreteEvaluationStop::Host(host_stop),
                    ));
                    break;
                }
                Err(EvalStop::Work) => {
                    stop = Some((
                        anchor_index,
                        cursor,
                        DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::Work),
                    ));
                    break;
                }
                Err(EvalStop::Allocation) => {
                    stop = Some((
                        anchor_index,
                        cursor,
                        DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::Allocation),
                    ));
                    break;
                }
            }
        }
        if stop.is_some() {
            break;
        }
        if admitted_completions == 0 {
            // The result header is still part of the returned batch even when
            // fairness removes every completion. Keep its reservation alive
            // exactly as for an ordinary result.
            retained_support_bytes = retained_support_bytes
                .checked_add(result_reservation.bytes())
                .ok_or(DiscreteEvaluationError::CountOverflow)?;
            output_reservations
                .try_reserve(1)
                .map_err(|_| DiscreteEvaluationError::Allocation)?;
            output_reservations.push(result_reservation);
            let (_, anchor) = state_rows
                .get(anchor_row.saturating_sub(prefix))
                .copied()
                .ok_or(DiscreteEvaluationError::CountOverflow)?;
            completed.push(DiscreteEvaluation {
                cursor,
                position: anchor.position,
                active: anchor.active,
                possibilities: DiscreteEvaluationPossibilities::NoFairCompletion,
                reason: Some(DiscreteEvaluationReason::NoFairCompletion),
                support: Vec::new(),
                decisive_atom: None,
                decisive_position: None,
            });
            continue;
        }
        let (_, anchor) = state_rows
            .get(anchor_row.saturating_sub(prefix))
            .copied()
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        let support_units =
            u64::try_from(support.len()).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
        let next_work = work
            .checked_add(support_units)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        if next_work > limits.max_work {
            stop = Some((
                anchor_index,
                cursor,
                DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::Work),
            ));
            break;
        }
        let support_bytes = support
            .len()
            .checked_mul(size_of::<AtomCellKey>())
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        let support_bytes_u64 =
            u64::try_from(support_bytes).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
        let total_scratch = table_bytes_u64
            .checked_add(retained_support_bytes)
            .and_then(|value| value.checked_add(result_bytes))
            .and_then(|value| value.checked_add(support_bytes_u64))
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        if total_scratch > limits.max_scratch_bytes {
            stop = Some((
                anchor_index,
                cursor,
                DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::ScratchBytes),
            ));
            break;
        }
        let support_reservation = match host.reserve_storage(support_bytes_u64) {
            Ok(reservation) if reservation.bytes() >= support_bytes_u64 => reservation,
            Ok(_) => {
                stop = Some((
                    anchor_index,
                    cursor,
                    DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::ScratchBytes),
                ));
                break;
            }
            Err(host_stop) => {
                stop = Some((
                    anchor_index,
                    cursor,
                    DiscreteEvaluationStop::Host(host_stop),
                ));
                break;
            }
        };
        let mut support_keys = Vec::new();
        if support_keys.try_reserve_exact(support.len()).is_err() {
            stop = Some((
                anchor_index,
                cursor,
                DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::Allocation),
            ));
            break;
        }
        if let Err(host_stop) = host.charge_work(support_units) {
            stop = Some((
                anchor_index,
                cursor,
                DiscreteEvaluationStop::Host(host_stop),
            ));
            break;
        }
        work = next_work;
        let has_open_support = rows.open_limit.is_some() && !support.is_empty();
        support_keys.extend(support);
        output_reservations
            .try_reserve(2)
            .map_err(|_| DiscreteEvaluationError::Allocation)?;
        retained_support_bytes = retained_support_bytes
            .checked_add(result_reservation.bytes())
            .and_then(|value| value.checked_add(support_reservation.bytes()))
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        output_reservations.push(result_reservation);
        output_reservations.push(support_reservation);
        let possibilities = possibilities(can_be_false, can_be_true);
        let unresolved_open_future = open_unbounded_future && !extension_stable && has_open_support;
        let possibilities = if unresolved_open_future {
            DiscreteEvaluationPossibilities::Both
        } else {
            possibilities
        };
        let reason = if unresolved_open_future && reason.is_none() {
            Some(DiscreteEvaluationReason::OpenBoundary)
        } else {
            reason
        };
        let decisive = if possibilities == DiscreteEvaluationPossibilities::Both {
            None
        } else {
            decisive
        };
        completed.push(DiscreteEvaluation {
            cursor,
            position: anchor.position,
            active: anchor.active,
            possibilities,
            reason,
            decisive_atom: decisive,
            decisive_position: decisive.map(|key: AtomCellKey| key.position),
            support: support_keys,
        });
    }
    Ok(DiscreteEvaluationBatch {
        completed,
        stopped_at: stop,
    })
}

fn reachable_slots(
    property: PreparedProperty<'_, '_>,
    extra_roots: &[u64],
) -> Result<(BTreeSet<usize>, bool, usize, usize), DiscreteEvaluationError> {
    let nodes = property.plan.graph.nodes();
    let mut pending = Vec::new();
    pending
        .try_reserve_exact(
            nodes
                .len()
                .checked_add(extra_roots.len())
                .ok_or(DiscreteEvaluationError::CountOverflow)?,
        )
        .map_err(|_| DiscreteEvaluationError::Allocation)?;
    pending.push(property.root());
    pending.extend(extra_roots.iter().copied());
    let mut visited = BTreeSet::new();
    let mut slots = BTreeSet::new();
    let mut has_past_operator = false;
    while let Some(node_index) = pending.pop() {
        if !visited.insert(node_index) {
            continue;
        }
        let index =
            usize::try_from(node_index).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
        let node = nodes
            .get(index)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        has_past_operator |= matches!(
            node.kind,
            DiscreteNodeKind::Once { .. }
                | DiscreteNodeKind::Historically { .. }
                | DiscreteNodeKind::StrongPrevious { .. }
                | DiscreteNodeKind::Since { .. }
                | DiscreteNodeKind::Triggered { .. }
        );
        match node.kind {
            DiscreteNodeKind::False | DiscreteNodeKind::True => {}
            DiscreteNodeKind::Atom { slot } => {
                slots.insert(
                    usize::try_from(slot).map_err(|_| DiscreteEvaluationError::CountOverflow)?,
                );
            }
            DiscreteNodeKind::Not { operand }
            | DiscreteNodeKind::StrongPrevious { operand }
            | DiscreteNodeKind::Future { operand, .. }
            | DiscreteNodeKind::Globally { operand, .. }
            | DiscreteNodeKind::Once { operand, .. }
            | DiscreteNodeKind::Historically { operand, .. } => pending.push(operand),
            DiscreteNodeKind::And { left, right }
            | DiscreteNodeKind::Or { left, right }
            | DiscreteNodeKind::Implies { left, right }
            | DiscreteNodeKind::Equivalent { left, right }
            | DiscreteNodeKind::Until { left, right, .. }
            | DiscreteNodeKind::Release { left, right, .. }
            | DiscreteNodeKind::Since { left, right, .. }
            | DiscreteNodeKind::Triggered { left, right, .. } => {
                pending
                    .try_reserve(2)
                    .map_err(|_| DiscreteEvaluationError::Allocation)?;
                pending.push(left);
                pending.push(right);
            }
        }
    }
    let mut values = Vec::new();
    values
        .try_reserve_exact(nodes.len())
        .map_err(|_| DiscreteEvaluationError::Allocation)?;
    values.resize(nodes.len(), None::<(usize, usize)>);
    let mut roots = Vec::new();
    roots
        .try_reserve_exact(extra_roots.len().saturating_add(1))
        .map_err(|_| DiscreteEvaluationError::Allocation)?;
    roots.push(property.root());
    roots.extend(extra_roots.iter().copied());
    for root in roots.iter().copied() {
        let mut pending = Vec::new();
        pending
            .try_reserve_exact(nodes.len())
            .map_err(|_| DiscreteEvaluationError::Allocation)?;
        let root_index =
            usize::try_from(root).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
        pending.push((root_index, false));
        while let Some((index, leaving)) = pending.pop() {
            if values.get(index).is_some_and(Option::is_some) {
                continue;
            }
            let node = nodes
                .get(index)
                .ok_or(DiscreteEvaluationError::CountOverflow)?;
            if !leaving {
                pending
                    .try_reserve(1)
                    .map_err(|_| DiscreteEvaluationError::Allocation)?;
                pending.push((index, true));
                for child in node_children(node.kind).into_iter().flatten() {
                    let child = usize::try_from(child)
                        .map_err(|_| DiscreteEvaluationError::CountOverflow)?;
                    if values.get(child).is_none_or(Option::is_none) {
                        pending
                            .try_reserve(1)
                            .map_err(|_| DiscreteEvaluationError::Allocation)?;
                        pending.push((child, false));
                    }
                }
                continue;
            }
            let mut unbounded_child = 0_usize;
            let mut future_child = 0_usize;
            for child in node_children(node.kind).into_iter().flatten() {
                let child =
                    usize::try_from(child).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
                let (unbounded, future) = values
                    .get(child)
                    .and_then(|value| *value)
                    .ok_or(DiscreteEvaluationError::CountOverflow)?;
                unbounded_child = unbounded_child.max(unbounded);
                future_child = future_child.max(future);
            }
            let is_future = matches!(
                node.kind,
                DiscreteNodeKind::Future { .. }
                    | DiscreteNodeKind::Globally { .. }
                    | DiscreteNodeKind::Until { .. }
                    | DiscreteNodeKind::Release { .. }
            );
            let is_unbounded = matches!(
                node.kind,
                DiscreteNodeKind::Future { interval, .. }
                    | DiscreteNodeKind::Globally { interval, .. }
                    | DiscreteNodeKind::Until { interval, .. }
                    | DiscreteNodeKind::Release { interval, .. }
                    if interval.end.is_none()
            );
            *values
                .get_mut(index)
                .ok_or(DiscreteEvaluationError::CountOverflow)? = Some((
                unbounded_child
                    .checked_add(usize::from(is_unbounded))
                    .ok_or(DiscreteEvaluationError::CountOverflow)?,
                future_child
                    .checked_add(usize::from(is_future))
                    .ok_or(DiscreteEvaluationError::CountOverflow)?,
            ));
        }
    }
    let mut unbounded_depth = 0_usize;
    let mut future_depth = 0_usize;
    for root in roots {
        let index = usize::try_from(root).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
        let (unbounded, future) = values
            .get(index)
            .and_then(|value| *value)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        unbounded_depth = unbounded_depth.max(unbounded);
        future_depth = future_depth.max(future);
    }
    Ok((slots, has_past_operator, unbounded_depth, future_depth))
}

struct EvaluationRows {
    rows: Vec<EvaluationRow>,
    prepend: u64,
    cycle: Option<CycleRange>,
    open_limit: Option<usize>,
}

#[derive(Clone, Copy)]
struct CycleRange {
    start: usize,
    length: usize,
    settle_rows: usize,
    zero_count: bool,
}

fn state_rows(
    state: &ExecutionState<'_, '_>,
) -> Result<Vec<(usize, CarriedPosition)>, DiscreteEvaluationError> {
    let mut rows = Vec::new();
    rows.try_reserve_exact(state.len)
        .map_err(|_| DiscreteEvaluationError::Allocation)?;
    for offset in 0..state.len {
        let storage_index = (state.start + offset) % state.positions.len();
        if let Some(row) = state.positions[storage_index] {
            rows.push((storage_index, row));
        }
    }
    Ok(rows)
}

fn minimum_future_offset(
    property: PreparedProperty<'_, '_>,
    root: u64,
) -> Result<u64, DiscreteEvaluationError> {
    required_temporal_offset(property, root, true)
}

fn maximum_past_offset(
    property: PreparedProperty<'_, '_>,
    root: u64,
) -> Result<u64, DiscreteEvaluationError> {
    required_temporal_offset(property, root, false)
}

fn required_temporal_offset(
    property: PreparedProperty<'_, '_>,
    root: u64,
    future: bool,
) -> Result<u64, DiscreteEvaluationError> {
    let nodes = property.plan.graph.nodes();
    let mut values = Vec::new();
    values
        .try_reserve_exact(nodes.len())
        .map_err(|_| DiscreteEvaluationError::Allocation)?;
    values.resize(nodes.len(), None);
    let mut pending = Vec::new();
    pending
        .try_reserve_exact(nodes.len())
        .map_err(|_| DiscreteEvaluationError::Allocation)?;
    let root = usize::try_from(root).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
    pending.push((root, false));
    while let Some((node_index, leaving)) = pending.pop() {
        if values.get(node_index).is_some_and(Option::is_some) {
            continue;
        }
        let node = nodes
            .get(node_index)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        if !leaving {
            pending
                .try_reserve(1)
                .map_err(|_| DiscreteEvaluationError::Allocation)?;
            pending.push((node_index, true));
            for child in node_children(node.kind).into_iter().flatten() {
                let child =
                    usize::try_from(child).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
                if values.get(child).is_none_or(Option::is_none) {
                    pending
                        .try_reserve(1)
                        .map_err(|_| DiscreteEvaluationError::Allocation)?;
                    pending.push((child, false));
                }
            }
            continue;
        }
        let mut offset = 0_u64;
        for child in node_children(node.kind).into_iter().flatten() {
            let child =
                usize::try_from(child).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
            offset = offset.max(
                values
                    .get(child)
                    .and_then(|value| *value)
                    .ok_or(DiscreteEvaluationError::CountOverflow)?,
            );
        }
        let interval_extent = match (future, node.kind) {
            (
                true,
                DiscreteNodeKind::Future { interval, .. }
                | DiscreteNodeKind::Globally { interval, .. }
                | DiscreteNodeKind::Until { interval, .. }
                | DiscreteNodeKind::Release { interval, .. },
            )
            | (
                false,
                DiscreteNodeKind::Once { interval, .. }
                | DiscreteNodeKind::Historically { interval, .. }
                | DiscreteNodeKind::Since { interval, .. }
                | DiscreteNodeKind::Triggered { interval, .. },
            ) => interval.end.unwrap_or(interval.start),
            (false, DiscreteNodeKind::StrongPrevious { .. }) => 1,
            _ => 0,
        };
        let offset = offset
            .checked_add(interval_extent)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        *values
            .get_mut(node_index)
            .ok_or(DiscreteEvaluationError::CountOverflow)? = Some(offset);
    }
    values
        .get(root)
        .and_then(|value| *value)
        .ok_or(DiscreteEvaluationError::CountOverflow)
}

fn has_unbounded_past(
    property: PreparedProperty<'_, '_>,
    root: u64,
) -> Result<bool, DiscreteEvaluationError> {
    let nodes = property.plan.graph.nodes();
    let mut pending = Vec::new();
    pending
        .try_reserve_exact(nodes.len())
        .map_err(|_| DiscreteEvaluationError::Allocation)?;
    pending.push(root);
    let mut visited = BTreeSet::new();
    while let Some(node_index) = pending.pop() {
        if !visited.insert(node_index) {
            continue;
        }
        let index =
            usize::try_from(node_index).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
        let node = nodes
            .get(index)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        if matches!(
            node.kind,
            DiscreteNodeKind::Once {
                interval: tl_syntax::formula::discrete::DiscreteInterval { end: None, .. },
                ..
            } | DiscreteNodeKind::Historically {
                interval: tl_syntax::formula::discrete::DiscreteInterval { end: None, .. },
                ..
            } | DiscreteNodeKind::Since {
                interval: tl_syntax::formula::discrete::DiscreteInterval { end: None, .. },
                ..
            } | DiscreteNodeKind::Triggered {
                interval: tl_syntax::formula::discrete::DiscreteInterval { end: None, .. },
                ..
            }
        ) {
            return Ok(true);
        }
        for child in node_children(node.kind).into_iter().flatten() {
            pending
                .try_reserve(1)
                .map_err(|_| DiscreteEvaluationError::Allocation)?;
            pending.push(child);
        }
    }
    Ok(false)
}

fn node_children(kind: DiscreteNodeKind) -> [Option<u64>; 2] {
    match kind {
        DiscreteNodeKind::False | DiscreteNodeKind::True | DiscreteNodeKind::Atom { .. } => {
            [None, None]
        }
        DiscreteNodeKind::Not { operand }
        | DiscreteNodeKind::Future { operand, .. }
        | DiscreteNodeKind::Globally { operand, .. }
        | DiscreteNodeKind::Once { operand, .. }
        | DiscreteNodeKind::Historically { operand, .. }
        | DiscreteNodeKind::StrongPrevious { operand } => [Some(operand), None],
        DiscreteNodeKind::And { left, right }
        | DiscreteNodeKind::Or { left, right }
        | DiscreteNodeKind::Implies { left, right }
        | DiscreteNodeKind::Equivalent { left, right }
        | DiscreteNodeKind::Until { left, right, .. }
        | DiscreteNodeKind::Release { left, right, .. }
        | DiscreteNodeKind::Since { left, right, .. }
        | DiscreteNodeKind::Triggered { left, right, .. } => [Some(left), Some(right)],
    }
}

/// Implements: FR-044-AC-12
fn evaluation_rows(
    property: PreparedProperty<'_, '_>,
    state: &ExecutionState<'_, '_>,
    state_rows: &[(usize, CarriedPosition)],
    fairness_roots: &[u64],
    unbounded_future_nodes: usize,
    future_nodes: usize,
    distance: DistanceMode,
    max_scratch_bytes: u64,
) -> Result<EvaluationRows, DiscreteEvaluationError> {
    let first = state_rows.first().map(|(_, row)| *row).ok_or(
        DiscreteEvaluationError::AnchorNotRetained {
            index: 0,
            cursor: 0,
        },
    )?;
    let last = state_rows.last().map(|(_, row)| *row).ok_or(
        DiscreteEvaluationError::AnchorNotRetained {
            index: 0,
            cursor: 0,
        },
    )?;
    let mut past = match property.plan.summary.past_reach {
        TemporalReach::Finite(value) if first.position == state.stream.origin => value,
        TemporalReach::Finite(_) => 0,
        TemporalReach::Unbounded
            if property.plan.graph.profile() == DiscreteProfile::InfiniteTraceV1 =>
        {
            0
        }
        TemporalReach::Unbounded => return Err(DiscreteEvaluationError::UnboundedPastReach),
    };
    for root in fairness_roots {
        past = past.max(maximum_past_offset(property, *root)?);
    }
    let is_open = matches!(
        state.evaluation_extent(),
        tl_syntax::formula::discrete::DiscreteExtent::Open { .. }
    );
    let mut future_floor = minimum_future_offset(property, property.root())?;
    for root in fairness_roots {
        future_floor = future_floor.max(minimum_future_offset(property, *root)?);
    }
    let future = match property.plan.summary.lookahead {
        TemporalReach::Finite(value) => value.max(future_floor),
        TemporalReach::Unbounded => {
            unbounded_future_width(property.plan.graph.nodes().len(), future_floor)?
        }
    };
    if !is_open {
        if let tl_syntax::formula::discrete::DiscreteExtent::Closed { last: end } =
            state.evaluation_extent()
        {
            if last.position < end {
                return Err(DiscreteEvaluationError::ClosedWordIncomplete);
            }
        }
    }
    #[allow(unused_mut)]
    let mut future = future;
    #[cfg(feature = "infinite-trace")]
    let mut loop_rows = Vec::new();
    #[cfg(not(feature = "infinite-trace"))]
    let loop_rows = Vec::new();
    #[cfg(not(feature = "infinite-trace"))]
    let _ = distance;
    #[cfg(not(feature = "infinite-trace"))]
    let _ = unbounded_future_nodes;
    #[cfg(not(feature = "infinite-trace"))]
    let _ = future_nodes;
    #[cfg(feature = "infinite-trace")]
    let mut cycle_start_state_index = None;
    #[cfg(feature = "infinite-trace")]
    let mut cycle_settle_rows = None;
    #[cfg(feature = "infinite-trace")]
    if state.loop_closed {
        let closure_index = state_rows
            .iter()
            .position(|(_, row)| row.closes_loop)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        let closure = state_rows[closure_index].1;
        let loop_start = closure
            .loop_start
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        let loop_start_index = state_rows
            .iter()
            .position(|(_, row)| !row.closes_loop && row.position == loop_start)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        let cycle_start = loop_start_index
            .checked_add(1)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        cycle_start_state_index = Some(loop_start_index);
        if cycle_start > closure_index {
            return Err(DiscreteEvaluationError::CountOverflow);
        }
        loop_rows
            .try_reserve_exact(closure_index - cycle_start + 1)
            .map_err(|_| DiscreteEvaluationError::Allocation)?;
        loop_rows.extend((cycle_start..=closure_index).map(|index| state_rows[index]));
        let loop_length =
            u64::try_from(loop_rows.len()).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
        let past_margin = past;
        let counted_progress = loop_rows
            .iter()
            .filter(|(_, metadata)| metadata.counted_edge)
            .count();
        let recurrence_rows = loop_length
            .checked_mul(
                u64::try_from(property.plan.graph.nodes().len())
                    .map_err(|_| DiscreteEvaluationError::CountOverflow)?
                    .checked_add(1)
                    .ok_or(DiscreteEvaluationError::CountOverflow)?,
            )
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        let mut unbounded_past =
            matches!(property.plan.summary.past_reach, TemporalReach::Unbounded);
        for root in fairness_roots {
            unbounded_past |= has_unbounded_past(property, *root)?;
        }
        let past_rows = if unbounded_past {
            match distance {
                DistanceMode::Position => recurrence_rows
                    .checked_add(past_margin)
                    .ok_or(DiscreteEvaluationError::CountOverflow)?,
                DistanceMode::Counted if counted_progress == 0 => recurrence_rows,
                DistanceMode::Counted => {
                    let counted_progress = u64::try_from(counted_progress)
                        .map_err(|_| DiscreteEvaluationError::CountOverflow)?;
                    let reach_cycles = past_margin
                        .checked_add(counted_progress - 1)
                        .ok_or(DiscreteEvaluationError::CountOverflow)?
                        / counted_progress;
                    let cycles = reach_cycles
                        .checked_add(1)
                        .and_then(|cycles| {
                            cycles.checked_add(
                                u64::try_from(property.plan.graph.nodes().len())
                                    .ok()?
                                    .checked_add(1)?,
                            )
                        })
                        .ok_or(DiscreteEvaluationError::CountOverflow)?;
                    cycles
                        .checked_mul(loop_length)
                        .ok_or(DiscreteEvaluationError::CountOverflow)?
                }
            }
        } else {
            match distance {
                DistanceMode::Position => past_margin,
                DistanceMode::Counted if counted_progress == 0 => recurrence_rows,
                DistanceMode::Counted => {
                    let counted_progress = u64::try_from(counted_progress)
                        .map_err(|_| DiscreteEvaluationError::CountOverflow)?;
                    let cycles = past_margin
                        .checked_add(counted_progress - 1)
                        .ok_or(DiscreteEvaluationError::CountOverflow)?
                        / counted_progress;
                    let cycles = cycles
                        .checked_add(1)
                        .ok_or(DiscreteEvaluationError::CountOverflow)?;
                    cycles
                        .checked_mul(loop_length)
                        .ok_or(DiscreteEvaluationError::CountOverflow)?
                }
            }
        };
        let lookahead = match distance {
            DistanceMode::Position => future,
            DistanceMode::Counted => future
                .checked_mul(loop_length.max(1))
                .ok_or(DiscreteEvaluationError::CountOverflow)?,
        };
        cycle_settle_rows = Some(
            property
                .plan
                .graph
                .nodes()
                .len()
                .checked_add(
                    usize::try_from(past_rows)
                        .map_err(|_| DiscreteEvaluationError::CountOverflow)?,
                )
                .ok_or(DiscreteEvaluationError::CountOverflow)?,
        );
        let settle_rows = u64::try_from(property.plan.graph.nodes().len())
            .map_err(|_| DiscreteEvaluationError::CountOverflow)?
            .checked_add(past_rows)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        let candidate_span = settle_rows
            .checked_add(loop_length)
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        let nested_depth = if distance == DistanceMode::Counted && counted_progress == 0 {
            future_nodes
        } else {
            unbounded_future_nodes
        };
        let nested_windows =
            u64::try_from(nested_depth).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
        let extra = candidate_span
            .checked_mul(nested_windows)
            .and_then(|value| value.checked_add(settle_rows))
            .and_then(|value| value.checked_add(lookahead))
            .ok_or(DiscreteEvaluationError::CountOverflow)?;
        future = extra;
    }
    let past_usize = usize::try_from(past).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
    #[cfg(feature = "infinite-trace")]
    let cycle = cycle_start_state_index.map(|index| CycleRange {
        start: past_usize + index,
        length: loop_rows.len(),
        settle_rows: cycle_settle_rows.unwrap_or(property.plan.graph.nodes().len()),
        zero_count: distance == DistanceMode::Counted
            && loop_rows.iter().all(|(_, row)| !row.counted_edge),
    });
    #[cfg(not(feature = "infinite-trace"))]
    let cycle = None;
    let state_len = state_rows.len();
    let future_usize =
        usize::try_from(future).map_err(|_| DiscreteEvaluationError::CountOverflow)?;
    let row_count = past_usize
        .checked_add(state_len)
        .and_then(|count| count.checked_add(future_usize))
        .ok_or(DiscreteEvaluationError::CountOverflow)?;
    let open_limit = if is_open && cycle.is_none() {
        Some(row_count.saturating_sub(property.plan.graph.nodes().len()))
    } else {
        None
    };
    let estimated = row_count
        .checked_mul(size_of::<EvaluationRow>())
        .and_then(|bytes| {
            bytes.checked_add(
                state_len
                    .checked_mul(state.slot_count)?
                    .checked_mul(size_of::<Option<AtomCell>>())?,
            )
        })
        .and_then(|bytes| u64::try_from(bytes).ok())
        .ok_or(DiscreteEvaluationError::CountOverflow)?;
    if estimated > max_scratch_bytes {
        return Err(DiscreteEvaluationError::CountOverflow);
    }
    let mut rows = Vec::new();
    rows.try_reserve_exact(row_count)
        .map_err(|_| DiscreteEvaluationError::Allocation)?;
    for _ in 0..past_usize {
        rows.push(EvaluationRow {
            source: RowSource::False,
            metadata: None,
            counted_edge: true,
        });
    }
    for (storage_index, metadata) in state_rows.iter().copied() {
        let origin_row = state_rows.first().is_some_and(|(first_index, first)| {
            *first_index == storage_index && first.position == state.stream.origin
        });
        rows.push(EvaluationRow {
            source: if metadata.synthetic_false {
                RowSource::False
            } else {
                RowSource::State { storage_index }
            },
            metadata: Some(metadata),
            counted_edge: if origin_row {
                true
            } else {
                metadata.counted_edge
            },
        });
    }
    let mut position = last.position;
    if !loop_rows.is_empty() {
        for offset in 0..future_usize {
            let (storage_index, metadata) = loop_rows[offset % loop_rows.len()];
            rows.push(EvaluationRow {
                source: RowSource::State { storage_index },
                metadata: Some(metadata),
                counted_edge: metadata.counted_edge,
            });
        }
    } else {
        for _ in 0..future_usize {
            position = position
                .checked_add(1)
                .ok_or(DiscreteEvaluationError::CountOverflow)?;
            rows.push(EvaluationRow {
                source: if is_open {
                    RowSource::Open { position }
                } else {
                    RowSource::False
                },
                metadata: None,
                counted_edge: true,
            });
        }
    }
    Ok(EvaluationRows {
        rows,
        prepend: past,
        cycle,
        open_limit,
    })
}

fn unbounded_future_width(nodes: usize, future_floor: u64) -> Result<u64, DiscreteEvaluationError> {
    u64::try_from(nodes)
        .ok()
        .and_then(|nodes| nodes.checked_add(1))
        .and_then(|convergence| future_floor.checked_add(convergence))
        .ok_or(DiscreteEvaluationError::CountOverflow)
}

fn add_unknown(
    key: AtomCellKey,
    reason: DiscreteEvaluationReason,
    unknowns: &mut Vec<UnknownCell>,
    indices: &mut BTreeMap<AtomCellKey, usize>,
) {
    if let Some(index) = indices.get(&key).copied() {
        if reason == DiscreteEvaluationReason::ConflictingCell {
            if let Some(unknown) = unknowns.get_mut(index) {
                unknown.reason = reason;
            }
        }
        return;
    }
    let index = unknowns.len();
    unknowns.push(UnknownCell { reason });
    indices.insert(key, index);
}

fn completion_count(unknowns: usize) -> Option<u64> {
    if unknowns >= u64::BITS as usize {
        return None;
    }
    1_u64.checked_shl(u32::try_from(unknowns).ok()?)
}

enum EvalStop<P> {
    Host(HostStop<P>),
    Work,
    Allocation,
}

#[allow(clippy::too_many_arguments)]
fn evaluate_node<H: ExecutionHost>(
    property: PreparedProperty<'_, '_>,
    root: u64,
    state: &ExecutionState<'_, '_>,
    rows: &[EvaluationRow],
    cycle: Option<CycleRange>,
    open_limit: Option<usize>,
    anchor: usize,
    distance: DistanceMode,
    completion: u64,
    unknown_indices: &BTreeMap<AtomCellKey, usize>,
    unknowns: &[UnknownCell],
    memo: &mut [Option<MemoValue>],
    work: &mut u64,
    max_work: u64,
    host: &mut H,
) -> Result<MemoValue, EvalStop<H::Payload>> {
    let node_count = property.plan.graph.nodes().len();
    let row_count = rows.len();
    let root = usize::try_from(root).map_err(|_| EvalStop::Allocation)?;
    let mut stack = Vec::new();
    stack
        .try_reserve_exact(1)
        .map_err(|_| EvalStop::Allocation)?;
    stack.push((root, anchor, false));
    while let Some((node_index, row_index, leaving)) = stack.pop() {
        let key = node_index
            .checked_mul(row_count)
            .and_then(|base| base.checked_add(row_index))
            .ok_or(EvalStop::Allocation)?;
        *work = work.checked_add(1).ok_or(EvalStop::Work)?;
        if *work > max_work {
            return Err(EvalStop::Work);
        }
        host.charge_work(1).map_err(EvalStop::Host)?;
        if memo.get(key).is_some_and(Option::is_some) {
            continue;
        }
        let node = property
            .plan
            .graph
            .nodes()
            .get(node_index)
            .ok_or(EvalStop::Allocation)?;
        if !leaving {
            stack.try_reserve(1).map_err(|_| EvalStop::Allocation)?;
            stack.push((node_index, row_index, true));
            let dependencies =
                dependencies(node.kind, row_index, rows, cycle, open_limit, distance)
                    .map_err(|_| EvalStop::Allocation)?;
            for (child, child_row) in dependencies.into_iter().rev() {
                let child = usize::try_from(child).map_err(|_| EvalStop::Allocation)?;
                if child >= node_count || child_row >= row_count {
                    return Err(EvalStop::Allocation);
                }
                let child_key = child
                    .checked_mul(row_count)
                    .and_then(|base| base.checked_add(child_row))
                    .ok_or(EvalStop::Allocation)?;
                if memo.get(child_key).is_none_or(Option::is_none) {
                    stack.try_reserve(1).map_err(|_| EvalStop::Allocation)?;
                    stack.push((child, child_row, false));
                }
            }
            continue;
        }
        let result = evaluate_kind(
            node.kind,
            row_index,
            rows,
            cycle,
            open_limit,
            distance,
            row_count,
            memo,
            node_count,
            property,
            state,
            completion,
            unknown_indices,
            unknowns,
        )
        .map_err(|_| EvalStop::Allocation)?;
        let destination = memo.get_mut(key).ok_or(EvalStop::Allocation)?;
        *destination = Some(result);
    }
    let key = root
        .checked_mul(row_count)
        .and_then(|base| base.checked_add(anchor))
        .ok_or(EvalStop::Allocation)?;
    memo.get(key)
        .and_then(Option::as_ref)
        .cloned()
        .ok_or(EvalStop::Allocation)
}

fn dependencies(
    kind: DiscreteNodeKind,
    row: usize,
    rows: &[EvaluationRow],
    cycle: Option<CycleRange>,
    open_limit: Option<usize>,
    distance: DistanceMode,
) -> Result<Vec<(u64, usize)>, ()> {
    let mut result = Vec::new();
    match kind {
        DiscreteNodeKind::False | DiscreteNodeKind::True | DiscreteNodeKind::Atom { .. } => {}
        DiscreteNodeKind::Not { operand } => push_dependency(&mut result, (operand, row))?,
        DiscreteNodeKind::StrongPrevious { operand } => {
            for candidate in candidates(rows, row, true, 1, Some(1), cycle, open_limit, distance)? {
                push_dependency(&mut result, (operand, candidate))?;
            }
        }
        DiscreteNodeKind::And { left, right }
        | DiscreteNodeKind::Or { left, right }
        | DiscreteNodeKind::Implies { left, right }
        | DiscreteNodeKind::Equivalent { left, right } => {
            push_dependency(&mut result, (left, row))?;
            push_dependency(&mut result, (right, row))?;
        }
        DiscreteNodeKind::Future { interval, operand }
        | DiscreteNodeKind::Globally { interval, operand }
        | DiscreteNodeKind::Once { interval, operand }
        | DiscreteNodeKind::Historically { interval, operand } => {
            let past = matches!(
                kind,
                DiscreteNodeKind::Once { .. } | DiscreteNodeKind::Historically { .. }
            );
            for candidate in candidates(
                rows,
                row,
                past,
                interval.start,
                interval.end,
                cycle,
                open_limit,
                distance,
            )? {
                push_dependency(&mut result, (operand, candidate))?;
            }
        }
        DiscreteNodeKind::Until {
            interval,
            left,
            right,
        }
        | DiscreteNodeKind::Release {
            interval,
            left,
            right,
        }
        | DiscreteNodeKind::Since {
            interval,
            left,
            right,
        }
        | DiscreteNodeKind::Triggered {
            interval,
            left,
            right,
        } => {
            let past = matches!(
                kind,
                DiscreteNodeKind::Since { .. } | DiscreteNodeKind::Triggered { .. }
            );
            let targets = candidates(
                rows,
                row,
                past,
                interval.start,
                interval.end,
                cycle,
                open_limit,
                distance,
            )?;
            for target in targets {
                push_dependency(&mut result, (right, target))?;
                let path = guard_path(rows, row, target, past, interval.start, distance)?;
                result.try_reserve(path.len()).map_err(|_| ())?;
                result.extend(path.into_iter().map(|index| (left, index)));
            }
        }
    }
    result.sort_unstable();
    result.dedup();
    Ok(result)
}

fn push_dependency(result: &mut Vec<(u64, usize)>, value: (u64, usize)) -> Result<(), ()> {
    result.try_reserve(1).map_err(|_| ())?;
    result.push(value);
    Ok(())
}

fn candidates(
    rows: &[EvaluationRow],
    anchor: usize,
    past: bool,
    start: u64,
    end: Option<u64>,
    cycle: Option<CycleRange>,
    open_limit: Option<usize>,
    distance_mode: DistanceMode,
) -> Result<Vec<usize>, ()> {
    let mut result = Vec::new();
    let mut offset = 0_u64;
    let mut row = anchor;
    let mut in_cycle_window = false;
    let mut cycle_steps = 0_usize;
    let mut row_limit = rows.len().checked_sub(1).ok_or(())?;
    if end.is_none() && !past && cycle.is_none() {
        if let Some(limit) = open_limit {
            row_limit = row_limit.min(limit);
        }
    }
    loop {
        if row > row_limit {
            break;
        }
        let recurrence_bound =
            cycle.is_some_and(|cycle| cycle.zero_count && distance_mode == DistanceMode::Counted);
        if (end.is_none() && !past) || (!past && recurrence_bound) {
            if let Some(cycle) = cycle {
                let cycle_start = cycle.start;
                let cycle_len = cycle.length;
                if cycle_len == 0 {
                    return Err(());
                }
                let settled_period = cycle_len.checked_add(cycle.settle_rows).ok_or(())?;
                if in_cycle_window && cycle_steps >= settled_period {
                    break;
                }
                if row >= cycle_start && offset >= start {
                    in_cycle_window = true;
                }
            }
        }
        if offset >= start && end.is_none_or(|end| offset <= end) {
            result.try_reserve(1).map_err(|_| ())?;
            result.push(row);
        }
        let next = if past {
            row.checked_sub(1)
        } else {
            row.checked_add(1).filter(|next| *next < rows.len())
        };
        let Some(next) = next else { break };
        if !past && cycle.is_none() && next > row_limit {
            break;
        }
        let was_in_cycle_window = in_cycle_window;
        let edge = match distance_mode {
            DistanceMode::Position => 1,
            DistanceMode::Counted => u64::from(if past {
                rows[row].counted_edge
            } else {
                rows[next].counted_edge
            }),
        };
        offset = offset.checked_add(edge).ok_or(())?;
        row = next;
        if was_in_cycle_window {
            cycle_steps = cycle_steps.checked_add(1).ok_or(())?;
        }
        if end.is_some_and(|end| offset > end) {
            break;
        }
    }
    Ok(result)
}

fn guard_path(
    rows: &[EvaluationRow],
    anchor: usize,
    target: usize,
    past: bool,
    lower_bound: u64,
    distance_mode: DistanceMode,
) -> Result<Vec<usize>, ()> {
    let mut path = Vec::new();
    let mut offset = 0_u64;
    let mut row = anchor;
    if anchor != target && lower_bound == 0 {
        path.try_reserve(1).map_err(|_| ())?;
        path.push(anchor);
    }
    while row != target {
        let next = if past {
            row.checked_sub(1)
        } else {
            row.checked_add(1).filter(|next| *next < rows.len())
        }
        .ok_or(())?;
        let edge = match distance_mode {
            DistanceMode::Position => 1,
            DistanceMode::Counted => u64::from(if past {
                rows[row].counted_edge
            } else {
                rows[next].counted_edge
            }),
        };
        offset = offset.checked_add(edge).ok_or(())?;
        row = next;
        if row != target && offset >= lower_bound {
            path.try_reserve(1).map_err(|_| ())?;
            path.push(row);
        }
    }
    Ok(path)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_kind(
    kind: DiscreteNodeKind,
    row: usize,
    rows: &[EvaluationRow],
    cycle: Option<CycleRange>,
    open_limit: Option<usize>,
    distance: DistanceMode,
    row_count: usize,
    memo: &[Option<MemoValue>],
    node_count: usize,
    property: PreparedProperty<'_, '_>,
    state: &ExecutionState<'_, '_>,
    completion: u64,
    unknown_indices: &BTreeMap<AtomCellKey, usize>,
    unknowns: &[UnknownCell],
) -> Result<MemoValue, ()> {
    let mut output = MemoValue {
        value: false,
        extension_stable: false,
        support: Vec::new(),
        reason: None,
        decisive: None,
    };
    let value = |node: u64, at: usize| -> Result<&MemoValue, ()> {
        let node = usize::try_from(node).map_err(|_| ())?;
        if node >= node_count || at >= row_count {
            return Err(());
        }
        memo.get(
            node.checked_mul(row_count)
                .and_then(|base| base.checked_add(at))
                .ok_or(())?,
        )
        .and_then(Option::as_ref)
        .ok_or(())
    };
    match kind {
        DiscreteNodeKind::False => {
            output.value = false;
            output.extension_stable = true;
        }
        DiscreteNodeKind::True => {
            output.value = true;
            output.extension_stable = true;
        }
        DiscreteNodeKind::Atom { slot } => match rows[row].source {
            RowSource::False => {
                output.value = false;
                output.extension_stable = true;
            }
            RowSource::Open { position } => {
                let slot_index = usize::try_from(slot).map_err(|_| ())?;
                let slot = property
                    .plan
                    .graph
                    .atom_slots()
                    .get(slot_index)
                    .ok_or(())?
                    .identity();
                let key = AtomCellKey { position, slot };
                let unknown = *unknown_indices.get(&key).ok_or(())?;
                output.value = (completion & (1_u64 << unknown)) != 0;
                output.reason = Some(DiscreteEvaluationReason::OpenBoundary);
                output.support.push(key);
            }
            RowSource::State { storage_index } => {
                let slot_index = usize::try_from(slot).map_err(|_| ())?;
                let read_order = property
                    .plan
                    .read_order
                    .iter()
                    .position(|candidate| usize::try_from(*candidate).ok() == Some(slot_index))
                    .ok_or(())?;
                let cell_index = storage_index
                    .checked_mul(state.slot_count)
                    .and_then(|base| base.checked_add(read_order))
                    .ok_or(())?;
                let cell = state.cells.get(cell_index).copied().flatten().ok_or(())?;
                let position = rows[row].metadata.ok_or(())?.position;
                let key = AtomCellKey {
                    position,
                    slot: property
                        .plan
                        .graph
                        .atom_slots()
                        .get(slot_index)
                        .ok_or(())?
                        .identity(),
                };
                output.support.push(key);
                output.decisive = Some(key);
                output.extension_stable = true;
                match cell {
                    AtomCell::Known(value) => output.value = value,
                    AtomCell::Missing(_) | AtomCell::Conflicting(_) => {
                        let unknown = *unknown_indices.get(&key).ok_or(())?;
                        output.value = (completion & (1_u64 << unknown)) != 0;
                        output.reason = Some(unknowns.get(unknown).ok_or(())?.reason);
                    }
                }
            }
        },
        DiscreteNodeKind::Not { operand } => {
            let child = value(operand, row)?;
            output.value = !child.value;
            output.extension_stable = child.extension_stable;
            merge(&mut output, child);
            output.decisive = child.decisive;
        }
        DiscreteNodeKind::And { left, right }
        | DiscreteNodeKind::Or { left, right }
        | DiscreteNodeKind::Implies { left, right }
        | DiscreteNodeKind::Equivalent { left, right } => {
            let left = value(left, row)?;
            let right = value(right, row)?;
            output.value = match kind {
                DiscreteNodeKind::And { .. } => left.value && right.value,
                DiscreteNodeKind::Or { .. } => left.value || right.value,
                DiscreteNodeKind::Implies { .. } => !left.value || right.value,
                _ => left.value == right.value,
            };
            merge(&mut output, left);
            merge(&mut output, right);
            output.decisive = match kind {
                DiscreteNodeKind::And { .. } if !left.value => left.decisive,
                DiscreteNodeKind::And { .. } if !right.value => right.decisive,
                DiscreteNodeKind::Or { .. } if left.value => left.decisive,
                DiscreteNodeKind::Or { .. } if right.value => right.decisive,
                DiscreteNodeKind::Implies { .. } if !left.value => left.decisive,
                DiscreteNodeKind::Implies { .. } if right.value => right.decisive,
                _ => None,
            };
            let same_operand = match kind {
                DiscreteNodeKind::And { left, right }
                | DiscreteNodeKind::Or { left, right }
                | DiscreteNodeKind::Implies { left, right }
                | DiscreteNodeKind::Equivalent { left, right } => left == right,
                _ => false,
            };
            output.extension_stable = boolean_extension_stable(kind, left, right, same_operand);
        }
        DiscreteNodeKind::StrongPrevious { operand } => {
            let candidates = candidates(rows, row, true, 1, Some(1), cycle, open_limit, distance)?;
            output.value = false;
            output.extension_stable = true;
            for candidate in candidates {
                let child = value(operand, candidate)?;
                output.value |= child.value;
                output.extension_stable &= child.extension_stable;
                merge(&mut output, child);
                if child.value {
                    output.decisive = output.decisive.or(child.decisive);
                }
            }
        }
        DiscreteNodeKind::Future { interval, operand }
        | DiscreteNodeKind::Globally { interval, operand }
        | DiscreteNodeKind::Once { interval, operand }
        | DiscreteNodeKind::Historically { interval, operand } => {
            let past = matches!(
                kind,
                DiscreteNodeKind::Once { .. } | DiscreteNodeKind::Historically { .. }
            );
            let existential = matches!(
                kind,
                DiscreteNodeKind::Future { .. } | DiscreteNodeKind::Once { .. }
            );
            let candidates = candidates(
                rows,
                row,
                past,
                interval.start,
                interval.end,
                cycle,
                open_limit,
                distance,
            )?;
            let mut reduction = UnaryReduction::new(existential);
            for candidate in candidates {
                let child = value(operand, candidate)?;
                reduction.observe(
                    child.value,
                    child.extension_stable,
                    child.reason,
                    child.decisive,
                    matches!(rows[candidate].source, RowSource::Open { .. }),
                );
                output.support.extend_from_slice(&child.support);
            }
            output.value = reduction.value;
            output.decisive = reduction.decisive;
            output.reason = reduction.reason;
            output.extension_stable =
                reduction.extension_stable(past, open_limit.is_some(), interval.end.is_none());
        }
        DiscreteNodeKind::Until {
            interval,
            left,
            right,
        }
        | DiscreteNodeKind::Release {
            interval,
            left,
            right,
        }
        | DiscreteNodeKind::Since {
            interval,
            left,
            right,
        }
        | DiscreteNodeKind::Triggered {
            interval,
            left,
            right,
        } => {
            let past = matches!(
                kind,
                DiscreteNodeKind::Since { .. } | DiscreteNodeKind::Triggered { .. }
            );
            let dual = matches!(
                kind,
                DiscreteNodeKind::Release { .. } | DiscreteNodeKind::Triggered { .. }
            );
            let candidates = candidates(
                rows,
                row,
                past,
                interval.start,
                interval.end,
                cycle,
                open_limit,
                distance,
            )?;
            let right_is_annihilator = property
                .plan
                .graph
                .nodes()
                .get(usize::try_from(right).map_err(|_| ())?)
                .is_some_and(|node| {
                    matches!(
                        (dual, node.kind),
                        (false, DiscreteNodeKind::False) | (true, DiscreteNodeKind::True)
                    )
                });
            output.value = dual;
            let mut extension_witness = false;
            let mut extension_blocker = false;
            let mut all_candidates_resolved = true;
            let mut has_open_candidate = false;
            for target in candidates {
                let right_value = value(right, target)?;
                let mut guard = true;
                let mut guard_stable = true;
                for at in guard_path(rows, row, target, past, interval.start, distance)? {
                    let left_value = value(left, at)?;
                    guard &= if dual {
                        !left_value.value
                    } else {
                        left_value.value
                    };
                    guard_stable &= left_value.extension_stable;
                    merge(&mut output, left_value);
                }
                let witness = if dual {
                    !right_value.value
                } else {
                    right_value.value
                };
                let resolved = guard_stable && (!guard || right_value.extension_stable);
                all_candidates_resolved &= resolved;
                if guard && witness {
                    output.value = !dual;
                    if resolved {
                        // A stable witness is conclusive for both U and R.
                        // Keep the first one in candidate order as evidence.
                        output.decisive = right_value.decisive;
                        extension_witness = true;
                    }
                    merge(&mut output, right_value);
                    if resolved {
                        break;
                    }
                } else {
                    extension_blocker |= !guard && guard_stable;
                }
                has_open_candidate |= matches!(rows[target].source, RowSource::Open { .. });
                merge(&mut output, right_value);
            }
            output.extension_stable = if past {
                all_candidates_resolved || extension_witness
            } else if open_limit.is_some() && (interval.end.is_none() || has_open_candidate) {
                right_is_annihilator
                    || extension_witness
                    || (all_candidates_resolved && extension_blocker)
            } else {
                all_candidates_resolved || extension_witness
            };
        }
    }
    Ok(output)
}

fn boolean_extension_stable(
    kind: DiscreteNodeKind,
    left: &MemoValue,
    right: &MemoValue,
    same_operand: bool,
) -> bool {
    let evaluate = |left: bool, right: bool| match kind {
        DiscreteNodeKind::And { .. } => left && right,
        DiscreteNodeKind::Or { .. } => left || right,
        DiscreteNodeKind::Implies { .. } => !left || right,
        DiscreteNodeKind::Equivalent { .. } => left == right,
        _ => false,
    };
    if same_operand {
        return match kind {
            DiscreteNodeKind::And { .. } | DiscreteNodeKind::Or { .. } => left.extension_stable,
            DiscreteNodeKind::Implies { .. } | DiscreteNodeKind::Equivalent { .. } => true,
            _ => false,
        };
    }
    let actual = evaluate(left.value, right.value);
    for possible_left in [false, true] {
        if left.extension_stable && possible_left != left.value {
            continue;
        }
        for possible_right in [false, true] {
            if right.extension_stable && possible_right != right.value {
                continue;
            }
            if evaluate(possible_left, possible_right) != actual {
                return false;
            }
        }
    }
    true
}

fn merge(output: &mut MemoValue, child: &MemoValue) {
    output.support.extend(child.support.iter().copied());
    output.reason = output.reason.or(child.reason);
}
