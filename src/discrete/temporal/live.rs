//! Finite elementary configurations for an infinite discrete product.

use tl_syntax::formula::discrete::{
    DiscreteExtent, DiscreteInterval, DiscreteNode, DiscreteProfile,
};

use super::{
    AtomCell, ReadResult, TemporalActivationMode, TemporalAtoms, TemporalBindingContext,
    TemporalBindingIdentity, TemporalCancellation, TemporalCellResolution, TemporalClosure,
    TemporalError, TemporalFormulaKind, TemporalLimits, TemporalMark, TemporalPastPlan,
    TemporalProgram, TemporalReadError, TemporalTask, TemporalVisit, VisitAtoms,
    check_cancellation, temporal_continuation, try_clone_vec,
};
use crate::discrete::{DistanceMode, PreparedPropertyKey};

mod past;
mod progress;
pub use past::{HistoryBand, HistoryTransform, LivePastMemory, PreviousRegion};
use progress::LiveProgress;

/// A signed reference to the original prepared occurrence, before NNF lowering.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LiveOccurrence {
    /// The source occurrence index in the admitted graph.
    pub source: u64,
    /// Whether the assertion has the source occurrence's positive polarity.
    pub positive: bool,
}

/// An assertion retained on behalf of a sampled past operand.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LiveHistoryOwner {
    /// The past occurrence whose memory claimed the operand's truth.
    pub past: LiveOccurrence,
    /// Zero for the unary or left operand, one for the right operand.
    pub operand: u8,
}

/// Elementary configuration fact, independent of the program's local row IDs.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LiveAssertion {
    /// Original signed occurrence.
    pub occurrence: LiveOccurrence,
    /// Inclusive remaining interval, including any remaining lower shift.
    pub interval: DiscreteInterval,
    /// History validation if this fact was introduced by a past sample.
    pub history: Option<LiveHistoryOwner>,
}

/// Where the branch stands relative to its selected activation.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum LivePhase {
    /// The binding is active from its origin.
    Origin,
    /// No activation has been selected.
    Waiting,
    /// Exactly one later activation has been selected.
    Active,
}

/// An ordered generalized-Büchi acceptance set.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum LiveAcceptance {
    /// A branch must eventually select an eligible activation.
    Activation,
    /// A signed least obligation must be discharged or absent infinitely often.
    Least(LiveOccurrence),
}

/// The proof-relevant finite facts of one reached configuration.
///
/// These facts describe the state. They supply no transition or checking authority.
pub struct LiveProofView<'a> {
    /// Reached activation phase.
    pub phase: LivePhase,
    /// Canonical signed future and history assertions.
    pub assertions: &'a [LiveAssertion],
    /// Past memory in signed source order.
    pub history: &'a [(LiveOccurrence, LivePastMemory)],
    /// Acceptance membership in the prepared catalog's order.
    pub accepting: &'a [bool],
}

/// Original graph topology for recovering source paths, including shared aliases.
pub struct LiveSourceManifest<'a> {
    /// The original checked root occurrence.
    pub root: u64,
    /// Ordered source occurrences and child edges, before NNF lowering.
    pub occurrences: &'a [DiscreteNode],
}

/// A complete finite key for the prepared liveness product.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct TemporalLiveState {
    scope: LiveScope,
    phase: LivePhase,
    assertions: Vec<LiveAssertion>,
    history: Vec<(LiveOccurrence, LivePastMemory)>,
    accepting: Vec<bool>,
}

impl TemporalLiveState {
    /// Borrow the structural facts of this reached state for independent export.
    pub fn proof_view(&self) -> LiveProofView<'_> {
        LiveProofView {
            phase: self.phase,
            assertions: &self.assertions,
            history: &self.history,
            accepting: &self.accepting,
        }
    }

    fn try_clone(&self) -> Result<Self, TemporalError> {
        Ok(Self {
            scope: self.scope,
            phase: self.phase,
            assertions: try_clone_vec(&self.assertions)?,
            history: clone_history(&self.history)?,
            accepting: try_clone_vec(&self.accepting)?,
        })
    }
}

/// An ordered successor and its visit-local marks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemporalLiveTransition {
    /// Finite continuation for C5 membership.
    pub state: TemporalLiveState,
    /// Ordered Büchi membership and visit-local cell completions.
    pub marks: Vec<TemporalMark>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct LiveScope {
    property: PreparedPropertyKey,
    root: LiveOccurrence,
    binding: TemporalBindingIdentity,
    context: TemporalBindingContext,
}

