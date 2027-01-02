//! Deterministic negation-normal-form compilation for prepared properties.

use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use tl_syntax::formula::discrete::{DiscreteExtent, DiscreteInterval, DiscreteNodeKind};

use super::{AtomCell, ExecutionStream, PreparedProperty};
use crate::discrete::DistanceMode;

#[path = "temporal/atoms.rs"]
mod atoms;
pub use atoms::{AtomAnswer, TemporalAtoms, TemporalPullLoopAdmission, TemporalReadError};
use atoms::{AtomColumn, NestedOutcome, ReadResult, VisitAtoms};

#[path = "temporal/live.rs"]
mod live;
pub use live::{
    HistoryBand, HistoryTransform, LiveAcceptance, LiveAssertion, LiveCellChoice, LiveHistoryOwner,
    LiveOccurrence, LivePastMemory, LivePhase, LiveProofView, LiveSourceManifest, PreviousRegion,
    TemporalLiveState, TemporalLiveTransition, TemporalLiveness,
};

fn dense_result<T>(result: ReadResult<T, std::convert::Infallible>) -> Result<T, TemporalError> {
    match result {
        Ok(value) => Ok(value),
        Err(TemporalReadError::Temporal(error)) => Err(error),
        Err(TemporalReadError::Atom { source, .. }) => match source {},
        Err(TemporalReadError::Blocked { .. }) => Err(TemporalError::InvalidProgramRow),
    }
}

/// Negation-normal-form operator emitted by the temporal compiler.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TemporalFormulaKind {
    /// Constant false.
    False,
    /// Constant true.
    True,
    /// Positive or negative atom occurrence.
    Literal { slot: u64, positive: bool },
    /// Conjunction of two NNF rows.
    And { left: u64, right: u64 },
    /// Disjunction of two NNF rows.
    Or { left: u64, right: u64 },
    /// Bounded future eventually.
    Future {
        interval: DiscreteInterval,
        operand: u64,
    },
    /// Bounded future globally.
    Globally {
        interval: DiscreteInterval,
        operand: u64,
    },
    /// Bounded future until.
    Until {
        interval: DiscreteInterval,
        left: u64,
        right: u64,
    },
    /// Bounded future release.
    Release {
        interval: DiscreteInterval,
        left: u64,
        right: u64,
    },
    /// Bounded past once.
    Once {
        interval: DiscreteInterval,
        operand: u64,
    },
    /// Bounded past historically.
    Historically {
        interval: DiscreteInterval,
        operand: u64,
    },
    /// Strong previous.
    StrongPrevious { operand: u64 },
    /// Weak previous, introduced as the dual of strong previous.
    WeakPrevious { operand: u64 },
    /// Bounded past since.
    Since {
        interval: DiscreteInterval,
        left: u64,
        right: u64,
    },
    /// Bounded past triggered.
    Triggered {
        interval: DiscreteInterval,
        left: u64,
        right: u64,
    },
}

/// One deterministic NNF row and its source occurrence.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TemporalFormulaRow {
    /// Source graph occurrence that produced this row.
    pub source_occurrence: u64,
    /// NNF operator and indices into [`TemporalProgram::rows`].
    pub kind: TemporalFormulaKind,
}

/// One future recurrence obligation in stable NNF traversal order.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TemporalAcceptanceObligation {
    /// Stable zero-based obligation identity within this program.
    pub id: u64,
    /// Source graph occurrence that introduced the until formula.
    pub source_occurrence: u64,
    /// Positive NNF row carrying the obligation.
    pub formula_row: u64,
}

/// Immutable NNF representation of one exact prepared property.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemporalProgram {
    property: super::PreparedPropertyKey,
    extent: DiscreteExtent,
    atom_columns: Vec<Option<AtomColumn>>,
    atom_count: usize,
    prepared_rows: Vec<bool>,
    positive_root: u64,
    negative_root: u64,
    rows: Vec<TemporalFormulaRow>,
    source_roots: Vec<[u64; 2]>,
    source_root: u64,
    acceptance: Vec<TemporalAcceptanceObligation>,
    past_plans: Vec<TemporalPastPlan>,
}

/// Activation policy interpreted by the TL binding, independent of a model.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TemporalActivationMode {
    /// The formula starts once at the binding origin.
    Origin,
    /// Each active `initial` call starts one independent activation lane.
    Each,
}

/// Semantic context shared by the state machine and its observations.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TemporalBindingContext {
    /// Admitted stream extent, origin, and cutoff.
    pub stream: ExecutionStream,
    /// Distance interpretation for temporal interval shifts.
    pub distance: DistanceMode,
    /// Activation interpretation supplied by the binding owner.
    pub activation: TemporalActivationMode,
}

/// Owner-issued identity for one independent property binding or activation lane.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TemporalBindingIdentity(u64);

impl TemporalBindingIdentity {
    /// Creates an identity supplied by the C5 binding owner.
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }
}

/// Stream boundary for one temporal observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TemporalClosure<'a> {
    /// The suffix remains open.
    Open,
    /// The finite stream closes after this observed position.
    Finite,
    /// The stream closes to this earlier TL semantic state.
    Loop { target: &'a TemporalState },
}

/// Exact TL loop facts supplied to an embedding-owned protocol authorizer.
pub struct TemporalLoopScope<'a> {
    facts: TemporalPullLoopScope<'a>,
    closing_observation: TemporalObservation<'a>,
}

/// Exact TL loop facts authenticated by the source without a dense valuation.
#[derive(Clone, Copy)]
pub struct TemporalPullLoopScope<'a> {
    property: super::PreparedPropertyKey,
    root: u64,
    binding: TemporalBindingIdentity,
    context: TemporalBindingContext,
    target: &'a TemporalState,
    target_position: u64,
    closing_visit: TemporalVisit<'a>,
}

impl<'a> TemporalPullLoopScope<'a> {
    /// Prepared property identity for the checked state.
    #[must_use]
    pub const fn property(&self) -> super::PreparedPropertyKey {
        self.property
    }

    /// Selected positive or negative NNF root.
    #[must_use]
    pub const fn root(&self) -> u64 {
        self.root
    }

    /// Owner-supplied activation or binding identity.
    #[must_use]
    pub const fn binding(&self) -> TemporalBindingIdentity {
        self.binding
    }

    /// Exact temporal binding context.
    #[must_use]
    pub const fn context(&self) -> TemporalBindingContext {
        self.context
    }

    /// Exact target state borrowed from the closing observation.
    #[must_use]
    pub const fn target(&self) -> &TemporalState {
        self.target
    }

    /// Target's semantic position.
    #[must_use]
    pub const fn target_position(&self) -> u64 {
        self.target_position
    }

    /// Closing observation's semantic position.
    #[must_use]
    pub const fn closing_position(&self) -> u64 {
        self.closing_visit.position
    }

    /// Whether the closing edge contributes counted distance.
    #[must_use]
    pub const fn counted_edge(&self) -> bool {
        self.closing_visit.counted_edge
    }

    /// Closing visit metadata authenticated by this source.
    #[must_use]
    pub const fn closing_visit(&self) -> TemporalVisit<'a> {
        self.closing_visit
    }
}

impl<'a> TemporalLoopScope<'a> {
    fn new(facts: TemporalPullLoopScope<'a>, closing_observation: TemporalObservation<'a>) -> Self {
        Self {
            facts,
            closing_observation,
        }
    }

    /// Prepared property identity for the checked state.
    #[must_use]
    pub const fn property(&self) -> super::PreparedPropertyKey {
        self.facts.property()
    }

    /// Selected positive or negative NNF root.
    #[must_use]
    pub const fn root(&self) -> u64 {
        self.facts.root()
    }

    /// Owner-supplied activation or binding identity.
    #[must_use]
    pub const fn binding(&self) -> TemporalBindingIdentity {
        self.facts.binding()
    }

    /// Exact temporal binding context.
    #[must_use]
    pub const fn context(&self) -> TemporalBindingContext {
        self.facts.context()
    }

    /// Exact target state borrowed from the closing observation.
    #[must_use]
    pub const fn target(&self) -> &TemporalState {
        self.facts.target()
    }

    /// Target's semantic position.
    #[must_use]
    pub const fn target_position(&self) -> u64 {
        self.facts.target_position()
    }

    /// Closing observation's semantic position.
    #[must_use]
    pub const fn closing_position(&self) -> u64 {
        self.facts.closing_position()
    }

    /// Whether the closing edge contributes counted distance.
    #[must_use]
    pub const fn counted_edge(&self) -> bool {
        self.facts.counted_edge()
    }

    /// Exact closing observation supplied by the embedding.
    #[must_use]
    pub const fn closing_observation(&self) -> TemporalObservation<'a> {
        self.closing_observation
    }
}

/// Embedding-owned check for one exact complete protocol-loop observation.
pub trait TemporalLoopAdmission {
    /// Confirms that the embedding's owner-issued loop loan covers this scope.
    fn admits(&self, scope: &TemporalLoopScope<'_>) -> bool;
}

/// Cancellation probe called at semantic work visits before results publish.
pub trait TemporalCancellation {
    /// Reports cancellation for the current completed tableau work visit.
    /// Zero identifies admission before the first work visit.
    fn cancelled_at(&self, work_visit: u64) -> bool;
}

impl TemporalCancellation for AtomicBool {
    fn cancelled_at(&self, _work_visit: u64) -> bool {
        self.load(Ordering::Acquire)
    }
}

/// One complete TL-level observation for an initial or advance step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TemporalObservation<'a> {
    /// Owner position represented by this observation.
    pub position: u64,
    /// Whether this observation is a real progressed visit.
    pub progressed: bool,
    /// Whether the traversed edge contributes counted distance.
    pub counted_edge: bool,
    /// Whether this observation starts a lane for `initial`; `advance` progresses
    /// only its supplied lane and does not create another activation.
    pub active: bool,
    /// Open, finite-close, or loop-close semantics at this observation.
    pub closure: TemporalClosure<'a>,
    /// Atom cells in the compiled program's original prepared read order.
    pub atoms: &'a [AtomCell],
}

impl<'a> TemporalObservation<'a> {
    fn new(visit: TemporalVisit<'a>, atoms: &'a [AtomCell]) -> Self {
        Self {
            position: visit.position,
            progressed: visit.progressed,
            counted_edge: visit.counted_edge,
            active: visit.active,
            closure: visit.closure,
            atoms,
        }
    }

    fn visit(self) -> TemporalVisit<'a> {
        TemporalVisit {
            position: self.position,
            progressed: self.progressed,
            counted_edge: self.counted_edge,
            active: self.active,
            closure: self.closure,
        }
    }
}

/// Semantic visit metadata shared by dense and pulled atom sources.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TemporalVisit<'a> {
    /// Owner position represented by this visit.
    pub position: u64,
    /// Whether this visit consumes a real progressed position.
    pub progressed: bool,
    /// Whether the edge contributes counted distance.
    pub counted_edge: bool,
    /// Whether this visit starts an activation.
    pub active: bool,
    /// Admitted open, finite, or loop closure.
    pub closure: TemporalClosure<'a>,
}

/// Caller-owned bounds for one temporal transition.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TemporalLimits {
    /// Maximum ordered successors returned from one observation.
    pub max_states: u64,
    /// Maximum semantic marks returned across those successors.
    pub max_marks: u64,
    /// Maximum tableau expansion work for the operation.
    pub max_work: u64,
    /// Maximum retained past-memory positions per binding.
    pub max_past_positions: u64,
}

/// Opaque binding-local semantic continuation.
#[derive(Clone, Debug)]
pub struct TemporalState {
    property: super::PreparedPropertyKey,
    root: u64,
    binding: TemporalBindingIdentity,
    context: TemporalBindingContext,
    position: Option<u64>,
    waiting_activation: bool,
    age: u64,
    total_age: u64,
    pending: Vec<TemporalTask>,
    resolutions: Vec<TemporalCellResolution>,
    past_memory: Vec<TemporalPastMemory>,
    deferred_past: Vec<TemporalDeferredPast>,
}

/// Opt-in state description used by independent temporal qualification tests.
#[cfg(feature = "independent-checking")]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemporalQualificationState {
    /// Prepared source occurrence for this selected root.
    pub root_occurrence: u64,
    /// Owner binding identity.
    pub binding: TemporalBindingIdentity,
    /// Binding interpretation used by this state.
    pub context: TemporalBindingContext,
    /// Last progressed owner position.
    pub position: Option<u64>,
    /// This lane has seeded history but has yet to start its first activation.
    pub waiting_activation: bool,
    /// Saturated bounded-past age.
    pub age: u64,
    /// Total counted or positional age retained for past semantics.
    pub total_age: u64,
    /// Ordered future obligations retained by this state.
    pub pending: Vec<TemporalQualificationTask>,
    /// Correlated uncertainty choices retained by this state.
    pub resolutions: Vec<TemporalQualificationResolution>,
    /// Number of retained past operator banks.
    pub past_banks: Vec<TemporalQualificationPastBank>,
    /// Deferred branch-local past checks.
    pub deferred_past: Vec<TemporalQualificationDeferredPast>,
}

/// One future task in a qualification state description.
#[cfg(feature = "independent-checking")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TemporalQualificationTask {
    /// Source occurrence that owns this task.
    pub source_occurrence: u64,
    /// NNF polarity of the task.
    pub positive: bool,
    /// Remaining inclusive lower distance.
    pub start: u64,
    /// Remaining inclusive upper distance, if bounded.
    pub end: Option<u64>,
    /// Whether the lower endpoint has been passed without a witness.
    pub expired: bool,
}

/// One cell completion in a qualification state description.
#[cfg(feature = "independent-checking")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TemporalQualificationResolution {
    /// Prepared atom slot.
    pub slot: u64,
    /// Owner cell identity.
    pub identity: u64,
    /// Whether the input cell was missing.
    pub missing: bool,
    /// Selected Boolean completion.
    pub value: bool,
}

/// Summary of one retained past memory bank.
#[cfg(feature = "independent-checking")]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemporalQualificationPastBank {
    /// Source occurrence of the past operator.
    pub source_occurrence: u64,
    /// Ordered samples retained by this past operator.
    pub samples: Vec<TemporalQualificationPastSample>,
}

/// One anchored operand sample in a qualification state description.
#[cfg(feature = "independent-checking")]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemporalQualificationPastSample {
    /// Counted or positional distance from the sample to its anchor.
    pub distance: u64,
    /// Total binding age when this sample was observed.
    pub total_age: u64,
    /// Owner position of this sample.
    pub position: u64,
    /// Resolved left operand, if already known.
    pub left: bool,
    /// Resolved right operand, if already known.
    pub right: bool,
    /// Whether both operands share one anchored future residual.
    pub shared_future: bool,
    /// Whether the left operand has an anchored residual, including an empty one.
    pub left_future_present: bool,
    /// Whether the right operand has an anchored residual, including an empty one.
    pub right_future_present: bool,
    /// Root occurrence whose progression is retained by the left residual.
    pub left_future_root_occurrence: Option<u64>,
    /// Root occurrence whose progression is retained by the right residual.
    pub right_future_root_occurrence: Option<u64>,
    /// Full states retained by the left anchored future residual.
    pub left_future: Vec<TemporalQualificationState>,
    /// Full states retained by the right anchored future residual.
    pub right_future: Vec<TemporalQualificationState>,
}

/// One deferred past obligation in a qualification state description.
#[cfg(feature = "independent-checking")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TemporalQualificationDeferredPast {
    /// Source occurrence of the past operator.
    pub source_occurrence: u64,
    /// NNF polarity of the obligation.
    pub positive: bool,
    /// Anchor position of the deferred check.
    pub anchor_position: u64,
    /// Anchor age of the deferred check.
    pub anchor_age: u64,
}

impl PartialEq for TemporalState {
    fn eq(&self, other: &Self) -> bool {
        let self_has_past = !self.past_memory.is_empty() || !self.deferred_past.is_empty();
        let other_has_past = !other.past_memory.is_empty() || !other.deferred_past.is_empty();
        self.property == other.property
            && self.root == other.root
            && self.binding == other.binding
            && self.context == other.context
            && self.waiting_activation == other.waiting_activation
            && self_has_past == other_has_past
            && (!self_has_past || (self.age == other.age && self.total_age == other.total_age))
            && self.pending == other.pending
            && self.resolutions == other.resolutions
            && self.past_memory == other.past_memory
            && self.deferred_past == other.deferred_past
    }
}

impl Eq for TemporalState {}

impl TemporalState {
    /// Whether the lane still awaits its first active visit.
    #[must_use]
    pub const fn is_waiting_for_activation(&self) -> bool {
        self.waiting_activation
    }

    /// Reports whether two past-free states have the same repeatable TL identity.
    ///
    /// Absolute visit position and accumulated age do not distinguish an
    /// unbounded future state on a lasso. States carrying past memory or
    /// deferred past work require the complete state equality check instead.
    pub fn same_repeatable_identity(&self, other: &Self) -> bool {
        self.property == other.property
            && self.root == other.root
            && self.binding == other.binding
            && self.context == other.context
            && self.waiting_activation == other.waiting_activation
            && self.pending == other.pending
            && self.resolutions == other.resolutions
            && self.past_memory.is_empty()
            && other.past_memory.is_empty()
            && self.deferred_past.is_empty()
            && other.deferred_past.is_empty()
    }

