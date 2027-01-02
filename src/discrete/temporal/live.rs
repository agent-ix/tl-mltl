//! Finite elementary configurations for an infinite discrete product.

use tl_syntax::formula::discrete::{
    DiscreteExtent, DiscreteInterval, DiscreteNode, DiscreteProfile,
};

use super::{
    check_cancellation, temporal_continuation, try_clone_vec, AtomCell, ReadResult,
    TemporalActivationMode, TemporalAtoms, TemporalBindingContext, TemporalBindingIdentity,
    TemporalCancellation, TemporalCellResolution, TemporalClosure, TemporalError,
    TemporalFormulaKind, TemporalLimits, TemporalMark, TemporalPastPlan, TemporalProgram,
    TemporalReadError, TemporalTask, TemporalVisit, VisitAtoms,
};
use crate::discrete::{AtomCellIdentity, DistanceMode, PreparedProperty, PreparedPropertyKey};

#[path = "live/past.rs"]
mod past;
#[path = "live/progress.rs"]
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
    /// A least obligation introduced by the truth chosen for a past operand.
    HistoryLeast {
        /// Signed source occurrence whose future work must discharge.
        occurrence: LiveOccurrence,
        /// The exact history assertion owner.
        owner: LiveHistoryOwner,
    },
}

/// The stable choice for a cell identity that can recur across positions.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LiveCellChoice {
    /// The owner-declared recurring cell identity.
    pub identity: AtomCellIdentity,
    /// Whether the cell was missing, rather than conflicting.
    pub missing: bool,
    /// The correlated Boolean completion.
    pub value: bool,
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
    /// Binding-scoped choices for identities that the owner may supply again.
    pub correlations: &'a [LiveCellChoice],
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
    recurring: Vec<AtomCellIdentity>,
    correlations: Vec<LiveCellChoice>,
}