/// A prepared signed liveness view of the compiled temporal program.
pub struct TemporalLiveness {
    scope: LiveScope,
    root: u64,
    past: Vec<(LiveOccurrence, TemporalPastPlan)>,
    acceptance: Vec<LiveAcceptance>,
}

impl TemporalLiveness {
    /// Acceptance sets in deterministic order, with activation first when present.
    pub fn acceptance_catalog(&self) -> &[LiveAcceptance] {
        &self.acceptance
    }
}

impl TemporalProgram {
    /// Lend the admitted source graph for proof export and alias resolution.
    pub fn liveness_source_manifest(&self) -> LiveSourceManifest<'_> {
        LiveSourceManifest {
            root: self.source_root,
            occurrences: &self.source_nodes,
        }
    }

    /// Bind one signed root to an infinite discrete liveness configuration.
    pub fn prepare_liveness(
        &self,
        positive: bool,
        binding: TemporalBindingIdentity,
        context: TemporalBindingContext,
    ) -> Result<TemporalLiveness, TemporalError> {
        if context.stream.extent != self.extent
            || self.property.profile != DiscreteProfile::InfiniteTraceV1
            || !matches!(self.extent, DiscreteExtent::Open { .. })
            || context.stream.cutoff.is_some()
        {
            return Err(TemporalError::StreamExtentMismatch);
        }
        let root = if positive {
            self.positive_root
        } else {
            self.negative_root
        };
        let scope = LiveScope {
            property: self.property,
            root: self.live_occurrence(root, true)?,
            binding,
            context,
        };
        let past = self.past_plans_for_root(root)?;
        let mut history = Vec::new();
        history
            .try_reserve_exact(past.len())
            .map_err(|_| TemporalError::Allocation)?;
        for plan in past {
            history.push((self.live_occurrence(plan.row, true)?, plan));
        }
        // The source graph is topological. This is both dependency order and
        // stable occurrence order for proof facts.
        history.sort_unstable_by_key(|(occurrence, _)| *occurrence);
        let acceptance = self.live_acceptance(root, &history, context)?;
        Ok(TemporalLiveness {
            scope,
            root,
            past: history,
            acceptance,
        })
    }

    /// Start the prepared liveness binding at its real origin.
    pub fn initial_live<S: TemporalAtoms>(
        &self,
        plan: &TemporalLiveness,
        visit: TemporalVisit<'_>,
        source: &mut S,
        limits: TemporalLimits,
        cancelled: &dyn TemporalCancellation,
    ) -> Result<Vec<TemporalLiveTransition>, TemporalReadError<S::Error>> {
        self.validate_live(plan, visit, true)?;
        let mut atoms = VisitAtoms::pull(source);
        let result = LiveProgress::new(self, plan, visit, &mut atoms, limits, cancelled).run(None);
        atoms.finish(result)
    }

    /// Advance from the entire finite key. The visit position addresses the source.
    pub fn advance_live<S: TemporalAtoms>(
        &self,
        plan: &TemporalLiveness,
        state: &TemporalLiveState,
        visit: TemporalVisit<'_>,
        source: &mut S,
        limits: TemporalLimits,
        cancelled: &dyn TemporalCancellation,
    ) -> Result<Vec<TemporalLiveTransition>, TemporalReadError<S::Error>> {
        self.validate_live(plan, visit, false)?;
        if state.scope != plan.scope {
            return Err(TemporalError::BindingMismatch.into());
        }
        if !visit.progressed {
            check_cancellation(Some(cancelled), 0)?;
            if limits.max_states == 0 {
                return Err(TemporalError::StateLimit.into());
            }
            return super::singleton(TemporalLiveTransition {
                state: state.try_clone()?,
                marks: Vec::new(),
            })
            .map_err(Into::into);
        }
        let mut atoms = VisitAtoms::pull(source);
        let result =
            LiveProgress::new(self, plan, visit, &mut atoms, limits, cancelled).run(Some(state));
        atoms.finish(result)
    }

    fn validate_live(
        &self,
        plan: &TemporalLiveness,
        visit: TemporalVisit<'_>,
        initial: bool,
    ) -> Result<(), TemporalError> {
        if self.property != plan.scope.property {
            return Err(TemporalError::PropertyMismatch);
        }
        let origin = plan.scope.context.stream.origin;
        if !matches!(visit.closure, TemporalClosure::Open) {
            return Err(TemporalError::InvalidClosure);
        }
        if initial && (!visit.progressed || visit.position != origin)
            || !initial && visit.progressed && visit.position <= origin
            || !visit.progressed && visit.position < origin
        {
            return Err(TemporalError::PositionOrder);
        }
        if !visit.progressed && (visit.active || visit.counted_edge) {
            return Err(TemporalError::InvalidNonvisit);
        }
        if plan.scope.context.activation == TemporalActivationMode::Origin
            && visit.active != initial
        {
            return Err(TemporalError::InvalidActivation);
        }
        Ok(())
    }

    fn live_occurrence(&self, row: u64, positive: bool) -> Result<LiveOccurrence, TemporalError> {
        let source = self.live_formula(row)?.source_occurrence;
        let signs = self
            .source_roots
            .get(source as usize)
            .ok_or(TemporalError::InvalidProgramRow)?;
        Ok(LiveOccurrence {
            source,
            positive: (signs[1] != row) == positive,
        })
    }

    fn live_formula(&self, row: u64) -> Result<super::TemporalFormulaRow, TemporalError> {
        self.rows
            .get(row as usize)
            .copied()
            .ok_or(TemporalError::InvalidProgramRow)
    }

    fn live_task(&self, assertion: LiveAssertion) -> Result<TemporalTask, TemporalError> {
        let index = usize::from(!assertion.occurrence.positive);
        let source = usize::try_from(assertion.occurrence.source)
            .map_err(|_| TemporalError::InvalidProgramRow)?;
        let row = self
            .source_roots
            .get(source)
            .ok_or(TemporalError::InvalidProgramRow)?[index];
        Ok(TemporalTask {
            row,
            positive: true,
            start: assertion.interval.start,
            end: assertion.interval.end,
            expired: false,
        })
    }

    fn live_acceptance(
        &self,
        root: u64,
        history: &[(LiveOccurrence, TemporalPastPlan)],
        context: TemporalBindingContext,
    ) -> Result<Vec<LiveAcceptance>, TemporalError> {
        let mut acceptance = Vec::new();
        let mut work = Vec::new();
        let mut visited = Vec::new();
        visited
            .try_reserve_exact(self.rows.len())
            .map_err(|_| TemporalError::Allocation)?;
        visited.resize(self.rows.len(), [false; 2]);
        append(&mut work, (root, true))?;
        if context.activation == TemporalActivationMode::Each {
            append(&mut acceptance, LiveAcceptance::Activation)?;
        }
        for (_, plan) in history {
            for row in [Some(plan.left), plan.right].into_iter().flatten() {
                append(&mut work, (row, true))?;
                append(&mut work, (row, false))?;
            }
        }
        while let Some((row, positive)) = work.pop() {
            let formula = self.live_formula(row)?;
            let sign = usize::from(positive);
            if std::mem::replace(&mut visited[row as usize][sign], true) {
                continue;
            }
            use TemporalFormulaKind::*;
            match formula.kind {
                Future { interval, .. }
                | Globally { interval, .. }
                | Until { interval, .. }
                | Release { interval, .. }
                    if (matches!(formula.kind, Future { .. } | Until { .. }) == positive)
                        && (interval.end.is_none()
                            || context.distance == DistanceMode::Counted) =>
                {
                    append(
                        &mut acceptance,
                        LiveAcceptance::Least(self.live_occurrence(row, positive)?),
                    )?;
                }
                _ => {}
            }
            match formula.kind {
                And { left, right }
                | Or { left, right }
                | Until { left, right, .. }
                | Release { left, right, .. }
                | Since { left, right, .. }
                | Triggered { left, right, .. } => {
                    append(&mut work, (right, positive))?;
                    append(&mut work, (left, positive))?;
                }
                Future { operand, .. }
                | Globally { operand, .. }
                | Once { operand, .. }
                | Historically { operand, .. }
                | StrongPrevious { operand }
                | WeakPrevious { operand } => {
                    append(&mut work, (operand, positive))?;
                }
                False | True | Literal { .. } => {}
            }
        }
        acceptance.sort_unstable();
        acceptance.dedup();
        Ok(acceptance)
    }
}

fn append<T>(values: &mut Vec<T>, value: T) -> Result<(), TemporalError> {
    values
        .try_reserve(1)
        .map_err(|_| TemporalError::Allocation)?;
    values.push(value);
    Ok(())
}

fn clone_history(
    history: &[(LiveOccurrence, LivePastMemory)],
) -> Result<Vec<(LiveOccurrence, LivePastMemory)>, TemporalError> {
    let mut copy = Vec::new();
    copy.try_reserve_exact(history.len())
        .map_err(|_| TemporalError::Allocation)?;
    for (occurrence, memory) in history {
        copy.push((*occurrence, memory.try_clone()?));
    }
    Ok(copy)
}