    fn try_clone_state(&self) -> Result<Self, TemporalError> {
        Ok(Self {
            property: self.property,
            root: self.root,
            binding: self.binding,
            context: self.context,
            position: self.position,
            waiting_activation: self.waiting_activation,
            age: self.age,
            total_age: self.total_age,
            pending: try_clone_vec(&self.pending)?,
            resolutions: try_clone_vec(&self.resolutions)?,
            past_memory: {
                let mut memories = Vec::new();
                memories
                    .try_reserve_exact(self.past_memory.len())
                    .map_err(|_| TemporalError::Allocation)?;
                for memory in &self.past_memory {
                    memories.push(try_clone_past_memory(memory)?);
                }
                memories
            },
            deferred_past: try_clone_vec(&self.deferred_past)?,
        })
    }
}

fn try_clone_vec<T: Clone>(source: &[T]) -> Result<Vec<T>, TemporalError> {
    let mut cloned = Vec::new();
    try_reserve_capacity(&mut cloned, source.len())?;
    cloned.extend(source.iter().cloned());
    Ok(cloned)
}

fn try_reserve_capacity<T>(items: &mut Vec<T>, additional: usize) -> Result<(), TemporalError> {
    items
        .try_reserve_exact(additional)
        .map_err(|_| TemporalError::Allocation)
}

fn try_map_vec<T, U>(source: Vec<T>, mut map: impl FnMut(T) -> U) -> Result<Vec<U>, TemporalError> {
    let mut mapped = Vec::new();
    mapped
        .try_reserve_exact(source.len())
        .map_err(|_| TemporalError::Allocation)?;
    mapped.extend(source.into_iter().map(&mut map));
    Ok(mapped)
}

fn singleton<T>(item: T) -> Result<Vec<T>, TemporalError> {
    let mut result = Vec::new();
    result
        .try_reserve_exact(1)
        .map_err(|_| TemporalError::Allocation)?;
    result.push(item);
    Ok(result)
}

impl Hash for TemporalState {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.property.hash(state);
        self.root.hash(state);
        self.binding.hash(state);
        self.context.hash(state);
        self.waiting_activation.hash(state);
        let has_past = !self.past_memory.is_empty() || !self.deferred_past.is_empty();
        has_past.hash(state);
        if has_past {
            self.age.hash(state);
            self.total_age.hash(state);
        }
        self.pending.hash(state);
        self.resolutions.hash(state);
        self.past_memory.hash(state);
        self.deferred_past.hash(state);
    }
}

/// Ordered state and acceptance marks produced by one observation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemporalTransition {
    /// Binding-local semantic state after this observation.
    pub state: TemporalState,
    /// Deterministic acceptance and uncertainty marks for this transition.
    pub marks: Vec<TemporalMark>,
    /// Earlier state supplied by a loop-closing observation, if present.
    pub loop_target: Option<TemporalState>,
}

/// Semantic mark exposed to the C5 product consumer.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TemporalMark {
    /// Whether one generalized-Büchi obligation is accepting at this state.
    Acceptance { obligation: u64, accepting: bool },
    /// A completion choice made for one unavailable or conflicting cell.
    CellResolution {
        slot: u64,
        identity: u64,
        missing: bool,
        value: bool,
    },
}

/// Typed refusal from binding, observation, or bounded tableau progression.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TemporalError {
    /// The supplied state belongs to another prepared property.
    PropertyMismatch,
    /// The supplied state belongs to another semantic binding context.
    BindingMismatch,
    /// The context stream extent differs from the admitted prepared graph.
    StreamExtentMismatch,
    /// Activation flags contradict the binding's activation mode.
    InvalidActivation,
    /// Closure is not valid at the supplied stream position.
    InvalidClosure,
    /// Atom cells do not match the compiled read order.
    AtomCountMismatch,
    /// The observation position is before origin or not strictly increasing.
    PositionOrder,
    /// A nonvisit observation attempts to change position or activation.
    InvalidNonvisit,
    /// A loop target belongs to a different property or binding context.
    LoopTargetMismatch,
    /// A reachable past operator needs memory support not present in this state.
    PastProgressionUnavailable,
    /// Retained past samples exceed the caller's memory-position limit.
    PastMemoryLimit,
    /// The successor count exceeded its caller-owned limit.
    StateLimit,
    /// The semantic mark count exceeded its caller-owned limit.
    MarkLimit,
    /// Tableau work exceeded its caller-owned limit.
    WorkLimit,
    /// Checked distance or state arithmetic overflowed.
    CountOverflow,
    /// A required allocation failed before publication.
    Allocation,
    /// The caller interrupted the transition before it could publish results.
    Cancelled,
    /// A validated program row or atom slot was unavailable.
    InvalidProgramRow,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct TemporalTask {
    row: u64,
    positive: bool,
    start: u64,
    end: Option<u64>,
    expired: bool,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct TemporalCellResolution {
    slot: u64,
    identity: u64,
    missing: bool,
    value: bool,
}

/// Failure while compiling a prepared property into NNF.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TemporalCompileError {
    /// A checked row count or source index overflowed.
    CountOverflow,
    /// Allocation for the immutable NNF table failed.
    Allocation,
    /// A validated graph row or child reference was unexpectedly unavailable.
    InvalidPreparedGraph,
}