impl TemporalLiveState {
    /// Borrow the structural facts of this reached state for independent export.
    pub fn proof_view(&self) -> LiveProofView<'_> {
        LiveProofView {
            phase: self.phase,
            assertions: &self.assertions,
            history: &self.history,
            accepting: &self.accepting,
            correlations: &self.correlations,
        }
    }

    fn try_clone(&self) -> Result<Self, TemporalError> {
        Ok(Self {
            scope: self.scope,
            phase: self.phase,
            assertions: try_clone_vec(&self.assertions)?,
            history: clone_history(&self.history)?,
            accepting: try_clone_vec(&self.accepting)?,
            recurring: try_clone_vec(&self.recurring)?,
            correlations: try_clone_vec(&self.correlations)?,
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
    virtual_thresholds: Vec<u128>,
    recurring: Vec<AtomCellIdentity>,
    endpoint_subsumption: Vec<Option<bool>>,
    constants: Vec<Option<bool>>,
}

impl TemporalLiveness {
    /// Acceptance sets in deterministic order, with activation first when present.
    pub fn acceptance_catalog(&self) -> &[LiveAcceptance] {
        &self.acceptance
    }

    /// Declare the finite identities whose completion may be reused across visits.
    ///
    /// Other source identities are local to one visit. A binding must be
    /// restarted if the owner changes this declaration.
    pub fn with_recurring_cells(
        mut self,
        identities: &[AtomCellIdentity],
    ) -> Result<Self, TemporalError> {
        self.recurring = try_clone_vec(identities)?;
        self.recurring.sort_unstable();
        self.recurring.dedup();
        Ok(self)
    }
}

impl TemporalProgram {
    /// Lend the admitted source graph for proof export and alias resolution.
    pub fn liveness_source_manifest<'graph>(
        &self,
        property: PreparedProperty<'_, 'graph>,
    ) -> Result<LiveSourceManifest<'graph>, TemporalError> {
        if self.property != property.key() || self.source_root != property.root() {
            return Err(TemporalError::PropertyMismatch);
        }
        Ok(LiveSourceManifest {
            root: self.source_root,
            occurrences: property.plan().graph().nodes(),
        })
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
            || self.extent
                != (DiscreteExtent::Open {
                    origin: context.stream.origin,
                })
            || context.stream.cutoff.is_some()
        {
            return Err(TemporalError::StreamExtentMismatch);
        }
        let root = if positive {
            self.positive_root
        } else {
            self.negative_root
        };
        if self.prepared_rows.get(root as usize) != Some(&true) {
            return Err(TemporalError::InvalidProgramRow);
        }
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
        history.dedup_by_key(|(occurrence, _)| occurrence.source);
        let acceptance = self.live_acceptance(root, &history, context)?;
        Ok(TemporalLiveness {
            scope,
            root,
            past: history,
            acceptance,
            virtual_thresholds: self.live_virtual_thresholds()?,
            recurring: Vec::new(),
            endpoint_subsumption: self.live_endpoint_subsumptions()?,
            constants: self.live_constant_truths(context.distance)?,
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
        if state.scope != plan.scope || state.recurring != plan.recurring {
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
            && visit.active != (initial && plan.scope.context.stream.active)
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

    // Before these distances the synthetic prefix may affect the formula's
    // relationship to the real suffix. Adding identical earlier samples
    // past the threshold cannot change its truth. A bounded future adds its
    // reach; an open recurrence adds its shift and one stationary sample.
    fn live_virtual_thresholds(&self) -> Result<Vec<u128>, TemporalError> {
        let mut thresholds = Vec::<u128>::new();
        thresholds
            .try_reserve_exact(self.rows.len())
            .map_err(|_| TemporalError::Allocation)?;
        for formula in &self.rows {
            use TemporalFormulaKind::*;
            let child = |row: u64| {
                thresholds
                    .get(row as usize)
                    .copied()
                    .ok_or(TemporalError::InvalidProgramRow)
            };
            let (children, future) = match formula.kind {
                False | True | Literal { .. } => (1, None),
                And { left, right }
                | Or { left, right }
                | Since { left, right, .. }
                | Triggered { left, right, .. } => (child(left)?.max(child(right)?), None),
                Once { operand, .. }
                | Historically { operand, .. }
                | StrongPrevious { operand }
                | WeakPrevious { operand } => (child(operand)?, None),
                Future { interval, operand } | Globally { interval, operand } => {
                    (child(operand)?, Some(interval))
                }
                Until {
                    interval,
                    left,
                    right,
                }
                | Release {
                    interval,
                    left,
                    right,
                } => (child(left)?.max(child(right)?), Some(interval)),
            };
            let distance = match future {
                Some(interval) => children
                    .checked_add(u128::from(interval.end.unwrap_or(interval.start)) + 1)
                    .ok_or(TemporalError::CountOverflow)?,
                None => children,
            };
            thresholds.push(distance);
        }
        Ok(thresholds)
    }

    fn live_endpoint_subsumptions(&self) -> Result<Vec<Option<bool>>, TemporalError> {
        let mut state_formulas = Vec::<bool>::new();
        let mut subsumptions = Vec::new();
        state_formulas
            .try_reserve_exact(self.rows.len())
            .map_err(|_| TemporalError::Allocation)?;
        subsumptions
            .try_reserve_exact(self.rows.len())
            .map_err(|_| TemporalError::Allocation)?;
        for formula in &self.rows {
            use TemporalFormulaKind::*;
            let is_state = |row: u64| {
                state_formulas
                    .get(row as usize)
                    .copied()
                    .ok_or(TemporalError::InvalidProgramRow)
            };
            let (state, subsumption) = match formula.kind {
                False | True | Literal { .. } => (true, None),
                And { left, right } | Or { left, right } => {
                    (is_state(left)? && is_state(right)?, None)
                }
                Future { interval, operand } | Globally { interval, operand }
                    if interval.start == 0 && interval.end.is_some() && is_state(operand)? =>
                {
                    (false, Some(matches!(formula.kind, Future { .. })))
                }
                Until {
                    interval,
                    left,
                    right,
                }
                | Release {
                    interval,
                    left,
                    right,
                } if interval.start == 0
                    && interval.end.is_some()
                    && is_state(left)?
                    && is_state(right)? =>
                {
                    (false, Some(matches!(formula.kind, Until { .. })))
                }
                _ => (false, None),
            };
            state_formulas.push(state);
            subsumptions.push(subsumption);
        }
        Ok(subsumptions)
    }

    fn live_constant_truths(
        &self,
        distance: DistanceMode,
    ) -> Result<Vec<Option<bool>>, TemporalError> {
        let mut values = Vec::<Option<bool>>::new();
        values
            .try_reserve_exact(self.rows.len())
            .map_err(|_| TemporalError::Allocation)?;
        for formula in &self.rows {
            use TemporalFormulaKind::*;
            let child = |row: u64| {
                values
                    .get(row as usize)
                    .copied()
                    .ok_or(TemporalError::InvalidProgramRow)
            };
            let value = match formula.kind {
                False => Some(false),
                True => Some(true),
                And { left, right } => child(left)?
                    .zip(child(right)?)
                    .map(|(left, right)| left && right),
                Or { left, right } => child(left)?
                    .zip(child(right)?)
                    .map(|(left, right)| left || right),
                Future { interval, operand } => child(operand)?.filter(|&value| {
                    !value || interval.start == 0 || distance == DistanceMode::Position
                }),
                Globally { interval, operand } => child(operand)?.filter(|&value| {
                    value || interval.start == 0 || distance == DistanceMode::Position
                }),
                Until {
                    interval,
                    left,
                    right,
                } => child(left)?
                    .zip(child(right)?)
                    .map(|(_, right)| right)
                    .filter(|&value| !value || interval.start == 0),
                Release {
                    interval,
                    left,
                    right,
                } => child(left)?
                    .zip(child(right)?)
                    .map(|(_, right)| right)
                    .filter(|&value| value || interval.start == 0),
                _ => None,
            };
            values.push(value);
        }
        Ok(values)
    }

    fn live_acceptance(
        &self,
        root: u64,
        history: &[(LiveOccurrence, TemporalPastPlan)],
        context: TemporalBindingContext,
    ) -> Result<Vec<LiveAcceptance>, TemporalError> {
        let mut acceptance = Vec::new();
        if context.activation == TemporalActivationMode::Each {
            append(&mut acceptance, LiveAcceptance::Activation)?;
        }
        self.collect_live_acceptance(&mut acceptance, root, None, context)?;
        for (occurrence, plan) in history {
            let left = LiveHistoryOwner {
                past: *occurrence,
                operand: 0,
            };
            self.collect_live_acceptance(&mut acceptance, plan.left, Some(left), context)?;
            if let Some(right) = plan.right.filter(|&row| row != plan.left) {
                let right_owner = LiveHistoryOwner {
                    past: *occurrence,
                    operand: 1,
                };
                self.collect_live_acceptance(&mut acceptance, right, Some(right_owner), context)?;
            }
        }
        acceptance.sort_unstable();
        acceptance.dedup();
        Ok(acceptance)
    }

    fn collect_live_acceptance(
        &self,
        acceptance: &mut Vec<LiveAcceptance>,
        root: u64,
        owner: Option<LiveHistoryOwner>,
        context: TemporalBindingContext,
    ) -> Result<(), TemporalError> {
        let mut work = Vec::new();
        let mut visited = Vec::new();
        visited
            .try_reserve_exact(self.rows.len())
            .map_err(|_| TemporalError::Allocation)?;
        visited.resize(self.rows.len(), [false; 2]);
        append(&mut work, (root, true))?;
        if owner.is_some() {
            append(&mut work, (root, false))?;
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
                    let occurrence = self.live_occurrence(row, positive)?;
                    append(
                        acceptance,
                        owner.map_or(LiveAcceptance::Least(occurrence), |owner| {
                            LiveAcceptance::HistoryLeast { occurrence, owner }
                        }),
                    )?;
                }
                _ => {}
            }
            match formula.kind {
                And { left, right }
                | Or { left, right }
                | Until { left, right, .. }
                | Release { left, right, .. } => {
                    append(&mut work, (right, positive))?;
                    append(&mut work, (left, positive))?;
                }
                Future { operand, .. } | Globally { operand, .. } => {
                    append(&mut work, (operand, positive))?;
                }
                False
                | True
                | Literal { .. }
                | Once { .. }
                | Historically { .. }
                | Since { .. }
                | Triggered { .. }
                | StrongPrevious { .. }
                | WeakPrevious { .. } => {}
            }
        }
        Ok(())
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