impl TemporalProgram {
    /// Compiles both polarities of each source occurrence in deterministic order.
    pub fn compile(property: PreparedProperty<'_, '_>) -> Result<Self, TemporalCompileError> {
        let graph = property.plan().graph();
        let source = graph.nodes();
        let read_order = property.plan().atom_read_order();
        let source_len = source.len();
        let capacity = source_len
            .checked_mul(6)
            .ok_or(TemporalCompileError::CountOverflow)?;
        let mut rows = Vec::new();
        rows.try_reserve_exact(capacity)
            .map_err(|_| TemporalCompileError::Allocation)?;
        let mut roots = Vec::new();
        roots
            .try_reserve_exact(source_len)
            .map_err(|_| TemporalCompileError::Allocation)?;
        let slots = graph.atom_slots();
        let mut atom_columns = Vec::new();
        atom_columns
            .try_reserve_exact(slots.len())
            .map_err(|_| TemporalCompileError::Allocation)?;
        atom_columns.resize(slots.len(), None);
        for (index, &slot) in read_order.iter().enumerate() {
            let slot =
                usize::try_from(slot).map_err(|_| TemporalCompileError::InvalidPreparedGraph)?;
            let identity = slots
                .get(slot)
                .ok_or(TemporalCompileError::InvalidPreparedGraph)?
                .identity();
            atom_columns[slot] = Some(AtomColumn { index, identity });
        }

        for (index, node) in source.iter().enumerate() {
            let source_occurrence =
                u64::try_from(index).map_err(|_| TemporalCompileError::CountOverflow)?;
            let child = |reference: u64, polarity: usize| -> Result<u64, TemporalCompileError> {
                let child_index = usize::try_from(reference)
                    .map_err(|_| TemporalCompileError::InvalidPreparedGraph)?;
                roots
                    .get(child_index)
                    .map(|pair: &[u64; 2]| pair[polarity])
                    .ok_or(TemporalCompileError::InvalidPreparedGraph)
            };
            let (positive, negative) = match node.kind {
                DiscreteNodeKind::False => (
                    push(&mut rows, source_occurrence, TemporalFormulaKind::False)?,
                    push(&mut rows, source_occurrence, TemporalFormulaKind::True)?,
                ),
                DiscreteNodeKind::True => (
                    push(&mut rows, source_occurrence, TemporalFormulaKind::True)?,
                    push(&mut rows, source_occurrence, TemporalFormulaKind::False)?,
                ),
                DiscreteNodeKind::Atom { slot } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Literal {
                            slot,
                            positive: true,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Literal {
                            slot,
                            positive: false,
                        },
                    )?,
                ),
                DiscreteNodeKind::Not { operand } => (child(operand, 1)?, child(operand, 0)?),
                DiscreteNodeKind::And { left, right } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::And {
                            left: child(left, 0)?,
                            right: child(right, 0)?,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Or {
                            left: child(left, 1)?,
                            right: child(right, 1)?,
                        },
                    )?,
                ),
                DiscreteNodeKind::Or { left, right } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Or {
                            left: child(left, 0)?,
                            right: child(right, 0)?,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::And {
                            left: child(left, 1)?,
                            right: child(right, 1)?,
                        },
                    )?,
                ),
                DiscreteNodeKind::Implies { left, right } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Or {
                            left: child(left, 1)?,
                            right: child(right, 0)?,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::And {
                            left: child(left, 0)?,
                            right: child(right, 1)?,
                        },
                    )?,
                ),
                DiscreteNodeKind::Equivalent { left, right } => {
                    let pp = push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::And {
                            left: child(left, 0)?,
                            right: child(right, 0)?,
                        },
                    )?;
                    let nn = push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::And {
                            left: child(left, 1)?,
                            right: child(right, 1)?,
                        },
                    )?;
                    let pn = push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::And {
                            left: child(left, 0)?,
                            right: child(right, 1)?,
                        },
                    )?;
                    let np = push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::And {
                            left: child(left, 1)?,
                            right: child(right, 0)?,
                        },
                    )?;
                    (
                        push(
                            &mut rows,
                            source_occurrence,
                            TemporalFormulaKind::Or {
                                left: pp,
                                right: nn,
                            },
                        )?,
                        push(
                            &mut rows,
                            source_occurrence,
                            TemporalFormulaKind::Or {
                                left: pn,
                                right: np,
                            },
                        )?,
                    )
                }
                DiscreteNodeKind::Future { interval, operand } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Future {
                            interval,
                            operand: child(operand, 0)?,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Globally {
                            interval,
                            operand: child(operand, 1)?,
                        },
                    )?,
                ),
                DiscreteNodeKind::Globally { interval, operand } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Globally {
                            interval,
                            operand: child(operand, 0)?,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Future {
                            interval,
                            operand: child(operand, 1)?,
                        },
                    )?,
                ),
                DiscreteNodeKind::Once { interval, operand } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Once {
                            interval,
                            operand: child(operand, 0)?,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Historically {
                            interval,
                            operand: child(operand, 1)?,
                        },
                    )?,
                ),
                DiscreteNodeKind::Historically { interval, operand } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Historically {
                            interval,
                            operand: child(operand, 0)?,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Once {
                            interval,
                            operand: child(operand, 1)?,
                        },
                    )?,
                ),
                DiscreteNodeKind::StrongPrevious { operand } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::StrongPrevious {
                            operand: child(operand, 0)?,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::WeakPrevious {
                            operand: child(operand, 1)?,
                        },
                    )?,
                ),
                DiscreteNodeKind::Until {
                    interval,
                    left,
                    right,
                } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Until {
                            interval,
                            left: child(left, 0)?,
                            right: child(right, 0)?,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Release {
                            interval,
                            left: child(left, 1)?,
                            right: child(right, 1)?,
                        },
                    )?,
                ),
                DiscreteNodeKind::Release {
                    interval,
                    left,
                    right,
                } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Release {
                            interval,
                            left: child(left, 0)?,
                            right: child(right, 0)?,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Until {
                            interval,
                            left: child(left, 1)?,
                            right: child(right, 1)?,
                        },
                    )?,
                ),
                DiscreteNodeKind::Since {
                    interval,
                    left,
                    right,
                } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Since {
                            interval,
                            left: child(left, 0)?,
                            right: child(right, 0)?,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Triggered {
                            interval,
                            left: child(left, 1)?,
                            right: child(right, 1)?,
                        },
                    )?,
                ),
                DiscreteNodeKind::Triggered {
                    interval,
                    left,
                    right,
                } => (
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Triggered {
                            interval,
                            left: child(left, 0)?,
                            right: child(right, 0)?,
                        },
                    )?,
                    push(
                        &mut rows,
                        source_occurrence,
                        TemporalFormulaKind::Since {
                            interval,
                            left: child(left, 1)?,
                            right: child(right, 1)?,
                        },
                    )?,
                ),
            };
            roots.push([positive, negative]);
        }

        let root_index = usize::try_from(property.root())
            .map_err(|_| TemporalCompileError::InvalidPreparedGraph)?;
        let root = *roots
            .get(root_index)
            .ok_or(TemporalCompileError::InvalidPreparedGraph)?;
        let prepared_rows = prepared_rows(&rows, &atom_columns)?;
        let acceptance = acceptance_obligations(&rows, root[0], true)?;
        let mut combined_past_plans = past_plans(&rows, root[0])?;
        let negative_past_plans = past_plans(&rows, root[1])?;
        combined_past_plans
            .try_reserve_exact(negative_past_plans.len())
            .map_err(|_| TemporalCompileError::Allocation)?;
        for plan in negative_past_plans {
            if !combined_past_plans
                .iter()
                .any(|existing| existing.row == plan.row)
            {
                combined_past_plans.push(plan);
            }
        }
        Ok(Self {
            property: property.key(),
            extent: graph.extent(),
            atom_columns,
            atom_count: read_order.len(),
            prepared_rows,
            positive_root: root[0],
            negative_root: root[1],
            rows,
            source_roots: roots,
            source_root: property.root(),
            acceptance,
            past_plans: combined_past_plans,
        })
    }

    /// Returns the identity of the exact prepared property.
    pub const fn property_key(&self) -> super::PreparedPropertyKey {
        self.property
    }

    /// Returns the positive NNF root row.
    pub const fn positive_root(&self) -> u64 {
        self.positive_root
    }

    /// Returns the negative NNF root row.
    pub const fn negative_root(&self) -> u64 {
        self.negative_root
    }

    /// Returns the deterministic immutable NNF table.
    pub fn rows(&self) -> &[TemporalFormulaRow] {
        &self.rows
    }

    /// Returns an opt-in complete structural snapshot for independent qualification.
    #[cfg(feature = "independent-checking")]
    pub fn qualification_snapshot(
        &self,
        state: &TemporalState,
    ) -> Result<TemporalQualificationState, TemporalError> {
        self.qualification_snapshot_at_depth(state, 0)
    }

    #[cfg(feature = "independent-checking")]
    fn qualification_snapshot_at_depth(
        &self,
        state: &TemporalState,
        depth: u32,
    ) -> Result<TemporalQualificationState, TemporalError> {
        if depth > crate::MAX_RECURSION_DEPTH {
            return Err(TemporalError::WorkLimit);
        }
        let source_occurrence = |row: u64| -> Result<u64, TemporalError> {
            let index = usize::try_from(row).map_err(|_| TemporalError::CountOverflow)?;
            self.rows
                .get(index)
                .map(|formula| formula.source_occurrence)
                .ok_or(TemporalError::InvalidProgramRow)
        };
        let mut pending = Vec::new();
        pending
            .try_reserve_exact(state.pending.len())
            .map_err(|_| TemporalError::Allocation)?;
        for task in &state.pending {
            pending.push(TemporalQualificationTask {
                source_occurrence: source_occurrence(task.row)?,
                positive: task.positive,
                start: task.start,
                end: task.end,
                expired: task.expired,
            });
        }
        let mut resolutions = Vec::new();
        resolutions
            .try_reserve_exact(state.resolutions.len())
            .map_err(|_| TemporalError::Allocation)?;
        resolutions.extend(state.resolutions.iter().map(|resolution| {
            TemporalQualificationResolution {
                slot: resolution.slot,
                identity: resolution.identity,
                missing: resolution.missing,
                value: resolution.value,
            }
        }));
        let mut past_banks = Vec::new();
        past_banks
            .try_reserve_exact(state.past_memory.len())
            .map_err(|_| TemporalError::Allocation)?;
        for memory in &state.past_memory {
            let mut samples = Vec::new();
            samples
                .try_reserve_exact(memory.samples.len())
                .map_err(|_| TemporalError::Allocation)?;
            for sample in &memory.samples {
                let mut left_future = Vec::new();
                if let Some(residual) = &sample.left_future {
                    left_future
                        .try_reserve_exact(residual.outcomes.len())
                        .map_err(|_| TemporalError::Allocation)?;
                    for nested in residual.states() {
                        left_future.push(self.qualification_snapshot_at_depth(nested, depth + 1)?);
                    }
                }
                let mut right_future = Vec::new();
                if let Some(residual) = &sample.right_future {
                    right_future
                        .try_reserve_exact(residual.outcomes.len())
                        .map_err(|_| TemporalError::Allocation)?;
                    for nested in residual.states() {
                        right_future.push(self.qualification_snapshot_at_depth(nested, depth + 1)?);
                    }
                }
                samples.push(TemporalQualificationPastSample {
                    distance: sample.distance,
                    total_age: sample.total_age,
                    position: sample.position,
                    left: sample.left.ok_or(TemporalError::InvalidProgramRow)?,
                    right: sample.right.ok_or(TemporalError::InvalidProgramRow)?,
                    shared_future: sample.shared_future,
                    left_future_present: sample.left_future.is_some(),
                    right_future_present: sample.right_future.is_some(),
                    left_future_root_occurrence: sample
                        .left_future
                        .as_ref()
                        .map(|residual| source_occurrence(residual.root))
                        .transpose()?,
                    right_future_root_occurrence: sample
                        .right_future
                        .as_ref()
                        .map(|residual| source_occurrence(residual.root))
                        .transpose()?,
                    left_future,
                    right_future,
                });
            }
            past_banks.push(TemporalQualificationPastBank {
                source_occurrence: source_occurrence(memory.row)?,
                samples,
            });
        }
        let mut deferred_past = Vec::new();
        deferred_past
            .try_reserve_exact(state.deferred_past.len())
            .map_err(|_| TemporalError::Allocation)?;
        for deferred in &state.deferred_past {
            deferred_past.push(TemporalQualificationDeferredPast {
                source_occurrence: source_occurrence(deferred.task.row)?,
                positive: deferred.task.positive,
                anchor_position: deferred.anchor_position,
                anchor_age: deferred.anchor_age,
            });
        }
        let root_occurrence = source_occurrence(state.root)?;
        Ok(TemporalQualificationState {
            root_occurrence,
            binding: state.binding,
            context: state.context,
            position: state.position,
            waiting_activation: state.waiting_activation,
            age: state.age,
            total_age: state.total_age,
            pending,
            resolutions,
            past_banks,
            deferred_past,
        })
    }

    /// Returns the stable recurrence-obligation mapping reachable from the positive root.
    ///
    /// Bounded and unbounded Future/Until rows are included so a C5 consumer can
    /// retain one obligation identity across open and checked loop transitions.
    pub fn acceptance_obligations(&self) -> &[TemporalAcceptanceObligation] {
        &self.acceptance
    }

    /// Returns generalized-Büchi obligations reachable from a selected NNF root.
    pub fn acceptance_obligations_for_root(
        &self,
        root: u64,
    ) -> Result<Vec<TemporalAcceptanceObligation>, TemporalCompileError> {
        if usize::try_from(root)
            .ok()
            .and_then(|index| self.rows.get(index))
            .is_none()
        {
            return Err(TemporalCompileError::InvalidPreparedGraph);
        }
        acceptance_obligations(&self.rows, root, true)
    }

    /// Starts a binding at its admitted origin and consumes its first observation.
    pub fn initial(
        &self,
        context: TemporalBindingContext,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        self.initial_with_root(self.positive_root, context, observation, limits)
    }

    /// Starts a binding at a selected positive or negative NNF root.
    pub fn initial_with_root(
        &self,
        root: u64,
        context: TemporalBindingContext,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        self.initial_with_root_controlled(
            root,
            TemporalBindingIdentity::new(0),
            context,
            observation,
            limits,
            None,
        )
    }

    /// Starts a selected NNF root under a caller-owned binding identity.
    pub fn initial_for_binding(
        &self,
        root: u64,
        binding: TemporalBindingIdentity,
        context: TemporalBindingContext,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        self.initial_with_root_controlled(root, binding, context, observation, limits, None)
    }

    /// Starts a selected NNF root while observing caller-owned cancellation.
    pub fn initial_with_root_cancellable(
        &self,
        root: u64,
        context: TemporalBindingContext,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
        cancelled: &dyn TemporalCancellation,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        self.initial_with_root_controlled(
            root,
            TemporalBindingIdentity::new(0),
            context,
            observation,
            limits,
            Some(cancelled),
        )
    }

    fn initial_with_root_controlled(
        &self,
        root: u64,
        binding: TemporalBindingIdentity,
        context: TemporalBindingContext,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
        cancelled: Option<&dyn TemporalCancellation>,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        let mut atoms = VisitAtoms::dense(observation.atoms, None);
        dense_result(self.initial_visit(
            root,
            binding,
            context,
            observation.visit(),
            &mut atoms,
            limits,
            cancelled,
        ))
    }

    /// Starts a binding and pulls only the cells demanded by this visit.
    /// The source remains borrowed until all transitions or a typed failure are settled.
    pub fn initial_pull_for_binding_cancellable<S: TemporalAtoms>(
        &self,
        root: u64,
        binding: TemporalBindingIdentity,
        context: TemporalBindingContext,
        visit: TemporalVisit<'_>,
        source: &mut S,
        limits: TemporalLimits,
        cancelled: &dyn TemporalCancellation,
    ) -> Result<Vec<TemporalTransition>, TemporalReadError<S::Error>> {
        let mut atoms = VisitAtoms::pull(source);
        let result = self.initial_visit(
            root,
            binding,
            context,
            visit,
            &mut atoms,
            limits,
            Some(cancelled),
        );
        atoms.finish(result)
    }

    fn initial_visit<E>(
        &self,
        root: u64,
        binding: TemporalBindingIdentity,
        context: TemporalBindingContext,
        observation: TemporalVisit<'_>,
        atoms: &mut VisitAtoms<'_, E>,
        limits: TemporalLimits,
        cancelled: Option<&dyn TemporalCancellation>,
    ) -> ReadResult<Vec<TemporalTransition>, E> {
        check_cancellation(cancelled, 0)?;
        if context.stream.extent != self.extent {
            return Err(TemporalError::StreamExtentMismatch.into());
        }
        if usize::try_from(root)
            .ok()
            .and_then(|index| self.rows.get(index))
            .is_none()
        {
            return Err(TemporalError::InvalidProgramRow.into());
        }
        if !observation.progressed || observation.position != context.stream.origin {
            return Err(TemporalError::PositionOrder.into());
        }
        if context.activation == TemporalActivationMode::Origin
            && observation.active != context.stream.active
        {
            return Err(TemporalError::InvalidActivation.into());
        }
        self.validate_position(context, observation.position, observation.closure)?;
        if atoms
            .dense_len()
            .is_some_and(|count| count != self.atom_count)
        {
            return Err(TemporalError::AtomCountMismatch.into());
        }
        self.validate_atom_source(root, atoms)?;
        let mut pending = Vec::new();
        let root_past_plans = self.past_plans_for_root(root)?;
        if observation.active {
            pending
                .try_reserve_exact(1)
                .map_err(|_| TemporalError::Allocation)?;
            pending.push(self.task(root, true)?);
        }
        let mut past_memory = Vec::new();
        past_memory
            .try_reserve_exact(root_past_plans.len())
            .map_err(|_| TemporalError::Allocation)?;
        for plan in &root_past_plans {
            past_memory.push(TemporalPastMemory {
                row: plan.row,
                samples: Vec::new(),
            });
        }
        let state = TemporalState {
            property: self.property,
            root,
            binding,
            context,
            position: None,
            waiting_activation: context.activation == TemporalActivationMode::Each
                && !observation.active,
            age: 0,
            total_age: 0,
            pending,
            resolutions: Vec::new(),
            past_memory,
            deferred_past: Vec::new(),
        };
        self.progress(state, observation, atoms, limits, false, cancelled)
    }

    /// Starts a selected binding while observing caller-owned cancellation.
    pub fn initial_for_binding_cancellable(
        &self,
        root: u64,
        binding: TemporalBindingIdentity,
        context: TemporalBindingContext,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
        cancelled: &dyn TemporalCancellation,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        self.initial_with_root_controlled(
            root,
            binding,
            context,
            observation,
            limits,
            Some(cancelled),
        )
    }

    /// Advances one binding-local state by one semantic observation.
    pub fn advance(
        &self,
        state: &TemporalState,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        self.advance_controlled(state, None, observation, limits, None, None)
    }

    /// Advances a state only when it belongs to the supplied owner binding.
    pub fn advance_for_binding(
        &self,
        binding: TemporalBindingIdentity,
        state: &TemporalState,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        self.advance_controlled(state, Some(binding), observation, limits, None, None)
    }

    /// Advances a binding-local state while observing caller-owned cancellation.
    pub fn advance_cancellable(
        &self,
        state: &TemporalState,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
        cancelled: &dyn TemporalCancellation,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        self.advance_controlled(state, None, observation, limits, Some(cancelled), None)
    }

    /// Advances one owner binding while observing caller-owned cancellation.
    pub fn advance_for_binding_cancellable(
        &self,
        binding: TemporalBindingIdentity,
        state: &TemporalState,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
        cancelled: &dyn TemporalCancellation,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        self.advance_controlled(
            state,
            Some(binding),
            observation,
            limits,
            Some(cancelled),
            None,
        )
    }

    /// Advances one binding, pulling only the cells demanded by this visit.
    pub fn advance_pull_for_binding_cancellable<S: TemporalAtoms>(
        &self,
        binding: TemporalBindingIdentity,
        state: &TemporalState,
        visit: TemporalVisit<'_>,
        source: &mut S,
        limits: TemporalLimits,
        cancelled: &dyn TemporalCancellation,
    ) -> Result<Vec<TemporalTransition>, TemporalReadError<S::Error>> {
        let mut atoms = VisitAtoms::pull(source);
        let result = self.advance_visit(
            state,
            Some(binding),
            visit,
            &mut atoms,
            limits,
            Some(cancelled),
        );
        atoms.finish(result)
    }

    /// Authorizes the exact closing visit through the same source that reads its cells.
    pub fn advance_pull_checked_loop<S: TemporalPullLoopAdmission>(
        &self,
        binding: TemporalBindingIdentity,
        state: &TemporalState,
        visit: TemporalVisit<'_>,
        source: &mut S,
        limits: TemporalLimits,
        cancelled: Option<&dyn TemporalCancellation>,
    ) -> Result<Vec<TemporalTransition>, TemporalReadError<S::Error>> {
        self.validate_checked_loop_request(state, visit)?;
        let mut atoms = VisitAtoms::checked(source);
        let result = self.advance_visit(state, Some(binding), visit, &mut atoms, limits, cancelled);
        atoms.finish(result)
    }

    /// Advances a loop-closing observation after the embedding owner admits its exact scope.
    pub fn advance_checked_loop(
        &self,
        binding: TemporalBindingIdentity,
        state: &TemporalState,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
        admission: &dyn TemporalLoopAdmission,
        cancelled: Option<&dyn TemporalCancellation>,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        self.validate_checked_loop_request(state, observation.visit())?;
        self.advance_controlled(
            state,
            Some(binding),
            observation,
            limits,
            cancelled,
            Some(admission),
        )
    }

    fn validate_checked_loop_request(
        &self,
        state: &TemporalState,
        visit: TemporalVisit<'_>,
    ) -> Result<(), TemporalError> {
        if !matches!(visit.closure, TemporalClosure::Loop { .. })
            || state.context.distance != DistanceMode::Counted
            || visit.counted_edge
            || !self.root_has_bounded_temporal(state.root)?
        {
            return Err(TemporalError::InvalidClosure);
        }
        Ok(())
    }

    fn advance_controlled(
        &self,
        state: &TemporalState,
        expected_binding: Option<TemporalBindingIdentity>,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
        cancelled: Option<&dyn TemporalCancellation>,
        admission: Option<&dyn TemporalLoopAdmission>,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        let mut atoms = VisitAtoms::dense(observation.atoms, admission);
        dense_result(self.advance_visit(
            state,
            expected_binding,
            observation.visit(),
            &mut atoms,
            limits,
            cancelled,
        ))
    }

    fn advance_visit<E>(
        &self,
        state: &TemporalState,
        expected_binding: Option<TemporalBindingIdentity>,
        observation: TemporalVisit<'_>,
        atoms: &mut VisitAtoms<'_, E>,
        limits: TemporalLimits,
        cancelled: Option<&dyn TemporalCancellation>,
    ) -> ReadResult<Vec<TemporalTransition>, E> {
        check_cancellation(cancelled, 0)?;
        if expected_binding.is_some_and(|binding| binding != state.binding) {
            return Err(TemporalError::BindingMismatch.into());
        }
        if state.property != self.property {
            return Err(TemporalError::PropertyMismatch.into());
        }
        if !observation.progressed {
            if limits.max_states == 0 {
                return Err(TemporalError::StateLimit.into());
            }
            if observation.position != state.position.unwrap_or(state.context.stream.origin)
                || observation.active
                || atoms.dense_len().is_some_and(|count| count != 0)
                || !matches!(observation.closure, TemporalClosure::Open)
            {
                return Err(TemporalError::InvalidNonvisit.into());
            }
            let mut unchanged = Vec::new();
            unchanged
                .try_reserve_exact(1)
                .map_err(|_| TemporalError::Allocation)?;
            unchanged.push(TemporalTransition {
                state: state.try_clone_state()?,
                marks: Vec::new(),
                loop_target: None,
            });
            return Ok(unchanged);
        }
        if atoms
            .dense_len()
            .is_some_and(|count| count != self.atom_count)
        {
            return Err(TemporalError::AtomCountMismatch.into());
        }
        let previous = state.position.ok_or(TemporalError::PositionOrder)?;
        if observation.position <= previous {
            return Err(TemporalError::PositionOrder.into());
        }
        if state.context.activation == TemporalActivationMode::Origin && observation.active {
            return Err(TemporalError::InvalidActivation.into());
        }
        self.validate_atom_source(state.root, atoms)?;
        let checked_loop = if let TemporalClosure::Loop { target } = observation.closure {
            if target.property != self.property
                || target.root != state.root
                || target.binding != state.binding
                || target.context != state.context
            {
                return Err(TemporalError::LoopTargetMismatch.into());
            }
            let target_position = target.position.ok_or(TemporalError::InvalidClosure)?;
            if target_position >= observation.position {
                return Err(TemporalError::InvalidClosure.into());
            }
            self.validate_position(state.context, observation.position, observation.closure)?;
            if atoms.has_loop_admission() {
                self.validate_checked_loop_request(state, observation)?;
                let scope = TemporalPullLoopScope {
                    property: self.property,
                    root: state.root,
                    binding: state.binding,
                    context: state.context,
                    target,
                    target_position,
                    closing_visit: observation,
                };
                if !atoms.authorize(scope) {
                    return Err(TemporalError::InvalidClosure.into());
                }
                true
            } else {
                if self.root_has_bounded_temporal(state.root)? {
                    return Err(TemporalError::InvalidClosure.into());
                }
                false
            }
        } else {
            self.validate_position(state.context, observation.position, observation.closure)?;
            false
        };
        self.progress(
            state.try_clone_state()?,
            observation,
            atoms,
            limits,
            checked_loop,
            cancelled,
        )
    }

    fn validate_atom_source<E>(
        &self,
        root: u64,
        atoms: &VisitAtoms<'_, E>,
    ) -> Result<(), TemporalError> {
        if atoms.dense_len().is_none()
            && !usize::try_from(root)
                .ok()
                .and_then(|root| self.prepared_rows.get(root).copied())
                .unwrap_or(false)
        {
            return Err(TemporalError::InvalidProgramRow);
        }
        Ok(())
    }

    fn validate_position(
        &self,
        context: TemporalBindingContext,
        position: u64,
        closure: TemporalClosure<'_>,
    ) -> Result<(), TemporalError> {
        if position < context.stream.origin
            || context
                .stream
                .cutoff
                .is_some_and(|cutoff| position > cutoff)
        {
            return Err(TemporalError::PositionOrder);
        }
        if let DiscreteExtent::Closed { last } = context.stream.extent {
            if position > last {
                return Err(TemporalError::PositionOrder);
            }
            if matches!(closure, TemporalClosure::Finite) && position != last {
                return Err(TemporalError::InvalidClosure);
            }
        }
        if matches!(closure, TemporalClosure::Finite)
            && matches!(context.stream.extent, DiscreteExtent::Open { .. })
            && context.stream.cutoff != Some(position)
        {
            return Err(TemporalError::InvalidClosure);
        }
        if let TemporalClosure::Loop { target } = closure {
            if !matches!(
                context.distance,
                DistanceMode::Position | DistanceMode::Counted
            ) {
                return Err(TemporalError::InvalidClosure);
            }
            if target
                .position
                .is_none_or(|target_position| target_position >= position)
            {
                return Err(TemporalError::InvalidClosure);
            }
        }
        Ok(())
    }

    fn root_has_bounded_temporal(&self, root: u64) -> Result<bool, TemporalError> {
        let mut visited = Vec::new();
        visited
            .try_reserve_exact(self.rows.len())
            .map_err(|_| TemporalError::Allocation)?;
        visited.resize(self.rows.len(), false);
        let mut pending = Vec::new();
        pending
            .try_reserve_exact(self.rows.len())
            .map_err(|_| TemporalError::Allocation)?;
        pending.push(root);
        while let Some(row_id) = pending.pop() {
            let index = usize::try_from(row_id).map_err(|_| TemporalError::CountOverflow)?;
            let seen = visited
                .get_mut(index)
                .ok_or(TemporalError::InvalidProgramRow)?;
            if *seen {
                continue;
            }
            *seen = true;
            let row = self
                .rows
                .get(index)
                .ok_or(TemporalError::InvalidProgramRow)?;
            let mut child = |id| pending.push(id);
            match row.kind {
                TemporalFormulaKind::Future { interval, operand }
                | TemporalFormulaKind::Globally { interval, operand }
                | TemporalFormulaKind::Once { interval, operand }
                | TemporalFormulaKind::Historically { interval, operand } => {
                    if interval.end.is_some() {
                        return Ok(true);
                    }
                    child(operand);
                }
                TemporalFormulaKind::Until {
                    interval,
                    left,
                    right,
                }
                | TemporalFormulaKind::Release {
                    interval,
                    left,
                    right,
                }
                | TemporalFormulaKind::Since {
                    interval,
                    left,
                    right,
                }
                | TemporalFormulaKind::Triggered {
                    interval,
                    left,
                    right,
                } => {
                    if interval.end.is_some() {
                        return Ok(true);
                    }
                    child(right);
                    child(left);
                }
                TemporalFormulaKind::And { left, right }
                | TemporalFormulaKind::Or { left, right } => {
                    child(right);
                    child(left);
                }
                TemporalFormulaKind::StrongPrevious { operand }
                | TemporalFormulaKind::WeakPrevious { operand } => child(operand),
                TemporalFormulaKind::False
                | TemporalFormulaKind::True
                | TemporalFormulaKind::Literal { .. } => {}
            }
        }
        Ok(false)
    }

    fn task(&self, row: u64, positive: bool) -> Result<TemporalTask, TemporalError> {
        let index = usize::try_from(row).map_err(|_| TemporalError::CountOverflow)?;
        let formula = self
            .rows
            .get(index)
            .ok_or(TemporalError::InvalidProgramRow)?;
        let interval = match formula.kind {
            TemporalFormulaKind::Future { interval, .. }
            | TemporalFormulaKind::Globally { interval, .. }
            | TemporalFormulaKind::Until { interval, .. }
            | TemporalFormulaKind::Release { interval, .. }
            | TemporalFormulaKind::Once { interval, .. }
            | TemporalFormulaKind::Historically { interval, .. }
            | TemporalFormulaKind::Since { interval, .. }
            | TemporalFormulaKind::Triggered { interval, .. } => Some(interval),
            _ => None,
        };
        Ok(TemporalTask {
            row,
            positive,
            start: interval.map_or(0, |value| value.start),
            end: interval.and_then(|value| value.end),
            expired: false,
        })
    }

    fn finite_false_extension_steps(&self) -> Result<u64, TemporalError> {
        let mut horizons = Vec::new();
        horizons
            .try_reserve_exact(self.rows.len())
            .map_err(|_| TemporalError::Allocation)?;
        horizons.resize(self.rows.len(), None);
        let mut max_horizon = 0;
        for index in 0..self.rows.len() {
            max_horizon = max_horizon.max(self.finite_false_extension_for_row(
                u64::try_from(index).map_err(|_| TemporalError::CountOverflow)?,
                &mut horizons,
                0,
            )?);
        }
        Ok(max_horizon)
    }

    fn finite_false_extension_for_row(
        &self,
        row_id: u64,
        horizons: &mut [Option<u64>],
        depth: u32,
    ) -> Result<u64, TemporalError> {
        if depth > crate::MAX_RECURSION_DEPTH {
            return Err(TemporalError::WorkLimit);
        }
        let index = usize::try_from(row_id).map_err(|_| TemporalError::CountOverflow)?;
        if let Some(horizon) = horizons
            .get(index)
            .ok_or(TemporalError::InvalidProgramRow)?
        {
            return Ok(*horizon);
        }
        let row = self
            .rows
            .get(index)
            .ok_or(TemporalError::InvalidProgramRow)?;
        let child_max = |left: u64,
                         right: Option<u64>,
                         horizons: &mut [Option<u64>]|
         -> Result<u64, TemporalError> {
            let left = self.finite_false_extension_for_row(left, horizons, depth + 1)?;
            if let Some(right) = right {
                Ok(left.max(self.finite_false_extension_for_row(right, horizons, depth + 1)?))
            } else {
                Ok(left)
            }
        };
        let horizon = match row.kind {
            TemporalFormulaKind::Future { interval, operand }
            | TemporalFormulaKind::Globally { interval, operand } => interval
                .end
                .unwrap_or(0)
                .checked_add(self.finite_false_extension_for_row(operand, horizons, depth + 1)?)
                .ok_or(TemporalError::CountOverflow)?,
            TemporalFormulaKind::Until {
                interval,
                left,
                right,
            }
            | TemporalFormulaKind::Release {
                interval,
                left,
                right,
            } => interval
                .end
                .unwrap_or(0)
                .checked_add(child_max(left, Some(right), horizons)?)
                .ok_or(TemporalError::CountOverflow)?,
            TemporalFormulaKind::Since { left, right, .. }
            | TemporalFormulaKind::Triggered { left, right, .. }
            | TemporalFormulaKind::And { left, right }
            | TemporalFormulaKind::Or { left, right } => child_max(left, Some(right), horizons)?,
            TemporalFormulaKind::Once { operand, .. }
            | TemporalFormulaKind::Historically { operand, .. }
            | TemporalFormulaKind::StrongPrevious { operand }
            | TemporalFormulaKind::WeakPrevious { operand } => {
                self.finite_false_extension_for_row(operand, horizons, depth + 1)?
            }
            TemporalFormulaKind::False
            | TemporalFormulaKind::True
            | TemporalFormulaKind::Literal { .. } => 0,
        };
        *horizons
            .get_mut(index)
            .ok_or(TemporalError::InvalidProgramRow)? = Some(horizon);
        Ok(horizon)
    }

    fn formula_contains_future(&self, root: u64) -> Result<bool, TemporalError> {
        let mut visited = Vec::new();
        visited
            .try_reserve_exact(self.rows.len())
            .map_err(|_| TemporalError::Allocation)?;
        visited.resize(self.rows.len(), false);
        let mut pending = Vec::new();
        pending
            .try_reserve(
                self.rows
                    .len()
                    .checked_mul(2)
                    .ok_or(TemporalError::CountOverflow)?,
            )
            .map_err(|_| TemporalError::Allocation)?;
        pending.push(root);
        while let Some(row) = pending.pop() {
            let index = usize::try_from(row).map_err(|_| TemporalError::CountOverflow)?;
            let node = self
                .rows
                .get(index)
                .ok_or(TemporalError::InvalidProgramRow)?;
            if visited[index] {
                continue;
            }
            visited[index] = true;
            match node.kind {
                TemporalFormulaKind::Future { .. } | TemporalFormulaKind::Globally { .. } => {
                    return Ok(true)
                }
                TemporalFormulaKind::Until { left, right, .. }
                | TemporalFormulaKind::Release { left, right, .. } => {
                    pending.push(left);
                    pending.push(right);
                }
                TemporalFormulaKind::Once { operand, .. }
                | TemporalFormulaKind::Historically { operand, .. }
                | TemporalFormulaKind::StrongPrevious { operand }
                | TemporalFormulaKind::WeakPrevious { operand } => pending.push(operand),
                TemporalFormulaKind::And { left, right }
                | TemporalFormulaKind::Or { left, right }
                | TemporalFormulaKind::Since { left, right, .. }
                | TemporalFormulaKind::Triggered { left, right, .. } => {
                    pending.push(left);
                    pending.push(right);
                }
                TemporalFormulaKind::False
                | TemporalFormulaKind::True
                | TemporalFormulaKind::Literal { .. } => {}
            }
        }
        Ok(false)
    }

    fn past_plans_for_root(&self, root: u64) -> Result<Vec<TemporalPastPlan>, TemporalError> {
        let mut visited = Vec::new();
        visited
            .try_reserve_exact(self.rows.len())
            .map_err(|_| TemporalError::Allocation)?;
        visited.resize(self.rows.len(), false);
        let mut pending = Vec::new();
        pending
            .try_reserve(
                self.rows
                    .len()
                    .checked_mul(2)
                    .ok_or(TemporalError::CountOverflow)?,
            )
            .map_err(|_| TemporalError::Allocation)?;
        pending.push(root);
        while let Some(row) = pending.pop() {
            let index = usize::try_from(row).map_err(|_| TemporalError::CountOverflow)?;
            let node = self
                .rows
                .get(index)
                .ok_or(TemporalError::InvalidProgramRow)?;
            if visited[index] {
                continue;
            }
            visited[index] = true;
            match node.kind {
                TemporalFormulaKind::Until { left, right, .. }
                | TemporalFormulaKind::Release { left, right, .. }
                | TemporalFormulaKind::Since { left, right, .. }
                | TemporalFormulaKind::Triggered { left, right, .. }
                | TemporalFormulaKind::And { left, right }
                | TemporalFormulaKind::Or { left, right } => {
                    pending.push(left);
                    pending.push(right);
                }
                TemporalFormulaKind::Future { operand, .. }
                | TemporalFormulaKind::Globally { operand, .. }
                | TemporalFormulaKind::Once { operand, .. }
                | TemporalFormulaKind::Historically { operand, .. }
                | TemporalFormulaKind::StrongPrevious { operand }
                | TemporalFormulaKind::WeakPrevious { operand } => pending.push(operand),
                TemporalFormulaKind::False
                | TemporalFormulaKind::True
                | TemporalFormulaKind::Literal { .. } => {}
            }
        }
        let mut plans = Vec::new();
        plans
            .try_reserve_exact(self.past_plans.len())
            .map_err(|_| TemporalError::Allocation)?;
        plans.extend(
            self.past_plans
                .iter()
                .filter(|plan| {
                    usize::try_from(plan.row)
                        .ok()
                        .is_some_and(|index| visited.get(index).copied().unwrap_or(false))
                })
                .copied(),
        );
        Ok(plans)
    }

    fn start_future_residual<E>(
        &self,
        binding: TemporalBindingIdentity,
        checked_loop: bool,
        context: TemporalBindingContext,
        root: u64,
        observation: TemporalVisit<'_>,
        atoms: &mut VisitAtoms<'_, E>,
        limits: TemporalLimits,
        seed: &ExpansionBranch,
        used_work: &mut u64,
        cancelled: Option<&dyn TemporalCancellation>,
    ) -> ReadResult<TemporalFutureResidual, E> {
        let nested_observation = nested_residual_observation(observation);
        let plans = self.past_plans_for_root(root)?;
        let mut pending = Vec::new();
        pending
            .try_reserve_exact(1)
            .map_err(|_| TemporalError::Allocation)?;
        pending.push(self.task(root, true)?);
        let mut past_memory = Vec::new();
        past_memory
            .try_reserve_exact(plans.len())
            .map_err(|_| TemporalError::Allocation)?;
        for plan in &plans {
            let memory = seed
                .past_memory
                .iter()
                .find(|memory| memory.row == plan.row)
                .map(try_clone_past_memory)
                .transpose()?
                .unwrap_or(TemporalPastMemory {
                    row: plan.row,
                    samples: Vec::new(),
                });
            past_memory.push(memory);
        }
        let mut deferred_past = Vec::new();
        deferred_past
            .try_reserve_exact(seed.deferred_past.len())
            .map_err(|_| TemporalError::Allocation)?;
        deferred_past.extend(
            seed.deferred_past
                .iter()
                .filter(|deferred| plans.iter().any(|plan| plan.row == deferred.task.row))
                .copied(),
        );
        let state = TemporalState {
            property: self.property,
            root,
            binding,
            context,
            // The nested residual is seeded at this observation's anchor.
            // Mark it as unpositioned so progress_inner evaluates the anchor
            // before subtracting any distance from a fresh task.
            position: None,
            waiting_activation: false,
            age: seed.age,
            total_age: seed.total_age,
            pending,
            resolutions: try_clone_vec(&seed.resolutions)?,
            past_memory,
            deferred_past,
        };
        let pending_state = state.try_clone_state()?;
        let prior = atoms.enter_nested();
        let transitions = self.progress_seeded(
            state,
            nested_observation,
            atoms,
            limits,
            checked_loop,
            used_work,
            cancelled,
        );
        let order = atoms.leave_nested(prior);
        let mut outcomes = nested_outcomes(transitions?, order)?;
        if outcomes.is_empty()
            && nested_observation.closure == TemporalClosure::Open
            && usize::try_from(root)
                .ok()
                .and_then(|index| self.rows.get(index))
                .is_some_and(|row| {
                    matches!(
                        row.kind,
                        TemporalFormulaKind::Future { interval, .. }
                            if interval.end.is_none_or(|end| end > 0)
                    )
                })
        {
            outcomes
                .try_reserve(1)
                .map_err(|_| TemporalError::Allocation)?;
            outcomes.push(ResidualOutcome::State(pending_state));
        }
        Ok(TemporalFutureResidual { root, outcomes })
    }

    fn advance_future_residual<E>(
        &self,
        residual: &mut TemporalFutureResidual,
        observation: TemporalVisit<'_>,
        atoms: &mut VisitAtoms<'_, E>,
        limits: TemporalLimits,
        checked_loop: bool,
        used_work: &mut u64,
        cancelled: Option<&dyn TemporalCancellation>,
    ) -> ReadResult<(), E> {
        // The loop target belongs to the enclosing past/property state. An
        // anchored future residual has a different root and must retain an
        // open suffix here; the enclosing transition performs the loop check.
        let nested_observation = nested_residual_observation(observation);
        let mut next = Vec::new();
        let mut state_count = 0;
        for outcome in &residual.outcomes {
            check_cancellation(cancelled, *used_work)?;
            let ResidualOutcome::State(state) = outcome else {
                next.try_reserve(1).map_err(|_| TemporalError::Allocation)?;
                next.push(outcome.try_clone()?);
                continue;
            };
            let prior = atoms.enter_nested();
            let transitions = self.progress_inner(
                state.try_clone_state()?,
                nested_observation,
                atoms,
                limits,
                false,
                checked_loop,
                used_work,
                cancelled,
            );
            let order = atoms.leave_nested(prior);
            let transitions = transitions?;
            state_count = usize::checked_add(state_count, transitions.len())
                .ok_or(TemporalError::CountOverflow)?;
            if state_count
                > usize::try_from(limits.max_states).map_err(|_| TemporalError::CountOverflow)?
            {
                return Err(TemporalError::StateLimit.into());
            }
            let outcomes = nested_outcomes(transitions, order)?;
            next.try_reserve(outcomes.len())
                .map_err(|_| TemporalError::Allocation)?;
            next.extend(outcomes);
        }
        residual.outcomes = next;
        Ok(())
    }

    fn progress<E>(
        &self,
        state: TemporalState,
        observation: TemporalVisit<'_>,
        atoms: &mut VisitAtoms<'_, E>,
        limits: TemporalLimits,
        checked_loop: bool,
        cancelled: Option<&dyn TemporalCancellation>,
    ) -> ReadResult<Vec<TemporalTransition>, E> {
        let mut used_work = 0;
        self.progress_inner(
            state,
            observation,
            atoms,
            limits,
            false,
            checked_loop,
            &mut used_work,
            cancelled,
        )
    }

    fn progress_seeded<E>(
        &self,
        state: TemporalState,
        observation: TemporalVisit<'_>,
        atoms: &mut VisitAtoms<'_, E>,
        limits: TemporalLimits,
        checked_loop: bool,
        used_work: &mut u64,
        cancelled: Option<&dyn TemporalCancellation>,
    ) -> ReadResult<Vec<TemporalTransition>, E> {
        self.progress_inner(
            state,
            observation,
            atoms,
            limits,
            true,
            checked_loop,
            used_work,
            cancelled,
        )
    }

    fn progress_inner<E>(
        &self,
        state: TemporalState,
        observation: TemporalVisit<'_>,
        atoms: &mut VisitAtoms<'_, E>,
        limits: TemporalLimits,
        already_seeded: bool,
        checked_loop: bool,
        used_work: &mut u64,
        cancelled: Option<&dyn TemporalCancellation>,
    ) -> ReadResult<Vec<TemporalTransition>, E> {
        check_cancellation(cancelled, *used_work)?;
        let loop_target = match observation.closure {
            TemporalClosure::Loop { target } => {
                if target.property != self.property
                    || target.root != state.root
                    || target.binding != state.binding
                    || target.context != state.context
                {
                    return Err(TemporalError::LoopTargetMismatch.into());
                }
                Some(target.try_clone_state()?)
            }
            _ => None,
        };
        let starts = state.waiting_activation && observation.active;
        let waiting_activation = state.waiting_activation && !starts;
        let active_root_plans = self.past_plans_for_root(state.root)?;
        let active_acceptance = if waiting_activation {
            Vec::new()
        } else {
            acceptance_obligations(&self.rows, state.root, true).map_err(|error| match error {
                TemporalCompileError::Allocation => TemporalError::Allocation,
                TemporalCompileError::CountOverflow => TemporalError::CountOverflow,
                TemporalCompileError::InvalidPreparedGraph => TemporalError::InvalidProgramRow,
            })?
        };
        let delta = match state.context.distance {
            DistanceMode::Position => 1,
            DistanceMode::Counted => u64::from(observation.counted_edge),
        };
        let mut active_plans = Vec::new();
        active_plans
            .try_reserve_exact(active_root_plans.len())
            .map_err(|_| TemporalError::Allocation)?;
        active_plans.extend(
            active_root_plans
                .iter()
                .filter(|plan| {
                    state
                        .past_memory
                        .iter()
                        .any(|memory| memory.row == plan.row)
                })
                .copied(),
        );
        let age = if already_seeded {
            state.age
        } else if state.position.is_none() {
            0
        } else {
            next_age(state.age, delta, &active_plans)?
        };
        let total_age = if already_seeded {
            state.total_age
        } else if state.position.is_none() {
            0
        } else {
            state
                .total_age
                .checked_add(delta)
                .ok_or(TemporalError::CountOverflow)?
        };
        let mut pending = state.pending;
        if state.position.is_some() {
            for task in &mut pending {
                if let Some(end) = task.end {
                    if delta > end {
                        task.expired = true;
                    }
                    task.end = Some(end.saturating_sub(delta));
                }
                task.start = task.start.saturating_sub(delta);
            }
        }
        if starts {
            pending
                .try_reserve(1)
                .map_err(|_| TemporalError::Allocation)?;
            pending.push(self.task(state.root, true)?);
        }
        let initial = ExpansionBranch {
            work: pending,
            next: Vec::new(),
            resolutions: if already_seeded {
                state.resolutions
            } else {
                Vec::new()
            },
            past_memory: state.past_memory,
            deferred_past: state.deferred_past,
            age,
            total_age,
        };
        let prior_blocked = atoms.blocked_reads();
        let mut work = *used_work;
        let mut complete: Vec<TemporalTransition> = Vec::new();
        let mut stack = Vec::new();
        push_branch(&mut stack, initial, limits)?;
        if !already_seeded {
            stack = seed_past_memory(
                self,
                stack,
                &active_plans,
                atoms,
                state.binding,
                checked_loop,
                state.context,
                &observation,
                delta,
                limits,
                &mut work,
                cancelled,
            )?;
        }
        stack = settle_deferred_past(stack, &active_plans, atoms, limits, &mut work, cancelled)?;
        while let Some(mut branch) = stack.pop() {
            work = work.checked_add(1).ok_or(TemporalError::CountOverflow)?;
            check_cancellation(cancelled, work)?;
            if work > limits.max_work {
                return Err(TemporalError::WorkLimit.into());
            }
            let Some(task) = branch.work.pop() else {
                let mut marks = branch_marks(&branch, &active_acceptance)?;
                let next_state = TemporalState {
                    property: self.property,
                    root: state.root,
                    binding: state.binding,
                    context: state.context,
                    position: Some(observation.position),
                    waiting_activation,
                    age,
                    total_age,
                    pending: branch.next,
                    resolutions: branch.resolutions,
                    past_memory: branch.past_memory,
                    deferred_past: branch.deferred_past,
                };
                marks.sort_unstable_by_key(mark_order);
                if let Some(existing) = complete
                    .iter_mut()
                    .find(|transition| transition.state == next_state)
                {
                    for mark in marks {
                        if !existing.marks.contains(&mark) {
                            existing
                                .marks
                                .try_reserve(1)
                                .map_err(|_| TemporalError::Allocation)?;
                            existing.marks.push(mark);
                        }
                    }
                    existing.marks.sort_unstable_by_key(mark_order);
                } else {
                    if complete.len()
                        >= usize::try_from(limits.max_states)
                            .map_err(|_| TemporalError::CountOverflow)?
                    {
                        return Err(TemporalError::StateLimit.into());
                    }
                    complete
                        .try_reserve(1)
                        .map_err(|_| TemporalError::Allocation)?;
                    complete.push(TemporalTransition {
                        state: next_state,
                        marks,
                        loop_target: loop_target
                            .as_ref()
                            .map(TemporalState::try_clone_state)
                            .transpose()?,
                    });
                    atoms.record_nested(NestedOutcome::Completed)?;
                }
                let total_marks = complete.iter().try_fold(0_u64, |total, transition| {
                    total
                        .checked_add(
                            u64::try_from(transition.marks.len())
                                .map_err(|_| TemporalError::CountOverflow)?,
                        )
                        .ok_or(TemporalError::CountOverflow)
                })?;
                if total_marks > limits.max_marks {
                    return Err(TemporalError::MarkLimit.into());
                }
                continue;
            };
            self.expand_task(
                task,
                &observation,
                atoms,
                delta,
                state.context.distance,
                checked_loop,
                &active_plans,
                limits,
                branch,
                &mut stack,
            )?;
        }
        *used_work = work;
        if !matches!(observation.closure, TemporalClosure::Finite)
            || atoms.blocked_reads() != prior_blocked
        {
            return Ok(complete);
        }

        let extension_steps = self.finite_false_extension_steps()?;
        if extension_steps == 0 || complete.is_empty() {
            return Ok(complete);
        }
        let mut false_atoms = VisitAtoms::synthetic_false();
        let closure_position = observation.position;
        let mut frontier = complete;
        for offset in 1..=extension_steps {
            let position = closure_position
                .checked_add(offset)
                .ok_or(TemporalError::CountOverflow)?;
            let synthetic = TemporalVisit {
                position,
                progressed: true,
                counted_edge: true,
                active: false,
                closure: TemporalClosure::Open,
            };
            let mut next = Vec::new();
            for transition in frontier {
                check_cancellation(cancelled, *used_work)?;
                let successors = self.progress_inner(
                    transition.state,
                    synthetic,
                    &mut false_atoms,
                    limits,
                    false,
                    false,
                    used_work,
                    cancelled,
                )?;
                let successor_count = next
                    .len()
                    .checked_add(successors.len())
                    .ok_or(TemporalError::CountOverflow)?;
                if u64::try_from(successor_count).map_err(|_| TemporalError::CountOverflow)?
                    > limits.max_states
                {
                    return Err(TemporalError::StateLimit.into());
                }
                let successor_marks = successors.iter().try_fold(0_u64, |count, transition| {
                    count
                        .checked_add(
                            u64::try_from(transition.marks.len())
                                .map_err(|_| TemporalError::CountOverflow)?,
                        )
                        .ok_or(TemporalError::CountOverflow)
                })?;
                let existing_marks =
                    next.iter()
                        .try_fold(0_u64, |count, transition: &TemporalTransition| {
                            count
                                .checked_add(
                                    u64::try_from(transition.marks.len())
                                        .map_err(|_| TemporalError::CountOverflow)?,
                                )
                                .ok_or(TemporalError::CountOverflow)
                        })?;
                if existing_marks
                    .checked_add(successor_marks)
                    .ok_or(TemporalError::CountOverflow)?
                    > limits.max_marks
                {
                    return Err(TemporalError::MarkLimit.into());
                }
                next.try_reserve(successors.len())
                    .map_err(|_| TemporalError::Allocation)?;
                next.extend(successors);
            }
            frontier = next;
            if frontier.is_empty() {
                break;
            }
        }
        for transition in &mut frontier {
            transition.state.position = Some(closure_position);
        }
        Ok(frontier)
    }

    fn read_atom<E>(
        &self,
        slot: u64,
        visit: TemporalVisit<'_>,
        atoms: &mut VisitAtoms<'_, E>,
    ) -> ReadResult<Option<AtomCell>, E> {
        let slot = usize::try_from(slot).map_err(|_| TemporalError::InvalidProgramRow)?;
        let column = self
            .atom_columns
            .get(slot)
            .copied()
            .flatten()
            .ok_or(TemporalError::InvalidProgramRow)?;
        atoms.read(visit, column, self.atom_count)
    }

    fn expand_task<E>(
        &self,
        task: TemporalTask,
        observation: &TemporalVisit<'_>,
        atoms: &mut VisitAtoms<'_, E>,
        delta: u64,
        distance: DistanceMode,
        checked_loop: bool,
        past_plans: &[TemporalPastPlan],
        limits: TemporalLimits,
        mut branch: ExpansionBranch,
        stack: &mut Vec<ExpansionBranch>,
    ) -> ReadResult<(), E> {
        let row_index = usize::try_from(task.row).map_err(|_| TemporalError::CountOverflow)?;
        let row = self
            .rows
            .get(row_index)
            .ok_or(TemporalError::InvalidProgramRow)?;
        let child_task = |row: u64, positive: bool| self.task(row, positive);
        if task.expired {
            let value = match row.kind {
                TemporalFormulaKind::Future { .. } | TemporalFormulaKind::Until { .. } => {
                    !task.positive
                }
                TemporalFormulaKind::Globally { .. } | TemporalFormulaKind::Release { .. } => {
                    task.positive
                }
                _ => return Err(TemporalError::InvalidProgramRow.into()),
            };
            if value {
                push_branch(stack, branch, limits)?;
            }
            return Ok(());
        }
        match row.kind {
            TemporalFormulaKind::False | TemporalFormulaKind::True => {
                let value = matches!(row.kind, TemporalFormulaKind::True) == task.positive;
                if value {
                    push_branch(stack, branch, limits)?;
                }
                Ok(())
            }
            TemporalFormulaKind::Literal { slot, positive } => {
                let Some(cell) = self.read_atom(slot, *observation, atoms)? else {
                    atoms.record_nested(NestedOutcome::Blocked(branch.resolutions))?;
                    return Ok(());
                };
                let wanted = positive == task.positive;
                match cell {
                    AtomCell::Known(value) => {
                        if value == wanted {
                            push_branch(stack, branch, limits)?;
                        }
                        Ok(())
                    }
                    AtomCell::Missing(identity) | AtomCell::Conflicting(identity) => {
                        let missing = matches!(cell, AtomCell::Missing(_));
                        if let Some(existing) = branch
                            .resolutions
                            .iter()
                            .find(|resolution| resolution.identity == identity.value())
                            .copied()
                        {
                            if existing.missing != missing {
                                return Err(TemporalError::InvalidProgramRow.into());
                            }
                            record_resolution_slot(
                                &mut branch.resolutions,
                                slot,
                                identity.value(),
                                missing,
                                existing.value,
                            )?;
                            if existing.value == wanted {
                                push_branch(stack, branch, limits)?;
                            }
                            return Ok(());
                        }
                        for value in [false, true] {
                            if value != wanted {
                                continue;
                            }
                            let mut alternative = branch.try_clone_branch()?;
                            push_resolution(
                                &mut alternative.resolutions,
                                TemporalCellResolution {
                                    slot,
                                    identity: identity.value(),
                                    missing,
                                    value,
                                },
                            )?;
                            push_branch(stack, alternative, limits)?;
                        }
                        Ok(())
                    }
                }
            }
            TemporalFormulaKind::And { left, right } => {
                if task.positive {
                    push_task(&mut branch.work, child_task(right, true)?)?;
                    push_task(&mut branch.work, child_task(left, true)?)?;
                    push_branch(stack, branch, limits)?;
                } else {
                    let mut right_branch = branch.try_clone_branch()?;
                    push_task(&mut right_branch.work, child_task(right, false)?)?;
                    push_branch(stack, right_branch, limits)?;
                    push_task(&mut branch.work, child_task(left, false)?)?;
                    push_branch(stack, branch, limits)?;
                }
                Ok(())
            }
            TemporalFormulaKind::Or { left, right } => {
                if task.positive {
                    let mut right_branch = branch.try_clone_branch()?;
                    push_task(&mut right_branch.work, child_task(right, true)?)?;
                    push_branch(stack, right_branch, limits)?;
                    push_task(&mut branch.work, child_task(left, true)?)?;
                    push_branch(stack, branch, limits)?;
                } else {
                    push_task(&mut branch.work, child_task(right, false)?)?;
                    push_task(&mut branch.work, child_task(left, false)?)?;
                    push_branch(stack, branch, limits)?;
                }
                Ok(())
            }
            TemporalFormulaKind::Future { interval, operand }
            | TemporalFormulaKind::Globally { interval, operand } => {
                let existential =
                    matches!(row.kind, TemporalFormulaKind::Future { .. }) == task.positive;
                let continuation = temporal_continuation(task, 0);
                let can_continue =
                    temporal_can_continue(task, distance, observation.closure, checked_loop);
                if existential {
                    if can_continue {
                        let mut continuing = branch.try_clone_branch()?;
                        push_task(&mut continuing.next, continuation)?;
                        push_branch(stack, continuing, limits)?;
                    }
                    if task.start == 0 {
                        let mut witness = branch.try_clone_branch()?;
                        push_task(&mut witness.work, child_task(operand, task.positive)?)?;
                        push_branch(stack, witness, limits)?;
                    }
                } else {
                    if task.start == 0 {
                        push_task(&mut branch.work, child_task(operand, task.positive)?)?;
                    }
                    if can_continue {
                        push_task(&mut branch.next, continuation)?;
                    }
                    push_branch(stack, branch, limits)?;
                }
                let _ = interval;
                Ok(())
            }
            TemporalFormulaKind::Until { left, right, .. } if task.positive => self
                .expand_until(
                    task,
                    left,
                    right,
                    observation,
                    delta,
                    distance,
                    observation.closure,
                    checked_loop,
                    limits,
                    branch,
                    stack,
                )
                .map_err(Into::into),
            TemporalFormulaKind::Until { left, right, .. } => self
                .expand_release(
                    task,
                    left,
                    right,
                    observation,
                    delta,
                    distance,
                    observation.closure,
                    checked_loop,
                    limits,
                    branch,
                    stack,
                )
                .map_err(Into::into),
            TemporalFormulaKind::Release { left, right, .. } if task.positive => self
                .expand_release(
                    task,
                    left,
                    right,
                    observation,
                    delta,
                    distance,
                    observation.closure,
                    checked_loop,
                    limits,
                    branch,
                    stack,
                )
                .map_err(Into::into),
            TemporalFormulaKind::Release { left, right, .. } => self
                .expand_until(
                    task,
                    left,
                    right,
                    observation,
                    delta,
                    distance,
                    observation.closure,
                    checked_loop,
                    limits,
                    branch,
                    stack,
                )
                .map_err(Into::into),
            TemporalFormulaKind::Once { .. }
            | TemporalFormulaKind::Historically { .. }
            | TemporalFormulaKind::StrongPrevious { .. }
            | TemporalFormulaKind::WeakPrevious { .. }
            | TemporalFormulaKind::Since { .. }
            | TemporalFormulaKind::Triggered { .. } => {
                let memory = branch
                    .past_memory
                    .iter()
                    .find(|memory| memory.row == task.row)
                    .ok_or(TemporalError::PastProgressionUnavailable)?;
                let plan = past_plans
                    .iter()
                    .find(|plan| plan.row == task.row)
                    .ok_or(TemporalError::PastProgressionUnavailable)?;
                match evaluate_past(
                    plan,
                    memory,
                    task.positive,
                    branch.total_age,
                    observation.position,
                ) {
                    TemporalTruth::True => push_branch(stack, branch, limits)?,
                    TemporalTruth::False => {}
                    TemporalTruth::Blocked => {
                        atoms.use_blocked_sample()?;
                        atoms.record_nested(NestedOutcome::Blocked(branch.resolutions))?;
                    }
                    TemporalTruth::Pending => {
                        branch
                            .deferred_past
                            .try_reserve(1)
                            .map_err(|_| TemporalError::Allocation)?;
                        branch.deferred_past.push(TemporalDeferredPast {
                            task,
                            anchor_age: branch.total_age,
                            anchor_position: observation.position,
                        });
                        push_branch(stack, branch, limits)?;
                    }
                }
                Ok(())
            }
        }
    }

    fn expand_until(
        &self,
        task: TemporalTask,
        left: u64,
        right: u64,
        _observation: &TemporalVisit<'_>,
        _delta: u64,
        distance: DistanceMode,
        closure: TemporalClosure<'_>,
        checked_loop: bool,
        limits: TemporalLimits,
        mut branch: ExpansionBranch,
        stack: &mut Vec<ExpansionBranch>,
    ) -> Result<(), TemporalError> {
        if task.start == 0 {
            let mut witness = branch.try_clone_branch()?;
            push_task(&mut witness.work, self.task(right, task.positive)?)?;
            let continuation = temporal_continuation(task, 0);
            if temporal_can_continue(task, distance, closure, checked_loop) {
                push_task(&mut branch.work, self.task(left, task.positive)?)?;
                push_task(&mut branch.next, continuation)?;
                push_branch(stack, branch, limits)?;
            }
            push_branch(stack, witness, limits)?;
            return Ok(());
        }
        let continuation = temporal_continuation(task, 0);
        let can_continue = temporal_can_continue(task, distance, closure, checked_loop);
        if can_continue {
            push_task(&mut branch.work, self.task(left, task.positive)?)?;
            push_task(&mut branch.next, continuation)?;
            push_branch(stack, branch, limits)?;
        }
        Ok(())
    }

    fn expand_release(
        &self,
        task: TemporalTask,
        left: u64,
        right: u64,
        _observation: &TemporalVisit<'_>,
        _delta: u64,
        distance: DistanceMode,
        closure: TemporalClosure<'_>,
        checked_loop: bool,
        limits: TemporalLimits,
        mut branch: ExpansionBranch,
        stack: &mut Vec<ExpansionBranch>,
    ) -> Result<(), TemporalError> {
        if task.start == 0 {
            push_task(&mut branch.work, self.task(right, task.positive)?)?;
            let continuation = temporal_continuation(task, 0);
            let can_continue = temporal_can_continue(task, distance, closure, checked_loop);
            if can_continue {
                let mut left_branch = branch.try_clone_branch()?;
                push_task(&mut left_branch.work, self.task(left, task.positive)?)?;
                push_task(&mut branch.next, continuation)?;
                push_branch(stack, branch, limits)?;
                push_branch(stack, left_branch, limits)?;
                return Ok(());
            }
            push_branch(stack, branch, limits)?;
            return Ok(());
        }

        let continuation = temporal_continuation(task, 0);
        let can_continue = temporal_can_continue(task, distance, closure, checked_loop);
        if can_continue {
            let mut continuation_branch = branch.try_clone_branch()?;
            push_task(&mut continuation_branch.next, continuation)?;
            push_branch(stack, continuation_branch, limits)?;
        } else {
            push_branch(stack, branch.try_clone_branch()?, limits)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ExpansionBranch {
    work: Vec<TemporalTask>,
    next: Vec<TemporalTask>,
    resolutions: Vec<TemporalCellResolution>,
    past_memory: Vec<TemporalPastMemory>,
    deferred_past: Vec<TemporalDeferredPast>,
    age: u64,
    total_age: u64,
}

impl ExpansionBranch {
    fn try_clone_branch(&self) -> Result<Self, TemporalError> {
        Ok(Self {
            work: try_clone_vec(&self.work)?,
            next: try_clone_vec(&self.next)?,
            resolutions: try_clone_vec(&self.resolutions)?,
            past_memory: {
                let mut memories = Vec::new();
                memories
                    .try_reserve_exact(self.past_memory.len())
                    .map_err(|_| TemporalError::Allocation)?;
                for memory in &self.past_memory {
                    memories.push(try_clone_past_memory(memory)?);
                }
                memories
            },
            deferred_past: try_clone_vec(&self.deferred_past)?,
            age: self.age,
            total_age: self.total_age,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
/// A signed past obligation kept alive until anchored future samples settle.
struct TemporalDeferredPast {
    task: TemporalTask,
    anchor_age: u64,
    anchor_position: u64,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum TemporalPastKind {
    Once,
    Historically,
    StrongPrevious,
    WeakPrevious,
    Since,
    Triggered,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct TemporalPastPlan {
    row: u64,
    kind: TemporalPastKind,
    interval: DiscreteInterval,
    left: u64,
    right: Option<u64>,
    false_left: Option<bool>,
    false_right: Option<bool>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
/// One historical operand sample with its own anchored future progress.
struct TemporalPastSample {
    distance: u64,
    total_age: u64,
    position: u64,
    // An absent value represents a blocked anchor during the current visit.
    left: Option<bool>,
    right: Option<bool>,
    shared_future: bool,
    left_future: Option<TemporalFutureResidual>,
    right_future: Option<TemporalFutureResidual>,
}

impl TemporalPastSample {
    fn left_truth(&self) -> TemporalTruth {
        self.left_future.as_ref().map_or_else(
            || self.left.map_or(TemporalTruth::Blocked, bool_truth),
            residual_truth,
        )
    }

    fn right_truth(&self) -> TemporalTruth {
        self.right_future.as_ref().map_or_else(
            || self.right.map_or(TemporalTruth::Blocked, bool_truth),
            residual_truth,
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum TemporalTruth {
    False,
    True,
    Pending,
    Blocked,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
/// Branch-local tableau frontier for a future formula at one past sample.
struct TemporalFutureResidual {
    root: u64,
    outcomes: Vec<ResidualOutcome>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum ResidualOutcome {
    State(TemporalState),
    // A partial completion is kept only while draining independent work.
    Blocked(Vec<TemporalCellResolution>),
}

impl ResidualOutcome {
    fn resolutions(&self) -> &[TemporalCellResolution] {
        match self {
            Self::State(state) => &state.resolutions,
            Self::Blocked(resolutions) => resolutions,
        }
    }

    fn try_clone(&self) -> Result<Self, TemporalError> {
        Ok(match self {
            Self::State(state) => Self::State(state.try_clone_state()?),
            Self::Blocked(resolutions) => Self::Blocked(try_clone_vec(resolutions)?),
        })
    }
}

impl TemporalFutureResidual {
    fn states(&self) -> impl Iterator<Item = &TemporalState> {
        self.outcomes.iter().filter_map(|outcome| match outcome {
            ResidualOutcome::State(state) => Some(state),
            ResidualOutcome::Blocked(_) => None,
        })
    }
}

fn nested_outcomes(
    transitions: Vec<TemporalTransition>,
    order: Option<Vec<NestedOutcome>>,
) -> Result<Vec<ResidualOutcome>, TemporalError> {
    let mut outcomes = Vec::new();
    let mut states = transitions.into_iter().map(|transition| transition.state);
    if let Some(order) = order {
        outcomes
            .try_reserve_exact(order.len())
            .map_err(|_| TemporalError::Allocation)?;
        for item in order {
            outcomes.push(match item {
                NestedOutcome::Completed => {
                    ResidualOutcome::State(states.next().ok_or(TemporalError::InvalidProgramRow)?)
                }
                NestedOutcome::Blocked(resolutions) => ResidualOutcome::Blocked(resolutions),
            });
        }
        if states.next().is_some() {
            return Err(TemporalError::InvalidProgramRow);
        }
    } else {
        outcomes
            .try_reserve_exact(states.len())
            .map_err(|_| TemporalError::Allocation)?;
        outcomes.extend(states.map(ResidualOutcome::State));
    }
    Ok(outcomes)
}

fn try_clone_future_residual(
    source: &TemporalFutureResidual,
) -> Result<TemporalFutureResidual, TemporalError> {
    let mut outcomes = Vec::new();
    outcomes
        .try_reserve_exact(source.outcomes.len())
        .map_err(|_| TemporalError::Allocation)?;
    for outcome in &source.outcomes {
        outcomes.push(outcome.try_clone()?);
    }
    Ok(TemporalFutureResidual {
        root: source.root,
        outcomes,
    })
}

fn try_clone_past_sample(source: &TemporalPastSample) -> Result<TemporalPastSample, TemporalError> {
    Ok(TemporalPastSample {
        distance: source.distance,
        total_age: source.total_age,
        position: source.position,
        left: source.left,
        right: source.right,
        shared_future: source.shared_future,
        left_future: source
            .left_future
            .as_ref()
            .map(try_clone_future_residual)
            .transpose()?,
        right_future: source
            .right_future
            .as_ref()
            .map(try_clone_future_residual)
            .transpose()?,
    })
}

fn try_clone_past_memory(source: &TemporalPastMemory) -> Result<TemporalPastMemory, TemporalError> {
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(source.samples.len())
        .map_err(|_| TemporalError::Allocation)?;
    for sample in &source.samples {
        samples.push(try_clone_past_sample(sample)?);
    }
    Ok(TemporalPastMemory {
        row: source.row,
        samples,
    })
}

fn branch_for_future_residual(
    branch: ExpansionBranch,
    residual: TemporalFutureResidual,
) -> Result<Vec<(ExpansionBranch, TemporalFutureResidual)>, TemporalError> {
    if residual.outcomes.is_empty() {
        return singleton((branch, residual));
    }
    let mut branches = Vec::new();
    branches
        .try_reserve(residual.outcomes.len())
        .map_err(|_| TemporalError::Allocation)?;
    for outcome in residual.outcomes {
        let mut next = branch.try_clone_branch()?;
        if merge_resolutions(&mut next, outcome.resolutions())? {
            branches.push((
                next,
                TemporalFutureResidual {
                    root: residual.root,
                    outcomes: singleton(outcome)?,
                },
            ));
        }
    }
    Ok(branches)
}

fn merge_resolutions(
    branch: &mut ExpansionBranch,
    resolutions: &[TemporalCellResolution],
) -> Result<bool, TemporalError> {
    for resolution in resolutions {
        if let Some(existing) = branch.resolutions.iter().find(|existing| {
            existing.slot == resolution.slot && existing.identity == resolution.identity
        }) {
            if existing.value != resolution.value || existing.missing != resolution.missing {
                return Ok(false);
            }
        } else {
            branch
                .resolutions
                .try_reserve(1)
                .map_err(|_| TemporalError::Allocation)?;
            branch.resolutions.push(*resolution);
        }
    }
    Ok(true)
}

fn constrain_memory_residual(
    choices: Vec<(ExpansionBranch, TemporalPastMemory)>,
    sample_index: usize,
    left: bool,
    limits: TemporalLimits,
) -> Result<Vec<(ExpansionBranch, TemporalPastMemory)>, TemporalError> {
    let mut constrained = Vec::new();
    for (branch, memory) in choices {
        let sample = memory
            .samples
            .get(sample_index)
            .ok_or(TemporalError::InvalidProgramRow)?;
        let residual = if left {
            sample.left_future.as_ref()
        } else {
            sample.right_future.as_ref()
        };
        let Some(residual) = residual else {
            constrained
                .try_reserve(1)
                .map_err(|_| TemporalError::Allocation)?;
            constrained.push((branch, memory));
            continue;
        };
        if residual.outcomes.is_empty() {
            constrained
                .try_reserve(1)
                .map_err(|_| TemporalError::Allocation)?;
            constrained.push((branch, memory));
            continue;
        }
        for outcome in &residual.outcomes {
            if constrained.len()
                >= usize::try_from(limits.max_states).map_err(|_| TemporalError::CountOverflow)?
            {
                return Err(TemporalError::StateLimit);
            }
            let mut next_branch = branch.try_clone_branch()?;
            if !merge_resolutions(&mut next_branch, outcome.resolutions())? {
                continue;
            }
            let mut next_memory = try_clone_past_memory(&memory)?;
            let sample = next_memory
                .samples
                .get_mut(sample_index)
                .ok_or(TemporalError::InvalidProgramRow)?;
            let selected = TemporalFutureResidual {
                root: residual.root,
                outcomes: singleton(outcome.try_clone()?)?,
            };
            let shared = sample
                .shared_future
                .then(|| try_clone_future_residual(&selected))
                .transpose()?;
            if left {
                sample.left_future = Some(selected);
                if let Some(shared) = shared {
                    sample.right_future = Some(shared);
                }
            } else {
                sample.right_future = Some(selected);
                if let Some(shared) = shared {
                    sample.left_future = Some(shared);
                }
            }
            constrained
                .try_reserve(1)
                .map_err(|_| TemporalError::Allocation)?;
            constrained.push((next_branch, next_memory));
        }
    }
    Ok(constrained)
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct TemporalPastMemory {
    row: u64,
    samples: Vec<TemporalPastSample>,
}

fn settle_deferred_past<E>(
    branches: Vec<ExpansionBranch>,
    past_plans: &[TemporalPastPlan],
    atoms: &mut VisitAtoms<'_, E>,
    limits: TemporalLimits,
    work: &mut u64,
    cancelled: Option<&dyn TemporalCancellation>,
) -> Result<Vec<ExpansionBranch>, TemporalError> {
    let mut settled = Vec::new();
    for mut branch in branches {
        *work = work.checked_add(1).ok_or(TemporalError::CountOverflow)?;
        check_cancellation(cancelled, *work)?;
        if *work > limits.max_work {
            return Err(TemporalError::WorkLimit);
        }
        let mut retained = Vec::new();
        retained
            .try_reserve_exact(branch.deferred_past.len())
            .map_err(|_| TemporalError::Allocation)?;
        let mut viable = true;
        for deferred in branch.deferred_past.drain(..) {
            let plan = past_plans
                .iter()
                .find(|plan| plan.row == deferred.task.row)
                .ok_or(TemporalError::PastProgressionUnavailable)?;
            let memory = branch
                .past_memory
                .iter()
                .find(|memory| memory.row == deferred.task.row)
                .ok_or(TemporalError::PastProgressionUnavailable)?;
            match evaluate_past(
                plan,
                memory,
                deferred.task.positive,
                deferred.anchor_age,
                deferred.anchor_position,
            ) {
                TemporalTruth::True => {}
                TemporalTruth::False => {
                    viable = false;
                    break;
                }
                TemporalTruth::Pending => retained.push(deferred),
                TemporalTruth::Blocked => {
                    atoms.use_blocked_sample()?;
                    if atoms.captures_nested_outcomes() {
                        atoms.record_nested(NestedOutcome::Blocked(try_clone_vec(
                            &branch.resolutions,
                        )?))?;
                    }
                    retained.push(deferred);
                }
            }
        }
        if viable {
            branch.deferred_past = retained;
            if settled.len()
                >= usize::try_from(limits.max_states).map_err(|_| TemporalError::CountOverflow)?
            {
                return Err(TemporalError::StateLimit);
            }
            settled
                .try_reserve(1)
                .map_err(|_| TemporalError::Allocation)?;
            settled.push(branch);
        }
    }
    Ok(settled)
}

fn seed_past_memory<E>(
    program: &TemporalProgram,
    mut branches: Vec<ExpansionBranch>,
    plans: &[TemporalPastPlan],
    atoms: &mut VisitAtoms<'_, E>,
    binding: TemporalBindingIdentity,
    checked_loop: bool,
    context: TemporalBindingContext,
    observation: &TemporalVisit<'_>,
    delta: u64,
    limits: TemporalLimits,
    work: &mut u64,
    cancelled: Option<&dyn TemporalCancellation>,
) -> ReadResult<Vec<ExpansionBranch>, E> {
    for plan in plans {
        check_cancellation(cancelled, *work)?;
        let mut updated = Vec::new();
        for branch in branches {
            *work = work.checked_add(1).ok_or(TemporalError::CountOverflow)?;
            check_cancellation(cancelled, *work)?;
            if *work > limits.max_work {
                return Err(TemporalError::WorkLimit.into());
            }
            let mut memory = branch
                .past_memory
                .iter()
                .find(|memory| memory.row == plan.row)
                .map(try_clone_past_memory)
                .transpose()?
                .ok_or(TemporalError::InvalidProgramRow)?;
            let retain_sample = |sample: &TemporalPastSample| {
                plan.interval.end.is_none_or(|end| sample.distance <= end)
                    || branch.deferred_past.iter().any(|deferred| {
                        deferred.task.row == plan.row
                            && sample.position <= deferred.anchor_position
                            && deferred.anchor_age >= sample.total_age
                            && deferred.anchor_age - sample.total_age >= plan.interval.start
                            && plan
                                .interval
                                .end
                                .is_none_or(|end| deferred.anchor_age - sample.total_age <= end)
                    })
            };
            for sample in &mut memory.samples {
                sample.distance = sample
                    .distance
                    .checked_add(delta)
                    .ok_or(TemporalError::CountOverflow)?;
                if atoms.is_pulled() && !retain_sample(sample) {
                    continue;
                }
                if let Some(residual) = &mut sample.left_future {
                    program.advance_future_residual(
                        residual,
                        *observation,
                        atoms,
                        limits,
                        checked_loop,
                        work,
                        cancelled,
                    )?;
                }
                if let Some(residual) = &mut sample.right_future {
                    program.advance_future_residual(
                        residual,
                        *observation,
                        atoms,
                        limits,
                        checked_loop,
                        work,
                        cancelled,
                    )?;
                }
            }
            memory.samples.retain(retain_sample);
            let mut choices = Vec::new();
            choices
                .try_reserve_exact(1)
                .map_err(|_| TemporalError::Allocation)?;
            choices.push((branch, memory));
            let sample_count = choices
                .first()
                .map_or(0, |(_, memory)| memory.samples.len());
            for sample_index in 0..sample_count {
                choices = constrain_memory_residual(choices, sample_index, true, limits)?;
                choices = constrain_memory_residual(choices, sample_index, false, limits)?;
            }
            for (branch, memory) in choices {
                let left_branches = read_past_operand(
                    program,
                    atoms,
                    branch,
                    plan.left,
                    plans,
                    binding,
                    context,
                    checked_loop,
                    *observation,
                    limits,
                    work,
                    cancelled,
                )?;
                for (left_branch, left) in left_branches {
                    let right_branches = match plan.right {
                        Some(right) if right == plan.left => {
                            singleton((left_branch, left.try_clone()?))?
                        }
                        Some(right) => read_past_operand(
                            program,
                            atoms,
                            left_branch,
                            right,
                            plans,
                            binding,
                            context,
                            checked_loop,
                            *observation,
                            limits,
                            work,
                            cancelled,
                        )?,
                        None => singleton((left_branch, left.without_future()))?,
                    };
                    for (mut branch, right) in right_branches {
                        let branch_memory = branch
                            .past_memory
                            .iter_mut()
                            .find(|memory| memory.row == plan.row)
                            .ok_or(TemporalError::InvalidProgramRow)?;
                        *branch_memory = try_clone_past_memory(&memory)?;
                        let (left, left_future) = left.try_clone()?.parts();
                        let (right, right_future) = right.parts();
                        branch_memory
                            .samples
                            .try_reserve(1)
                            .map_err(|_| TemporalError::Allocation)?;
                        branch_memory.samples.insert(
                            0,
                            TemporalPastSample {
                                distance: 0,
                                total_age: branch.total_age,
                                position: observation.position,
                                left,
                                right,
                                shared_future: plan.right == Some(plan.left),
                                left_future,
                                right_future,
                            },
                        );
                        if branch_memory.samples.len()
                            > usize::try_from(limits.max_past_positions)
                                .map_err(|_| TemporalError::CountOverflow)?
                        {
                            return Err(TemporalError::PastMemoryLimit.into());
                        }
                        if updated.len()
                            >= usize::try_from(limits.max_states)
                                .map_err(|_| TemporalError::CountOverflow)?
                        {
                            return Err(TemporalError::StateLimit.into());
                        }
                        updated
                            .try_reserve(1)
                            .map_err(|_| TemporalError::Allocation)?;
                        updated.push(branch);
                    }
                }
            }
        }
        branches = updated;
    }
    Ok(branches)
}

enum PastReading {
    Known(bool),
    Future(TemporalFutureResidual),
    Blocked,
}

impl PastReading {
    fn try_clone(&self) -> Result<Self, TemporalError> {
        Ok(match self {
            Self::Known(value) => Self::Known(*value),
            Self::Future(residual) => Self::Future(try_clone_future_residual(residual)?),
            Self::Blocked => Self::Blocked,
        })
    }

    fn without_future(&self) -> Self {
        match self {
            Self::Known(value) => Self::Known(*value),
            Self::Future(_) => Self::Known(false),
            Self::Blocked => Self::Blocked,
        }
    }

    fn parts(self) -> (Option<bool>, Option<TemporalFutureResidual>) {
        match self {
            Self::Known(value) => (Some(value), None),
            Self::Future(residual) => (Some(false), Some(residual)),
            Self::Blocked => (None, None),
        }
    }
}

fn read_past_operand<E>(
    program: &TemporalProgram,
    atoms: &mut VisitAtoms<'_, E>,
    branch: ExpansionBranch,
    row: u64,
    plans: &[TemporalPastPlan],
    binding: TemporalBindingIdentity,
    context: TemporalBindingContext,
    checked_loop: bool,
    visit: TemporalVisit<'_>,
    limits: TemporalLimits,
    work: &mut u64,
    cancelled: Option<&dyn TemporalCancellation>,
) -> ReadResult<Vec<(ExpansionBranch, PastReading)>, E> {
    if program.formula_contains_future(row)? {
        let residual = program.start_future_residual(
            binding,
            checked_loop,
            context,
            row,
            visit,
            atoms,
            limits,
            &branch,
            work,
            cancelled,
        )?;
        Ok(try_map_vec(
            branch_for_future_residual(branch, residual)?,
            |(branch, residual)| (branch, PastReading::Future(residual)),
        )?)
    } else {
        Ok(try_map_vec(
            resolve_formula(program, atoms, branch, row, plans, &visit, limits, 0)?,
            |(branch, value)| {
                (
                    branch,
                    value.map_or(PastReading::Blocked, PastReading::Known),
                )
            },
        )?)
    }
}

fn resolve_formula<E>(
    program: &TemporalProgram,
    atoms: &mut VisitAtoms<'_, E>,
    mut branch: ExpansionBranch,
    row_id: u64,
    plans: &[TemporalPastPlan],
    observation: &TemporalVisit<'_>,
    limits: TemporalLimits,
    depth: u32,
) -> ReadResult<Vec<(ExpansionBranch, Option<bool>)>, E> {
    if depth > crate::MAX_RECURSION_DEPTH {
        return Err(TemporalError::WorkLimit.into());
    }
    let row_index = usize::try_from(row_id).map_err(|_| TemporalError::CountOverflow)?;
    let row = program
        .rows
        .get(row_index)
        .ok_or(TemporalError::InvalidProgramRow)?;
    match row.kind {
        TemporalFormulaKind::True => Ok(singleton((branch, Some(true)))?),
        TemporalFormulaKind::False => Ok(singleton((branch, Some(false)))?),
        TemporalFormulaKind::Literal { slot, positive } => {
            let Some(cell) = program.read_atom(slot, *observation, atoms)? else {
                return Ok(singleton((branch, None))?);
            };
            match cell {
                AtomCell::Known(value) => Ok(singleton((branch, Some(value == positive)))?),
                AtomCell::Missing(identity) | AtomCell::Conflicting(identity) => {
                    if let Some(resolution) = branch
                        .resolutions
                        .iter()
                        .find(|resolution| resolution.identity == identity.value())
                        .copied()
                    {
                        let missing = matches!(cell, AtomCell::Missing(_));
                        if resolution.missing != missing {
                            return Err(TemporalError::InvalidProgramRow.into());
                        }
                        record_resolution_slot(
                            &mut branch.resolutions,
                            slot,
                            identity.value(),
                            missing,
                            resolution.value,
                        )?;
                        let value = resolution.value == positive;
                        return Ok(singleton((branch, Some(value)))?);
                    }
                    let missing = matches!(cell, AtomCell::Missing(_));
                    let mut values = Vec::new();
                    values
                        .try_reserve_exact(2)
                        .map_err(|_| TemporalError::Allocation)?;
                    for value in [false, true] {
                        let mut alternative = branch.try_clone_branch()?;
                        push_resolution(
                            &mut alternative.resolutions,
                            TemporalCellResolution {
                                slot,
                                identity: identity.value(),
                                missing,
                                value,
                            },
                        )?;
                        if values.len()
                            >= usize::try_from(limits.max_states)
                                .map_err(|_| TemporalError::CountOverflow)?
                        {
                            return Err(TemporalError::StateLimit.into());
                        }
                        values.push((alternative, Some(value == positive)));
                    }
                    Ok(values)
                }
            }
        }
        TemporalFormulaKind::And { left, right } | TemporalFormulaKind::Or { left, right } => {
            let short_circuit = matches!(row.kind, TemporalFormulaKind::Or { .. });
            let left_values = resolve_formula(
                program,
                atoms,
                branch,
                left,
                plans,
                observation,
                limits,
                depth + 1,
            )?;
            let mut result = Vec::new();
            for (branch, left_value) in left_values {
                if left_value == Some(!short_circuit) {
                    let right_values = resolve_formula(
                        program,
                        atoms,
                        branch,
                        right,
                        plans,
                        observation,
                        limits,
                        depth + 1,
                    )?;
                    result
                        .try_reserve(right_values.len())
                        .map_err(|_| TemporalError::Allocation)?;
                    result.extend(right_values);
                } else {
                    result
                        .try_reserve(1)
                        .map_err(|_| TemporalError::Allocation)?;
                    result.push((branch, left_value));
                }
            }
            Ok(result)
        }
        TemporalFormulaKind::Once { .. }
        | TemporalFormulaKind::Historically { .. }
        | TemporalFormulaKind::StrongPrevious { .. }
        | TemporalFormulaKind::WeakPrevious { .. }
        | TemporalFormulaKind::Since { .. }
        | TemporalFormulaKind::Triggered { .. } => {
            let plan = plans
                .iter()
                .find(|plan| plan.row == row_id)
                .ok_or(TemporalError::PastProgressionUnavailable)?;
            let memory = branch
                .past_memory
                .iter()
                .find(|memory| memory.row == row_id)
                .ok_or(TemporalError::PastProgressionUnavailable)?;
            let value = evaluate_past(plan, memory, true, branch.total_age, observation.position);
            let mut result = Vec::new();
            result
                .try_reserve_exact(1)
                .map_err(|_| TemporalError::Allocation)?;
            match value {
                TemporalTruth::True => result.push((branch, Some(true))),
                TemporalTruth::False => result.push((branch, Some(false))),
                TemporalTruth::Blocked => {
                    atoms.use_blocked_sample()?;
                    result.push((branch, None));
                }
                TemporalTruth::Pending => {
                    return Err(TemporalError::PastProgressionUnavailable.into())
                }
            }
            Ok(result)
        }
        _ => Err(TemporalError::PastProgressionUnavailable.into()),
    }
}

fn evaluate_past(
    plan: &TemporalPastPlan,
    memory: &TemporalPastMemory,
    positive: bool,
    anchor_age: u64,
    anchor_position: u64,
) -> TemporalTruth {
    let sample_distance = |sample: &TemporalPastSample| {
        if sample.position <= anchor_position && sample.total_age <= anchor_age {
            Some(anchor_age - sample.total_age)
        } else {
            None
        }
    };
    let in_interval = |sample: &TemporalPastSample| {
        sample_distance(sample).is_some_and(|distance| {
            distance >= plan.interval.start && plan.interval.end.is_none_or(|end| distance <= end)
        })
    };
    let right = TemporalPastSample::right_truth;
    let pre_origin_start = anchor_age.checked_add(1);
    let has_pre_origin =
        pre_origin_start.is_some_and(|start| plan.interval.end.is_some_and(|end| end >= start));
    let value = match plan.kind {
        TemporalPastKind::Once => {
            let values = memory
                .samples
                .iter()
                .filter(|sample| in_interval(sample))
                .map(right);
            let real = existential_truth(values);
            if !has_pre_origin {
                real
            } else {
                match plan.false_right {
                    Some(true) => TemporalTruth::True,
                    Some(false) => real,
                    None => truth_or(real, TemporalTruth::Pending),
                }
            }
        }
        TemporalPastKind::Historically => {
            let real = universal_truth(
                memory
                    .samples
                    .iter()
                    .filter(|sample| in_interval(sample))
                    .map(right),
            );
            if !has_pre_origin {
                real
            } else {
                match plan.false_left {
                    Some(false) => TemporalTruth::False,
                    Some(true) => real,
                    None => truth_and(real, TemporalTruth::Pending),
                }
            }
        }
        TemporalPastKind::StrongPrevious => {
            let values = memory
                .samples
                .iter()
                .filter(|sample| sample_distance(sample) == Some(1))
                .map(right);
            let real = existential_truth(values);
            if real == TemporalTruth::False && anchor_age == 0 {
                plan.false_left.map_or(TemporalTruth::Pending, bool_truth)
            } else {
                real
            }
        }
        TemporalPastKind::WeakPrevious => {
            let mut found = false;
            let mut value = TemporalTruth::True;
            for sample in &memory.samples {
                if sample_distance(sample) == Some(1) {
                    found = true;
                    value = truth_and(value, right(sample));
                }
            }
            if !found && anchor_age == 0 {
                plan.false_left.map_or(TemporalTruth::Pending, bool_truth)
            } else if !found {
                TemporalTruth::True
            } else {
                value
            }
        }
        TemporalPastKind::Since => since_truth(
            memory,
            plan,
            plan.interval,
            anchor_age,
            anchor_position,
            false,
            false,
        ),
        TemporalPastKind::Triggered => truth_not(since_truth(
            memory,
            plan,
            plan.interval,
            anchor_age,
            anchor_position,
            true,
            true,
        )),
    };
    if positive {
        value
    } else {
        truth_not(value)
    }
}

fn bool_truth(value: bool) -> TemporalTruth {
    if value {
        TemporalTruth::True
    } else {
        TemporalTruth::False
    }
}

fn residual_truth(residual: &TemporalFutureResidual) -> TemporalTruth {
    if residual
        .states()
        .any(|state| state.pending.is_empty() && state.deferred_past.is_empty())
    {
        TemporalTruth::True
    } else if residual
        .outcomes
        .iter()
        .any(|outcome| matches!(outcome, ResidualOutcome::Blocked(_)))
    {
        TemporalTruth::Blocked
    } else if residual.outcomes.is_empty() {
        TemporalTruth::False
    } else {
        TemporalTruth::Pending
    }
}

fn truth_not(value: TemporalTruth) -> TemporalTruth {
    match value {
        TemporalTruth::False => TemporalTruth::True,
        TemporalTruth::True => TemporalTruth::False,
        TemporalTruth::Pending => TemporalTruth::Pending,
        TemporalTruth::Blocked => TemporalTruth::Blocked,
    }
}

fn truth_and(left: TemporalTruth, right: TemporalTruth) -> TemporalTruth {
    match (left, right) {
        (TemporalTruth::False, _) | (_, TemporalTruth::False) => TemporalTruth::False,
        (TemporalTruth::True, TemporalTruth::True) => TemporalTruth::True,
        (TemporalTruth::Blocked, _) | (_, TemporalTruth::Blocked) => TemporalTruth::Blocked,
        _ => TemporalTruth::Pending,
    }
}

fn truth_or(left: TemporalTruth, right: TemporalTruth) -> TemporalTruth {
    match (left, right) {
        (TemporalTruth::True, _) | (_, TemporalTruth::True) => TemporalTruth::True,
        (TemporalTruth::False, TemporalTruth::False) => TemporalTruth::False,
        (TemporalTruth::Blocked, _) | (_, TemporalTruth::Blocked) => TemporalTruth::Blocked,
        _ => TemporalTruth::Pending,
    }
}

fn existential_truth(values: impl IntoIterator<Item = TemporalTruth>) -> TemporalTruth {
    let mut result = TemporalTruth::False;
    for value in values {
        result = truth_or(result, value);
        if result == TemporalTruth::True {
            break;
        }
    }
    result
}

fn universal_truth(values: impl IntoIterator<Item = TemporalTruth>) -> TemporalTruth {
    let mut result = TemporalTruth::True;
    for value in values {
        result = truth_and(result, value);
        if result == TemporalTruth::False {
            break;
        }
    }
    result
}

fn since_truth(
    memory: &TemporalPastMemory,
    plan: &TemporalPastPlan,
    interval: DiscreteInterval,
    anchor_age: u64,
    anchor_position: u64,
    negate_left: bool,
    negate_right: bool,
) -> TemporalTruth {
    let distance = |sample: &TemporalPastSample| {
        if sample.position <= anchor_position && sample.total_age <= anchor_age {
            Some(anchor_age - sample.total_age)
        } else {
            None
        }
    };
    let mut result = TemporalTruth::False;
    for (candidate_index, candidate) in memory.samples.iter().enumerate() {
        let Some(candidate_distance) = distance(candidate) else {
            continue;
        };
        if candidate_distance < interval.start
            || interval.end.is_some_and(|end| candidate_distance > end)
        {
            continue;
        }
        let candidate_right = candidate.right_truth();
        let candidate_right = if negate_right {
            truth_not(candidate_right)
        } else {
            candidate_right
        };
        if candidate_right == TemporalTruth::False {
            continue;
        }
        let guards = memory.samples[..candidate_index]
            .iter()
            .filter(|sample| {
                distance(sample).is_some_and(|sample_distance| {
                    sample_distance >= interval.start && sample_distance <= candidate_distance
                })
            })
            .map(|sample| {
                let value = sample.left_truth();
                if negate_left {
                    truth_not(value)
                } else {
                    value
                }
            });
        let guard = universal_truth(guards);
        result = truth_or(result, truth_and(candidate_right, guard));
        if result == TemporalTruth::True {
            return result;
        }
    }
    let pre_origin_start = anchor_age.checked_add(1);
    if let Some(candidate_distance) = pre_origin_start
        .map(|start| start.max(interval.start))
        .filter(|start| interval.end.is_some_and(|end| end >= *start))
    {
        let candidate_right = plan.false_right.map_or(TemporalTruth::Pending, bool_truth);
        let candidate_right = if negate_right {
            truth_not(candidate_right)
        } else {
            candidate_right
        };
        if candidate_right != TemporalTruth::False {
            let pre_origin_left = plan.false_left.map_or(TemporalTruth::Pending, bool_truth);
            let pre_origin_left = if negate_left {
                truth_not(pre_origin_left)
            } else {
                pre_origin_left
            };
            let virtual_guard = if pre_origin_start.is_some_and(|start| start < candidate_distance)
            {
                pre_origin_left
            } else {
                TemporalTruth::True
            };
            let real_guard = universal_truth(
                memory
                    .samples
                    .iter()
                    .filter(|sample| {
                        distance(sample).is_some_and(|sample_distance| {
                            sample_distance >= interval.start
                                && sample_distance <= candidate_distance
                        })
                    })
                    .map(|sample| {
                        let value = sample.left_truth();
                        if negate_left {
                            truth_not(value)
                        } else {
                            value
                        }
                    }),
            );
            result = truth_or(
                result,
                truth_and(candidate_right, truth_and(virtual_guard, real_guard)),
            );
        }
    }
    result
}

fn push_branch(
    stack: &mut Vec<ExpansionBranch>,
    branch: ExpansionBranch,
    limits: TemporalLimits,
) -> Result<(), TemporalError> {
    if let Some(existing) = stack.iter().position(|queued| queued == &branch) {
        stack.remove(existing);
        stack.push(branch);
        return Ok(());
    }
    if stack.len()
        >= usize::try_from(limits.max_states).map_err(|_| TemporalError::CountOverflow)?
    {
        return Err(TemporalError::StateLimit);
    }
    stack
        .try_reserve(1)
        .map_err(|_| TemporalError::Allocation)?;
    stack.push(branch);
    Ok(())
}

fn push_task(tasks: &mut Vec<TemporalTask>, task: TemporalTask) -> Result<(), TemporalError> {
    tasks
        .try_reserve(1)
        .map_err(|_| TemporalError::Allocation)?;
    tasks.push(task);
    Ok(())
}

fn push_resolution(
    resolutions: &mut Vec<TemporalCellResolution>,
    resolution: TemporalCellResolution,
) -> Result<(), TemporalError> {
    resolutions
        .try_reserve(1)
        .map_err(|_| TemporalError::Allocation)?;
    resolutions.push(resolution);
    Ok(())
}

fn record_resolution_slot(
    resolutions: &mut Vec<TemporalCellResolution>,
    slot: u64,
    identity: u64,
    missing: bool,
    value: bool,
) -> Result<(), TemporalError> {
    if resolutions
        .iter()
        .any(|resolution| resolution.slot == slot && resolution.identity == identity)
    {
        return Ok(());
    }
    push_resolution(
        resolutions,
        TemporalCellResolution {
            slot,
            identity,
            missing,
            value,
        },
    )
}

fn temporal_continuation(task: TemporalTask, delta: u64) -> TemporalTask {
    TemporalTask {
        start: task.start.saturating_sub(delta),
        end: task.end.map(|end| end.saturating_sub(delta)),
        ..task
    }
}

fn prepared_rows(
    rows: &[TemporalFormulaRow],
    columns: &[Option<AtomColumn>],
) -> Result<Vec<bool>, TemporalCompileError> {
    let mut ready = Vec::new();
    ready
        .try_reserve_exact(rows.len())
        .map_err(|_| TemporalCompileError::Allocation)?;
    for row in rows {
        let child = |row: u64| {
            usize::try_from(row)
                .ok()
                .and_then(|row| ready.get(row).copied())
                .ok_or(TemporalCompileError::InvalidPreparedGraph)
        };
        let prepared = match row.kind {
            TemporalFormulaKind::True | TemporalFormulaKind::False => true,
            TemporalFormulaKind::Literal { slot, .. } => usize::try_from(slot)
                .ok()
                .and_then(|slot| columns.get(slot))
                .ok_or(TemporalCompileError::InvalidPreparedGraph)?
                .is_some(),
            TemporalFormulaKind::Future { operand, .. }
            | TemporalFormulaKind::Globally { operand, .. }
            | TemporalFormulaKind::Once { operand, .. }
            | TemporalFormulaKind::Historically { operand, .. }
            | TemporalFormulaKind::StrongPrevious { operand }
            | TemporalFormulaKind::WeakPrevious { operand } => child(operand)?,
            TemporalFormulaKind::And { left, right }
            | TemporalFormulaKind::Or { left, right }
            | TemporalFormulaKind::Until { left, right, .. }
            | TemporalFormulaKind::Release { left, right, .. }
            | TemporalFormulaKind::Since { left, right, .. }
            | TemporalFormulaKind::Triggered { left, right, .. } => child(left)? & child(right)?,
        };
        ready.push(prepared);
    }
    Ok(ready)
}

fn nested_residual_observation(observation: TemporalVisit<'_>) -> TemporalVisit<'_> {
    TemporalVisit {
        closure: if matches!(
            observation.closure,
            TemporalClosure::Finite | TemporalClosure::Loop { .. }
        ) {
            TemporalClosure::Open
        } else {
            observation.closure
        },
        ..observation
    }
}

fn temporal_has_next(task: TemporalTask, delta: u64) -> bool {
    task.end.is_none_or(|end| end >= delta)
}

fn temporal_can_continue(
    task: TemporalTask,
    distance: DistanceMode,
    closure: TemporalClosure<'_>,
    checked_loop: bool,
) -> bool {
    if task.expired {
        return false;
    }
    match closure {
        TemporalClosure::Finite => task.end.is_none_or(|end| end > 0),
        TemporalClosure::Loop { .. } if checked_loop => {
            task.end.is_none() || (distance == DistanceMode::Counted && task.end.is_some())
        }
        TemporalClosure::Loop { .. } => task.end.is_none(),
        TemporalClosure::Open => match distance {
            DistanceMode::Position => task.end.is_none_or(|end| end > 0),
            DistanceMode::Counted => temporal_has_next(task, 0),
        },
    }
}

fn next_age(age: u64, delta: u64, plans: &[TemporalPastPlan]) -> Result<u64, TemporalError> {
    if plans.iter().any(|plan| plan.interval.end.is_none()) {
        return age.checked_add(delta).ok_or(TemporalError::CountOverflow);
    }
    let cap = plans
        .iter()
        .filter_map(|plan| plan.interval.end)
        .max()
        .map_or(0, |end| end.saturating_add(1));
    Ok(age.saturating_add(delta).min(cap))
}

fn check_cancellation(
    cancelled: Option<&dyn TemporalCancellation>,
    work_visit: u64,
) -> Result<(), TemporalError> {
    if cancelled.is_some_and(|probe| probe.cancelled_at(work_visit)) {
        Err(TemporalError::Cancelled)
    } else {
        Ok(())
    }
}

fn branch_marks(
    branch: &ExpansionBranch,
    obligations: &[TemporalAcceptanceObligation],
) -> Result<Vec<TemporalMark>, TemporalError> {
    let mut marks = Vec::new();
    let mark_capacity = obligations
        .len()
        .checked_add(branch.resolutions.len())
        .ok_or(TemporalError::CountOverflow)?;
    marks
        .try_reserve_exact(mark_capacity)
        .map_err(|_| TemporalError::Allocation)?;
    for obligation in obligations {
        let accepting = !branch
            .next
            .iter()
            .any(|task| task.row == obligation.formula_row)
            && !branch.past_memory.iter().any(|memory| {
                memory.samples.iter().any(|sample| {
                    sample.left_future.as_ref().is_some_and(|residual| {
                        temporal_residual_has_pending_row(residual, obligation.formula_row)
                    }) || sample.right_future.as_ref().is_some_and(|residual| {
                        temporal_residual_has_pending_row(residual, obligation.formula_row)
                    })
                })
            });
        marks.push(TemporalMark::Acceptance {
            obligation: obligation.id,
            accepting,
        });
    }
    marks.extend(
        branch
            .resolutions
            .iter()
            .map(|resolution| TemporalMark::CellResolution {
                slot: resolution.slot,
                identity: resolution.identity,
                missing: resolution.missing,
                value: resolution.value,
            }),
    );
    Ok(marks)
}

fn temporal_state_has_pending_row(state: &TemporalState, row: u64) -> bool {
    state.pending.iter().any(|task| task.row == row)
        || state.past_memory.iter().any(|memory| {
            memory.samples.iter().any(|sample| {
                sample
                    .left_future
                    .as_ref()
                    .is_some_and(|residual| temporal_residual_has_pending_row(residual, row))
                    || sample
                        .right_future
                        .as_ref()
                        .is_some_and(|residual| temporal_residual_has_pending_row(residual, row))
            })
        })
}

fn temporal_residual_has_pending_row(residual: &TemporalFutureResidual, row: u64) -> bool {
    (residual.root == row && residual.outcomes.is_empty())
        || residual
            .states()
            .any(|state| temporal_state_has_pending_row(state, row))
}

fn mark_order(mark: &TemporalMark) -> (u8, u64, u64, bool) {
    match mark {
        TemporalMark::Acceptance {
            obligation,
            accepting,
        } => (0, *obligation, 0, *accepting),
        TemporalMark::CellResolution {
            slot,
            identity,
            value,
            ..
        } => (1, *slot, *identity, *value),
    }
}

fn push(
    rows: &mut Vec<TemporalFormulaRow>,
    source_occurrence: u64,
    kind: TemporalFormulaKind,
) -> Result<u64, TemporalCompileError> {
    let index = u64::try_from(rows.len()).map_err(|_| TemporalCompileError::CountOverflow)?;
    rows.push(TemporalFormulaRow {
        source_occurrence,
        kind,
    });
    Ok(index)
}

fn acceptance_obligations(
    rows: &[TemporalFormulaRow],
    root: u64,
    include_bounded: bool,
) -> Result<Vec<TemporalAcceptanceObligation>, TemporalCompileError> {
    let mut visited = Vec::new();
    visited
        .try_reserve_exact(rows.len())
        .map_err(|_| TemporalCompileError::Allocation)?;
    visited.resize(rows.len(), false);
    let mut pending = Vec::new();
    let pending_capacity = rows
        .len()
        .checked_mul(2)
        .ok_or(TemporalCompileError::CountOverflow)?;
    pending
        .try_reserve_exact(pending_capacity)
        .map_err(|_| TemporalCompileError::Allocation)?;
    pending.push(root);
    let mut result = Vec::new();
    result
        .try_reserve_exact(rows.len())
        .map_err(|_| TemporalCompileError::Allocation)?;

    while let Some(row_id) = pending.pop() {
        let row_index =
            usize::try_from(row_id).map_err(|_| TemporalCompileError::InvalidPreparedGraph)?;
        let was_visited = visited
            .get_mut(row_index)
            .ok_or(TemporalCompileError::InvalidPreparedGraph)?;
        if *was_visited {
            continue;
        }
        *was_visited = true;
        let row = rows
            .get(row_index)
            .ok_or(TemporalCompileError::InvalidPreparedGraph)?;
        match row.kind {
            TemporalFormulaKind::Until {
                interval,
                left,
                right,
            } => {
                if include_bounded || interval.end.is_none() {
                    let id = u64::try_from(result.len())
                        .map_err(|_| TemporalCompileError::CountOverflow)?;
                    result.push(TemporalAcceptanceObligation {
                        id,
                        source_occurrence: row.source_occurrence,
                        formula_row: row_id,
                    });
                }
                pending.push(right);
                pending.push(left);
            }
            TemporalFormulaKind::Future { interval, operand } => {
                if include_bounded || interval.end.is_none() {
                    let id = u64::try_from(result.len())
                        .map_err(|_| TemporalCompileError::CountOverflow)?;
                    result.push(TemporalAcceptanceObligation {
                        id,
                        source_occurrence: row.source_occurrence,
                        formula_row: row_id,
                    });
                }
                pending.push(operand);
            }
            TemporalFormulaKind::And { left, right }
            | TemporalFormulaKind::Or { left, right }
            | TemporalFormulaKind::Release { left, right, .. }
            | TemporalFormulaKind::Since { left, right, .. }
            | TemporalFormulaKind::Triggered { left, right, .. } => {
                pending.push(right);
                pending.push(left);
            }
            TemporalFormulaKind::Globally { operand, .. }
            | TemporalFormulaKind::Once { operand, .. }
            | TemporalFormulaKind::Historically { operand, .. }
            | TemporalFormulaKind::StrongPrevious { operand }
            | TemporalFormulaKind::WeakPrevious { operand } => pending.push(operand),
            TemporalFormulaKind::False
            | TemporalFormulaKind::True
            | TemporalFormulaKind::Literal { .. } => {}
        }
    }
    Ok(result)
}

fn past_plans(
    rows: &[TemporalFormulaRow],
    root: u64,
) -> Result<Vec<TemporalPastPlan>, TemporalCompileError> {
    let mut reachable = Vec::new();
    reachable
        .try_reserve_exact(rows.len())
        .map_err(|_| TemporalCompileError::Allocation)?;
    reachable.resize(rows.len(), false);
    let mut pending = Vec::new();
    pending
        .try_reserve_exact(
            rows.len()
                .checked_mul(2)
                .ok_or(TemporalCompileError::CountOverflow)?,
        )
        .map_err(|_| TemporalCompileError::Allocation)?;
    pending.push(root);
    while let Some(row_id) = pending.pop() {
        let index =
            usize::try_from(row_id).map_err(|_| TemporalCompileError::InvalidPreparedGraph)?;
        let seen = reachable
            .get_mut(index)
            .ok_or(TemporalCompileError::InvalidPreparedGraph)?;
        if *seen {
            continue;
        }
        *seen = true;
        let row = rows
            .get(index)
            .ok_or(TemporalCompileError::InvalidPreparedGraph)?;
        match row.kind {
            TemporalFormulaKind::And { left, right }
            | TemporalFormulaKind::Or { left, right }
            | TemporalFormulaKind::Until { left, right, .. }
            | TemporalFormulaKind::Release { left, right, .. }
            | TemporalFormulaKind::Since { left, right, .. }
            | TemporalFormulaKind::Triggered { left, right, .. } => {
                pending.push(right);
                pending.push(left);
            }
            TemporalFormulaKind::Future { operand, .. }
            | TemporalFormulaKind::Globally { operand, .. }
            | TemporalFormulaKind::Once { operand, .. }
            | TemporalFormulaKind::Historically { operand, .. }
            | TemporalFormulaKind::StrongPrevious { operand }
            | TemporalFormulaKind::WeakPrevious { operand } => pending.push(operand),
            TemporalFormulaKind::False
            | TemporalFormulaKind::True
            | TemporalFormulaKind::Literal { .. } => {}
        }
    }

    let mut plans = Vec::new();
    plans
        .try_reserve_exact(rows.len())
        .map_err(|_| TemporalCompileError::Allocation)?;
    for (index, row) in rows.iter().enumerate() {
        if !reachable.get(index).copied().unwrap_or(false) {
            continue;
        }
        let (kind, interval, left, right) = match row.kind {
            TemporalFormulaKind::Once { interval, operand } => {
                (TemporalPastKind::Once, interval, operand, Some(operand))
            }
            TemporalFormulaKind::Historically { interval, operand } => (
                TemporalPastKind::Historically,
                interval,
                operand,
                Some(operand),
            ),
            TemporalFormulaKind::StrongPrevious { operand } => (
                TemporalPastKind::StrongPrevious,
                DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand,
                Some(operand),
            ),
            TemporalFormulaKind::WeakPrevious { operand } => (
                TemporalPastKind::WeakPrevious,
                DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand,
                Some(operand),
            ),
            TemporalFormulaKind::Since {
                interval,
                left,
                right,
            } => (TemporalPastKind::Since, interval, left, Some(right)),
            TemporalFormulaKind::Triggered {
                interval,
                left,
                right,
            } => (TemporalPastKind::Triggered, interval, left, Some(right)),
            _ => continue,
        };
        plans.push(TemporalPastPlan {
            row: u64::try_from(index).map_err(|_| TemporalCompileError::CountOverflow)?,
            kind,
            interval,
            left,
            right,
            false_left: false_completion(rows, left, 0)?,
            false_right: right
                .map(|right| false_completion(rows, right, 0))
                .transpose()?
                .flatten(),
        });
    }
    Ok(plans)
}

fn false_completion(
    rows: &[TemporalFormulaRow],
    row_id: u64,
    depth: u32,
) -> Result<Option<bool>, TemporalCompileError> {
    if depth > crate::MAX_RECURSION_DEPTH {
        return Err(TemporalCompileError::InvalidPreparedGraph);
    }
    let row_index = usize::try_from(row_id).map_err(|_| TemporalCompileError::CountOverflow)?;
    let row = rows
        .get(row_index)
        .ok_or(TemporalCompileError::InvalidPreparedGraph)?;
    let child = |child_id| false_completion(rows, child_id, depth + 1);
    match row.kind {
        TemporalFormulaKind::False => Ok(Some(false)),
        TemporalFormulaKind::True => Ok(Some(true)),
        TemporalFormulaKind::Literal { positive, .. } => Ok(Some(!positive)),
        TemporalFormulaKind::And { left, right } => match (child(left)?, child(right)?) {
            (Some(left), Some(right)) => Ok(Some(left && right)),
            _ => Ok(None),
        },
        TemporalFormulaKind::Or { left, right } => match (child(left)?, child(right)?) {
            (Some(left), Some(right)) => Ok(Some(left || right)),
            _ => Ok(None),
        },
        TemporalFormulaKind::Once { operand, .. }
        | TemporalFormulaKind::Historically { operand, .. } => child(operand),
        TemporalFormulaKind::StrongPrevious { operand } => child(operand),
        TemporalFormulaKind::WeakPrevious { operand } => child(operand),
        TemporalFormulaKind::Since { right, .. } => child(right),
        TemporalFormulaKind::Triggered { right, .. } => child(right),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod capacity_tests {
    use super::{
        next_age, try_reserve_capacity, TemporalError, TemporalPastKind, TemporalPastPlan,
    };
    use tl_syntax::formula::discrete::DiscreteInterval;

    #[test]
    fn temporal_capacity_overflow_maps_to_typed_allocation_refusal() {
        let mut items = Vec::<u8>::new();
        assert_eq!(
            try_reserve_capacity(&mut items, usize::MAX),
            Err(TemporalError::Allocation),
        );
        assert!(items.is_empty(), "failed reservation publishes no elements");
    }

    #[test]
    fn temporal_age_overflow_maps_to_typed_count_refusal() {
        let plan = TemporalPastPlan {
            row: 0,
            kind: TemporalPastKind::Once,
            interval: DiscreteInterval {
                start: 0,
                end: None,
            },
            left: 0,
            right: None,
            false_left: None,
            false_right: None,
        };
        assert_eq!(
            next_age(u64::MAX, 1, &[plan]),
            Err(TemporalError::CountOverflow)
        );
    }
}
