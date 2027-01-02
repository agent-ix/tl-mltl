//! Prepared execution for wide, borrowed discrete formula graphs.

use std::mem::size_of;

#[path = "discrete/temporal.rs"]
mod temporal;
pub use temporal::{
    AtomAnswer, HistoryBand, HistoryTransform, LiveAcceptance, LiveAssertion, LiveCellChoice,
    LiveHistoryOwner, LiveOccurrence, LivePastMemory, LivePhase, LiveProofView, LiveSourceManifest,
    PreviousRegion, TemporalAcceptanceObligation, TemporalActivationMode, TemporalAtoms,
    TemporalBindingContext, TemporalBindingIdentity, TemporalCancellation, TemporalClosure,
    TemporalCompileError, TemporalError, TemporalFormulaKind, TemporalFormulaRow, TemporalLimits,
    TemporalLiveState, TemporalLiveTransition, TemporalLiveness, TemporalLoopAdmission,
    TemporalLoopScope, TemporalMark, TemporalObservation, TemporalProgram,
    TemporalPullLoopAdmission, TemporalPullLoopScope, TemporalReadError, TemporalState,
    TemporalTransition, TemporalVisit,
};
#[cfg(feature = "independent-checking")]
pub use temporal::{
    TemporalQualificationDeferredPast, TemporalQualificationPastBank,
    TemporalQualificationPastSample, TemporalQualificationResolution, TemporalQualificationState,
    TemporalQualificationTask,
};

use tl_syntax::formula::discrete::{
    AtomSlotIdentity, DiscreteExtent, DiscreteGraphError, DiscreteGraphInput, DiscreteGraphLimits,
    DiscreteGraphView, DiscreteNodeKind, DiscreteProfile, PreparedFormulaIdentity,
    PreparedSubformulaIdentity,
};

/// Wide prepared-execution API identity.
pub const DISCRETE_EXECUTION_V1: &str = "tl-mltl.discrete-execution/v1";

/// Opaque identity for a host-owned registry of prepared properties.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ExecutionRegistryIdentity(u64);

impl ExecutionRegistryIdentity {
    /// Creates a registry identity assigned by the host.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Returns the opaque value without assigning it TL meaning.
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// Opaque identity for one binding's execution state.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ExecutionBindingIdentity(u64);

impl ExecutionBindingIdentity {
    /// Creates a binding identity assigned by the host.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Returns the opaque value without assigning it TL meaning.
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// A finite reach or an interval whose upper endpoint is unbounded.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TemporalReach {
    /// Maximum number of positions in this direction.
    Finite(u64),
    /// The admitted graph contains an unbounded interval in this direction.
    Unbounded,
}

impl TemporalReach {
    fn max(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unbounded, _) | (_, Self::Unbounded) => Self::Unbounded,
            (Self::Finite(left), Self::Finite(right)) => Self::Finite(left.max(right)),
        }
    }

    fn add(self, amount: Option<u64>) -> Result<Self, PreparationError> {
        match (self, amount) {
            (Self::Unbounded, _) | (_, None) => Ok(Self::Unbounded),
            (Self::Finite(value), Some(amount)) => value
                .checked_add(amount)
                .map(Self::Finite)
                .ok_or(PreparationError::CountOverflow),
        }
    }

    fn subtract(self, amount: u64) -> Self {
        match self {
            Self::Finite(value) => Self::Finite(value.saturating_sub(amount)),
            Self::Unbounded => Self::Unbounded,
        }
    }

    fn required_positions(self) -> Result<u64, PreparationError> {
        match self {
            Self::Finite(reach) => reach.checked_add(1).ok_or(PreparationError::CountOverflow),
            Self::Unbounded => Err(PreparationError::UnboundedPastReach),
        }
    }
}

/// Caller-owned limits for preparing a discrete graph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreparationLimits {
    /// Shape, node, slot, and graph-validation limits.
    pub graph: DiscreteGraphLimits,
    /// Additional TL preparation work units.
    pub max_work: u64,
    /// Bytes available for the preparation summary and atom read order.
    pub max_plan_bytes: u64,
}

/// Resource requirements derived from the admitted graph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreparedPlanSummary {
    /// Number of occurrence rows in the source graph.
    pub occurrence_count: u64,
    /// Number of referenced atom slots in deterministic first-use order.
    pub atom_read_count: u64,
    /// Maximum future lookahead from the root.
    pub lookahead: TemporalReach,
    /// Maximum past history reach from the root.
    pub past_reach: TemporalReach,
    /// Temporal families and lasso mode admitted by this plan.
    pub capabilities: PreparedCapabilities,
    /// Scratch bytes used to produce the immutable summary.
    pub scratch_bytes: u64,
}

/// Temporal execution families supported by the admitted graph and build.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreparedCapabilities {
    /// The graph contains supported future-time operators.
    pub future: bool,
    /// The graph contains supported past-time operators.
    pub past: bool,
    /// The plan profile and feature set permit lasso execution.
    pub lasso: bool,
}

/// Failure to admit or prepare a wide discrete graph.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PreparationError {
    /// The graph boundary refused the supplied graph.
    Graph(DiscreteGraphError),
    /// The feature-gated infinite profile was requested without its opt-in.
    InfiniteFeatureDisabled,
    /// Preparation exceeded its caller-supplied work budget.
    WorkLimitExceeded { work: u64, limit: u64 },
    /// Preparation exceeded its caller-supplied byte budget.
    ScratchLimitExceeded { bytes: u64, limit: u64 },
    /// A checked count or reach computation overflowed.
    CountOverflow,
    /// A required allocation could not be reserved.
    AllocationFailure { requested_bytes: u64 },
    /// The host returned less storage than the requested scratch requirement.
    StorageReservationTooSmall { requested: u64, granted: u64 },
    /// The graph has no root row.
    EmptyGraph,
    /// An explicitly prepared auxiliary root is outside the graph.
    RootNotInGraph { root: u64 },
    /// Past history is unbounded and cannot fit a finite carry window.
    UnboundedPastReach,
}

impl From<DiscreteGraphError> for PreparationError {
    fn from(error: DiscreteGraphError) -> Self {
        Self::Graph(error)
    }
}

/// Preparation failure that preserves any stop supplied by the host.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PlanPreparationError<P> {
    /// The graph or caller-provided preparation budget was invalid.
    Invalid(PreparationError),
    /// The host refused cancellation, work, or storage before preparation.
    Host(HostStop<P>),
}

impl<P> From<PreparationError> for PlanPreparationError<P> {
    fn from(error: PreparationError) -> Self {
        Self::Invalid(error)
    }
}

fn node_operands(kind: DiscreteNodeKind) -> [Option<u64>; 2] {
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

/// Host-owned storage reservation released automatically with its plan or state.
pub struct StorageReservation {
    bytes: u64,
    release: Box<dyn FnMut(u64)>,
}

impl std::fmt::Debug for StorageReservation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StorageReservation")
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

impl StorageReservation {
    /// Creates a reservation lease with a host-owned release callback.
    pub fn new(bytes: u64, release: impl FnMut(u64) + 'static) -> Self {
        Self {
            bytes,
            release: Box::new(release),
        }
    }

    /// Returns the byte count held by this reservation.
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    fn shrink_to(&mut self, bytes: u64) -> bool {
        let Some(released) = self.bytes.checked_sub(bytes) else {
            return false;
        };
        (self.release)(released);
        self.bytes = bytes;
        true
    }
}

impl Drop for StorageReservation {
    fn drop(&mut self) {
        (self.release)(self.bytes);
    }
}

/// Immutable, borrowed graph preparation shared by multiple bindings.
#[derive(Debug)]
pub struct PreparedPlan<'a> {
    graph: DiscreteGraphView<'a>,
    registry: ExecutionRegistryIdentity,
    summary: PreparedPlanSummary,
    read_order: Vec<u64>,
    _storage: StorageReservation,
}

impl<'a> PreparedPlan<'a> {
    /// Validates a graph and derives its reusable plan with host-provided limits.
    pub fn prepare<H: ExecutionHost>(
        input: DiscreteGraphInput<'a>,
        registry: ExecutionRegistryIdentity,
        limits: PreparationLimits,
        host: &mut H,
    ) -> Result<Self, PlanPreparationError<H::Payload>> {
        Self::prepare_with_roots(input, registry, &[], limits, host)
    }

    /// Prepares the property root and additional roots in one shared atom-read plan.
    ///
    /// Auxiliary roots are used for fairness premises and other obligations that
    /// must observe the same carried word as the property. Their atoms are read
    /// once, in the same deterministic graph order, during each execution step.
    pub fn prepare_with_roots<H: ExecutionHost>(
        input: DiscreteGraphInput<'a>,
        registry: ExecutionRegistryIdentity,
        roots: &[u64],
        limits: PreparationLimits,
        host: &mut H,
    ) -> Result<Self, PlanPreparationError<H::Payload>> {
        host.poll_cancel().map_err(PlanPreparationError::Host)?;
        let node_count = u64::try_from(input.nodes.len())
            .map_err(|_| PlanPreparationError::Invalid(PreparationError::CountOverflow))?;
        let slot_count = u64::try_from(input.atom_slots.len())
            .map_err(|_| PlanPreparationError::Invalid(PreparationError::CountOverflow))?;
        let graph_work = node_count
            .checked_mul(3)
            .and_then(|work| work.checked_add(slot_count))
            .ok_or(PlanPreparationError::Invalid(
                PreparationError::CountOverflow,
            ))?;
        host.charge_work(graph_work)
            .map_err(PlanPreparationError::Host)?;
        let graph = DiscreteGraphView::new(input, limits.graph)
            .map_err(PreparationError::Graph)
            .map_err(PlanPreparationError::Invalid)?;
        if graph.profile() == DiscreteProfile::InfiniteTraceV1 && !cfg!(feature = "infinite-trace")
        {
            return Err(PlanPreparationError::Invalid(
                PreparationError::InfiniteFeatureDisabled,
            ));
        }
        let nodes = graph.nodes();
        // Preflight the worst-case aggregate without walking operand rows.
        // Four full-node scans run, reachability and reach-fold each inspect
        // at most two operands per row, and the atom-slot seen table is
        // initialized once.
        let root_count = u64::try_from(roots.len())
            .map_err(|_| PlanPreparationError::Invalid(PreparationError::CountOverflow))?;
        let preparation_work = node_count
            .checked_mul(8)
            .and_then(|work| work.checked_add(slot_count))
            .and_then(|work| work.checked_add(root_count))
            .ok_or(PlanPreparationError::Invalid(
                PreparationError::CountOverflow,
            ))?;
        if preparation_work > limits.max_work {
            return Err(PlanPreparationError::Invalid(
                PreparationError::WorkLimitExceeded {
                    work: preparation_work,
                    limit: limits.max_work,
                },
            ));
        }
        host.charge_work(preparation_work)
            .map_err(PlanPreparationError::Host)?;
        if nodes.is_empty() {
            return Err(PlanPreparationError::Invalid(PreparationError::EmptyGraph));
        }
        let node_count = u64::try_from(nodes.len())
            .map_err(|_| PlanPreparationError::Invalid(PreparationError::CountOverflow))?;
        let slot_count = u64::try_from(graph.atom_slots().len())
            .map_err(|_| PlanPreparationError::Invalid(PreparationError::CountOverflow))?;
        let node_size = u64::try_from(size_of::<NodeReach>())
            .map_err(|_| PlanPreparationError::Invalid(PreparationError::CountOverflow))?;
        let node_bytes = node_count
            .checked_mul(node_size)
            .ok_or(PlanPreparationError::Invalid(
                PreparationError::CountOverflow,
            ))?;
        let seen_bytes = slot_count;
        let reachable_bytes = node_count;
        let order_bytes = slot_count.checked_mul(size_of::<u64>() as u64).ok_or(
            PlanPreparationError::Invalid(PreparationError::CountOverflow),
        )?;
        let scratch_bytes = node_bytes
            .checked_add(seen_bytes)
            .and_then(|bytes| bytes.checked_add(reachable_bytes))
            .and_then(|bytes| bytes.checked_add(order_bytes))
            .ok_or(PlanPreparationError::Invalid(
                PreparationError::CountOverflow,
            ))?;
        if scratch_bytes > limits.max_plan_bytes {
            return Err(PlanPreparationError::Invalid(
                PreparationError::ScratchLimitExceeded {
                    bytes: scratch_bytes,
                    limit: limits.max_plan_bytes,
                },
            ));
        }
        let mut reservation = host
            .reserve_storage(scratch_bytes)
            .map_err(PlanPreparationError::Host)?;
        if reservation.bytes() < scratch_bytes {
            return Err(PlanPreparationError::Invalid(
                PreparationError::StorageReservationTooSmall {
                    requested: scratch_bytes,
                    granted: reservation.bytes(),
                },
            ));
        }
        let mut reaches = Vec::new();
        if reaches.try_reserve_exact(nodes.len()).is_err() {
            return Err(PlanPreparationError::Invalid(
                PreparationError::AllocationFailure {
                    requested_bytes: node_bytes,
                },
            ));
        }
        let mut seen = Vec::new();
        if seen.try_reserve_exact(graph.atom_slots().len()).is_err() {
            return Err(PlanPreparationError::Invalid(
                PreparationError::AllocationFailure {
                    requested_bytes: seen_bytes,
                },
            ));
        }
        seen.resize(graph.atom_slots().len(), false);
        let mut reachable = Vec::new();
        if reachable.try_reserve_exact(nodes.len()).is_err() {
            return Err(PlanPreparationError::Invalid(
                PreparationError::AllocationFailure {
                    requested_bytes: reachable_bytes,
                },
            ));
        }
        reachable.resize(nodes.len(), false);
        let root = usize::try_from(graph.root())
            .map_err(|_| PlanPreparationError::Invalid(PreparationError::CountOverflow))?;
        reachable[root] = true;
        for root in roots {
            let root_index = usize::try_from(*root)
                .map_err(|_| PlanPreparationError::Invalid(PreparationError::CountOverflow))?;
            let prepared = reachable.get_mut(root_index).ok_or_else(|| {
                PlanPreparationError::Invalid(PreparationError::RootNotInGraph { root: *root })
            })?;
            *prepared = true;
        }
        for index in (0..nodes.len()).rev() {
            if !reachable[index] {
                continue;
            }
            for operand in node_operands(nodes[index].kind).into_iter().flatten() {
                let child = usize::try_from(operand)
                    .map_err(|_| PlanPreparationError::Invalid(PreparationError::CountOverflow))?;
                let reachable_child =
                    reachable
                        .get_mut(child)
                        .ok_or(PlanPreparationError::Invalid(
                            PreparationError::CountOverflow,
                        ))?;
                *reachable_child = true;
            }
        }
        let mut read_order = Vec::new();
        if read_order
            .try_reserve_exact(graph.atom_slots().len())
            .is_err()
        {
            return Err(PlanPreparationError::Invalid(
                PreparationError::AllocationFailure {
                    requested_bytes: order_bytes,
                },
            ));
        }
        let mut work = 0_u64;
        for (node_index, node) in nodes.iter().enumerate() {
            work = work.checked_add(1).ok_or(PreparationError::CountOverflow)?;
            if work > limits.max_work {
                return Err(PreparationError::WorkLimitExceeded {
                    work,
                    limit: limits.max_work,
                }
                .into());
            }
            let child = |index: u64| -> Result<NodeReach, PreparationError> {
                let index = usize::try_from(index).map_err(|_| PreparationError::CountOverflow)?;
                reaches
                    .get(index)
                    .copied()
                    .ok_or(PreparationError::CountOverflow)
            };
            let mut reach = NodeReach::ZERO;
            match node.kind {
                DiscreteNodeKind::False | DiscreteNodeKind::True => {}
                DiscreteNodeKind::Atom { slot } => {
                    let slot_index =
                        usize::try_from(slot).map_err(|_| PreparationError::CountOverflow)?;
                    let was_seen = seen
                        .get_mut(slot_index)
                        .ok_or(PreparationError::CountOverflow)?;
                    if reachable[node_index] && !*was_seen {
                        *was_seen = true;
                        read_order.push(slot);
                    }
                }
                DiscreteNodeKind::Not { operand }
                | DiscreteNodeKind::StrongPrevious { operand } => {
                    work = work.checked_add(1).ok_or(PreparationError::CountOverflow)?;
                    if work > limits.max_work {
                        return Err(PreparationError::WorkLimitExceeded {
                            work,
                            limit: limits.max_work,
                        }
                        .into());
                    }
                    reach = child(operand)?;
                    if matches!(node.kind, DiscreteNodeKind::StrongPrevious { .. }) {
                        reach.future = reach.future.subtract(1);
                        reach.past = reach.past.add(Some(1))?;
                    }
                }
                DiscreteNodeKind::And { left, right }
                | DiscreteNodeKind::Or { left, right }
                | DiscreteNodeKind::Implies { left, right }
                | DiscreteNodeKind::Equivalent { left, right } => {
                    work = work.checked_add(2).ok_or(PreparationError::CountOverflow)?;
                    if work > limits.max_work {
                        return Err(PreparationError::WorkLimitExceeded {
                            work,
                            limit: limits.max_work,
                        }
                        .into());
                    }
                    reach = child(left)?.max(child(right)?);
                }
                DiscreteNodeKind::Future { interval, operand }
                | DiscreteNodeKind::Globally { interval, operand }
                | DiscreteNodeKind::Once { interval, operand }
                | DiscreteNodeKind::Historically { interval, operand } => {
                    work = work.checked_add(1).ok_or(PreparationError::CountOverflow)?;
                    if work > limits.max_work {
                        return Err(PreparationError::WorkLimitExceeded {
                            work,
                            limit: limits.max_work,
                        }
                        .into());
                    }
                    reach = child(operand)?;
                    if matches!(
                        node.kind,
                        DiscreteNodeKind::Future { .. } | DiscreteNodeKind::Globally { .. }
                    ) {
                        reach.future = reach.future.add(interval.end)?;
                        reach.past = reach.past.subtract(interval.start);
                    } else {
                        reach.future = reach.future.subtract(interval.start);
                        reach.past = reach.past.add(interval.end)?;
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
                    work = work.checked_add(2).ok_or(PreparationError::CountOverflow)?;
                    if work > limits.max_work {
                        return Err(PreparationError::WorkLimitExceeded {
                            work,
                            limit: limits.max_work,
                        }
                        .into());
                    }
                    let left_reach = child(left)?;
                    let right_reach = child(right)?;
                    reach = left_reach.max(right_reach);
                    if matches!(
                        node.kind,
                        DiscreteNodeKind::Until { .. } | DiscreteNodeKind::Release { .. }
                    ) {
                        reach.future = reach.future.add(interval.end)?;
                        reach.past = left_reach
                            .past
                            .max(right_reach.past.subtract(interval.start));
                    } else {
                        reach.past = reach.past.add(interval.end)?;
                        reach.future = left_reach
                            .future
                            .max(right_reach.future.subtract(interval.start));
                    }
                }
            }
            reaches.push(reach);
        }
        let root_reach = reaches
            .get(root)
            .copied()
            .ok_or(PreparationError::CountOverflow)?;
        let summary = PreparedPlanSummary {
            occurrence_count: node_count,
            atom_read_count: u64::try_from(read_order.len())
                .map_err(|_| PreparationError::CountOverflow)?,
            lookahead: root_reach.future,
            past_reach: root_reach.past,
            capabilities: PreparedCapabilities {
                future: nodes.iter().enumerate().any(|(index, node)| {
                    reachable[index]
                        && matches!(
                            node.kind,
                            DiscreteNodeKind::Future { .. }
                                | DiscreteNodeKind::Globally { .. }
                                | DiscreteNodeKind::Until { .. }
                                | DiscreteNodeKind::Release { .. }
                        )
                }),
                past: nodes.iter().enumerate().any(|(index, node)| {
                    reachable[index]
                        && matches!(
                            node.kind,
                            DiscreteNodeKind::Once { .. }
                                | DiscreteNodeKind::Historically { .. }
                                | DiscreteNodeKind::StrongPrevious { .. }
                                | DiscreteNodeKind::Since { .. }
                                | DiscreteNodeKind::Triggered { .. }
                        )
                }),
                lasso: cfg!(feature = "infinite-trace")
                    && graph.profile() == DiscreteProfile::InfiniteTraceV1,
            },
            scratch_bytes,
        };
        drop(reaches);
        drop(seen);
        drop(reachable);
        if !reservation.shrink_to(order_bytes) {
            return Err(PlanPreparationError::Invalid(
                PreparationError::StorageReservationTooSmall {
                    requested: order_bytes,
                    granted: reservation.bytes(),
                },
            ));
        }
        Ok(Self {
            graph,
            registry,
            summary,
            read_order,
            _storage: reservation,
        })
    }

    /// Returns the exact caller-validated borrowed graph.
    pub const fn graph(&self) -> DiscreteGraphView<'a> {
        self.graph
    }

    /// Returns preparation-time resource and reach requirements.
    pub const fn summary(&self) -> PreparedPlanSummary {
        self.summary
    }

    /// Returns graph-local atom slots in deterministic first-use order across
    /// the property root and every root supplied to [`Self::prepare_with_roots`].
    pub fn atom_read_order(&self) -> &[u64] {
        &self.read_order
    }

    /// Creates a cheap identity-bearing handle for sharing the immutable property.
    pub const fn property(&self) -> PreparedProperty<'_, 'a> {
        PreparedProperty {
            plan: self,
            key: PreparedPropertyKey {
                registry: self.registry,
                formula: self.graph.prepared_formula(),
                profile: self.graph.profile(),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct NodeReach {
    future: TemporalReach,
    past: TemporalReach,
}

impl NodeReach {
    const ZERO: Self = Self {
        future: TemporalReach::Finite(0),
        past: TemporalReach::Finite(0),
    };

    fn max(self, other: Self) -> Self {
        Self {
            future: self.future.max(other.future),
            past: self.past.max(other.past),
        }
    }
}

/// Identity key for a reusable prepared property.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PreparedPropertyKey {
    /// Host registry namespace.
    pub registry: ExecutionRegistryIdentity,
    /// Caller-owned formula identity.
    pub formula: PreparedFormulaIdentity,
    /// Profile under which the graph was admitted.
    pub profile: DiscreteProfile,
}

/// Immutable, copyable reference to a prepared property.
#[derive(Clone, Copy, Debug)]
pub struct PreparedProperty<'plan, 'graph> {
    plan: &'plan PreparedPlan<'graph>,
    key: PreparedPropertyKey,
}

impl<'plan, 'graph> PreparedProperty<'plan, 'graph> {
    /// Returns the registry-scoped property key.
    pub const fn key(self) -> PreparedPropertyKey {
        self.key
    }

    /// Returns the immutable plan shared by eligible bindings.
    pub const fn plan(self) -> &'plan PreparedPlan<'graph> {
        self.plan
    }

    /// Returns the caller-owned identity of the prepared formula.
    pub const fn formula_identity(self) -> PreparedFormulaIdentity {
        self.key.formula
    }

    /// Returns the admitted root row in the immutable graph.
    pub const fn root(self) -> u64 {
        self.plan.graph.root()
    }

    /// Returns the exact source subformula identity at this occurrence row.
    pub fn subformula(self, occurrence: u64) -> Option<PreparedSubformulaIdentity> {
        usize::try_from(occurrence)
            .ok()
            .and_then(|index| self.plan.graph.nodes().get(index))
            .map(|node| node.subformula)
    }
}

/// Fixed carried-state limits for one binding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutionLimits {
    /// Maximum live positions retained, independent of total consumed positions.
    pub max_carried_positions: u64,
    /// Maximum bytes reserved for the ring, its cells, and one temporary row.
    pub max_storage_bytes: u64,
}

/// Binding-specific stream extent, origin/cutoff, and initial activation.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExecutionStream {
    /// Caller assertion of the graph extent; it must match the admitted plan.
    pub extent: DiscreteExtent,
    /// First position this binding may append.
    pub origin: u64,
    /// Optional finite cutoff for this binding.
    pub cutoff: Option<u64>,
    /// Whether this binding is active at its origin.
    pub active: bool,
}

/// Opaque identity for a missing or conflicting owner completion.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct AtomCellIdentity(u64);

impl AtomCellIdentity {
    /// Creates an identity assigned by the observation owner.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Returns the opaque owner-assigned value.
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// One atom cell supplied by the owner for a single observation.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum AtomCell {
    /// Complete known Boolean value.
    Known(bool),
    /// Value is explicitly unavailable.
    Missing(AtomCellIdentity),
    /// More than one owner source gave conflicting values.
    Conflicting(AtomCellIdentity),
}

/// Stable binding-local key for one observed atom cell.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct AtomCellKey {
    /// Owner position at which the cell was observed.
    pub position: u64,
    /// Caller-owned identity of the shared atom read slot.
    pub slot: AtomSlotIdentity,
}

/// A host stop category with the host's original payload intact.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HostStop<P> {
    /// The host requested cancellation.
    Cancelled(P),
    /// A host work or storage reservation was refused.
    Storage(P),
    /// The observation is unavailable at this open boundary.
    Unavailable(P),
    /// The host atom reader failed.
    ReadFailure(P),
    /// A host-specific stop category not otherwise modeled here.
    HostSpecific(P),
}

/// Host operations required to advance one binding state.
pub trait ExecutionHost {
    /// Host-owned payload preserved by each stop category.
    type Payload;

    /// Polls cancellation before state mutation.
    fn poll_cancel(&mut self) -> Result<(), HostStop<Self::Payload>>;
    /// Charges work before the corresponding reads and state transition.
    fn charge_work(&mut self, units: u64) -> Result<(), HostStop<Self::Payload>>;
    /// Reserves bytes before state allocation.
    fn reserve_storage(
        &mut self,
        bytes: u64,
    ) -> Result<StorageReservation, HostStop<Self::Payload>>;
    /// Reports whether an open-trace position exists before any atom reads.
    fn position_available(&mut self, position: u64) -> Result<bool, HostStop<Self::Payload>>;
    /// Reads one graph-local atom slot at an owner position.
    fn read_atom(
        &mut self,
        position: u64,
        slot: AtomSlotIdentity,
    ) -> Result<AtomCell, HostStop<Self::Payload>>;
}

/// Failure to create or advance one execution state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExecutionError<P> {
    /// A binding tried to advance with a different prepared property.
    PropertyMismatch,
    /// The binding identity is not the one associated with this state.
    BindingMismatch,
    /// Position is before the admitted origin or does not strictly advance.
    PositionOrder,
    /// The finite state limit cannot retain the plan's required past history.
    CarryBoundTooSmall { required: u64, limit: u64 },
    /// The plan's unbounded past history cannot fit a finite state.
    UnboundedPastReach,
    /// A caller-supplied stream extent contradicts the admitted graph.
    StreamExtentMismatch,
    /// The binding origin or cutoff is outside the admitted graph extent.
    InvalidStreamWindow,
    /// The first position's activation contradicts the checked stream descriptor.
    ActivationMismatch,
    /// State size exceeds the caller's byte limit.
    StorageLimitTooSmall { bytes: u64, limit: u64 },
    /// The host returned less storage than the state reservation requested.
    StorageReservationTooSmall { requested: u64, granted: u64 },
    /// A size or usage counter overflowed.
    CountOverflow,
    /// An allocation failed after the host reservation succeeded.
    AllocationFailure { requested_bytes: u64 },
    /// The host stopped the operation with its original payload.
    Host(HostStop<P>),
    /// The lasso closure does not point to an earlier retained position.
    InvalidLoopClosure,
    /// The host already closed this finite stream.
    StreamFinished,
}

/// Metadata for one position retained in a binding's carry window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CarriedPosition {
    /// Monotone execution cursor, independent of canonical position on a lasso.
    pub cursor: u64,
    /// Owner position.
    pub position: u64,
    /// Whether the owner reported progress at this position.
    pub progressed: bool,
    /// Whether this edge contributes to the requested count.
    pub counted_edge: bool,
    /// Whether this binding is active at the carried position.
    pub active: bool,
    /// Whether this is the lasso-closing edge.
    #[cfg(feature = "infinite-trace")]
    pub closes_loop: bool,
    /// Earlier retained position targeted by the lasso-closing edge.
    #[cfg(feature = "infinite-trace")]
    pub loop_start: Option<u64>,
    /// Whether the position is a closed-trace synthetic false extension.
    pub synthetic_false: bool,
}

/// Result of advancing one binding state by one position.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdvanceResult {
    /// Owner cells were read and retained in this binding's carry window.
    Observed,
    /// Closed-trace post-end extension; no owner read was performed.
    SyntheticFalse,
    /// Open-trace boundary; no position or atom valuation was committed.
    OpenBoundary,
}

/// Cumulative work and peak state usage for a prepared execution.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ExecutionUsage {
    /// Successfully committed positions.
    pub positions: u64,
    /// Successfully read atom valuations.
    pub valuations: u64,
    /// Captures performed by this state (zero until a capture operation is used).
    pub captures: u64,
    /// Formula evaluation steps performed by this state.
    pub evaluation_steps: u64,
    /// State positions visited.
    pub visited_states: u64,
    /// Peak formula occurrence rows available to the property.
    pub peak_formula_nodes: u64,
    /// Peak state instances; one per binding.
    pub peak_instances: u64,
    /// Peak atom support.
    pub peak_support: u64,
    /// Peak retained history positions.
    pub peak_history: u64,
    /// Peak lineage entries (zero until lineage is used).
    pub peak_lineage: u64,
    /// Peak host request bytes reported by the caller.
    pub peak_request_bytes: u64,
    /// Peak result bytes reported by the caller.
    pub peak_result_bytes: u64,
    /// Peak member bytes reported by the caller.
    pub peak_member_bytes: u64,
}

/// Caller-reported non-position usage added to an execution snapshot.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ExecutionUsageDelta {
    /// Additional capture operations completed.
    pub captures: u64,
    /// Additional formula evaluation steps completed.
    pub evaluation_steps: u64,
    /// Additional visited states not counted by a position append.
    pub visited_states: u64,
    /// Lineage entries retained by the latest host operation.
    pub lineage_entries: u64,
    /// Bytes in the latest host request.
    pub request_bytes: u64,
    /// Bytes in the latest result.
    pub result_bytes: u64,
    /// Bytes in the latest member payload.
    pub member_bytes: u64,
}

/// Failure to add host-reported usage without overflowing its counters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsageError {
    /// A cumulative usage counter overflowed.
    CountOverflow,
}

/// State and ring storage for one binding or monitor.
#[derive(Debug)]
pub struct ExecutionState<'plan, 'graph> {
    property: PreparedProperty<'plan, 'graph>,
    stream: ExecutionStream,
    binding: ExecutionBindingIdentity,
    positions: Vec<Option<CarriedPosition>>,
    cells: Vec<Option<AtomCell>>,
    scratch: Vec<AtomCell>,
    start: usize,
    len: usize,
    slot_count: usize,
    _storage: Option<StorageReservation>,
    last_cursor: Option<u64>,
    last_position: Option<u64>,
    #[cfg(feature = "infinite-trace")]
    loop_closed: bool,
    usage: ExecutionUsage,
    transition: TransitionIdentity,
    closure: Option<ExecutionClosure>,
}

impl<'plan, 'graph> ExecutionState<'plan, 'graph> {
    /// Creates an isolated state after checking the required carry bound.
    pub fn new<H: ExecutionHost>(
        property: PreparedProperty<'plan, 'graph>,
        binding: ExecutionBindingIdentity,
        stream: ExecutionStream,
        limits: ExecutionLimits,
        host: &mut H,
    ) -> Result<Self, ExecutionError<H::Payload>> {
        Self::new_bounded(property, binding, stream, limits, host, true)
    }

    fn new_bounded<H: ExecutionHost>(
        property: PreparedProperty<'plan, 'graph>,
        binding: ExecutionBindingIdentity,
        stream: ExecutionStream,
        limits: ExecutionLimits,
        host: &mut H,
        inherited_funding: bool,
    ) -> Result<Self, ExecutionError<H::Payload>> {
        let graph_extent = property.plan.graph.extent();
        if stream.extent != graph_extent {
            return Err(ExecutionError::StreamExtentMismatch);
        }
        let graph_origin = match graph_extent {
            DiscreteExtent::Closed { .. } => 0,
            DiscreteExtent::Open { origin } => origin,
        };
        if stream.origin < graph_origin
            || stream.cutoff.is_some_and(|cutoff| cutoff < stream.origin)
            || matches!(graph_extent, DiscreteExtent::Closed { last } if stream.origin > last || stream.cutoff.is_some_and(|cutoff| cutoff > last))
        {
            return Err(ExecutionError::InvalidStreamWindow);
        }
        let required = property
            .plan
            .summary
            .past_reach
            .required_positions()
            .map_err(|error| match error {
                PreparationError::UnboundedPastReach => ExecutionError::UnboundedPastReach,
                _ => ExecutionError::CountOverflow,
            })?;
        if limits.max_carried_positions < required {
            return Err(ExecutionError::CarryBoundTooSmall {
                required,
                limit: limits.max_carried_positions,
            });
        }
        let capacity = usize::try_from(limits.max_carried_positions)
            .map_err(|_| ExecutionError::CountOverflow)?;
        let slot_count = property.plan.read_order.len();
        let cell_capacity = capacity
            .checked_mul(slot_count)
            .ok_or(ExecutionError::CountOverflow)?;
        let position_bytes = capacity
            .checked_mul(size_of::<Option<CarriedPosition>>())
            .ok_or(ExecutionError::CountOverflow)?;
        let cell_bytes = cell_capacity
            .checked_mul(size_of::<Option<AtomCell>>())
            .ok_or(ExecutionError::CountOverflow)?;
        let scratch_bytes = slot_count
            .checked_mul(size_of::<AtomCell>())
            .ok_or(ExecutionError::CountOverflow)?;
        let storage_bytes = position_bytes
            .checked_add(cell_bytes)
            .and_then(|bytes| bytes.checked_add(scratch_bytes))
            .ok_or(ExecutionError::CountOverflow)?;
        let storage_bytes_u64 =
            u64::try_from(storage_bytes).map_err(|_| ExecutionError::CountOverflow)?;
        if storage_bytes_u64 > limits.max_storage_bytes {
            return Err(ExecutionError::StorageLimitTooSmall {
                bytes: storage_bytes_u64,
                limit: limits.max_storage_bytes,
            });
        }
        host.poll_cancel().map_err(ExecutionError::Host)?;
        let storage = if inherited_funding {
            let state_work = u64::try_from(capacity)
                .ok()
                .and_then(|positions| {
                    u64::try_from(cell_capacity)
                        .ok()
                        .and_then(|cells| positions.checked_add(cells))
                })
                .and_then(|work| {
                    u64::try_from(slot_count)
                        .ok()
                        .and_then(|slots| work.checked_add(slots))
                })
                .ok_or(ExecutionError::CountOverflow)?;
            host.charge_work(state_work).map_err(ExecutionError::Host)?;
            let storage = host
                .reserve_storage(storage_bytes_u64)
                .map_err(ExecutionError::Host)?;
            if storage.bytes() < storage_bytes_u64 {
                return Err(ExecutionError::StorageReservationTooSmall {
                    requested: storage_bytes_u64,
                    granted: storage.bytes(),
                });
            }
            Some(storage)
        } else {
            None
        };
        let mut positions = Vec::new();
        if positions.try_reserve_exact(capacity).is_err() {
            return Err(ExecutionError::AllocationFailure {
                requested_bytes: u64::try_from(position_bytes)
                    .map_err(|_| ExecutionError::CountOverflow)?,
            });
        }
        positions.resize(capacity, None);
        let mut cells = Vec::new();
        if cells.try_reserve_exact(cell_capacity).is_err() {
            return Err(ExecutionError::AllocationFailure {
                requested_bytes: u64::try_from(cell_bytes)
                    .map_err(|_| ExecutionError::CountOverflow)?,
            });
        }
        cells.resize(cell_capacity, None);
        let mut scratch = Vec::new();
        if scratch.try_reserve_exact(slot_count).is_err() {
            return Err(ExecutionError::AllocationFailure {
                requested_bytes: u64::try_from(scratch_bytes)
                    .map_err(|_| ExecutionError::CountOverflow)?,
            });
        }
        Ok(Self {
            property,
            stream,
            binding,
            positions,
            cells,
            scratch,
            start: 0,
            len: 0,
            slot_count,
            _storage: storage,
            last_cursor: None,
            last_position: None,
            #[cfg(feature = "infinite-trace")]
            loop_closed: false,
            usage: ExecutionUsage {
                peak_formula_nodes: property.plan.summary.occurrence_count,
                peak_instances: 1,
                peak_support: property.plan.summary.atom_read_count,
                ..ExecutionUsage::default()
            },
            transition: TransitionIdentity::new().ok_or(ExecutionError::CountOverflow)?,
            closure: None,
        })
    }

    /// Returns this state's binding identity.
    pub const fn binding(&self) -> ExecutionBindingIdentity {
        self.binding
    }

    /// Returns the property key this state was created for.
    pub const fn property_key(&self) -> PreparedPropertyKey {
        self.property.key
    }

    /// Returns this binding's checked stream shape and activation.
    pub const fn stream(&self) -> ExecutionStream {
        self.stream
    }

    /// Returns cumulative and peak usage.
    pub const fn usage(&self) -> ExecutionUsage {
        self.usage
    }

    /// Adds exact host-reported capture, evaluator, and payload usage.
    pub fn record_usage(&mut self, delta: ExecutionUsageDelta) -> Result<(), UsageError> {
        let captures = self
            .usage
            .captures
            .checked_add(delta.captures)
            .ok_or(UsageError::CountOverflow)?;
        let evaluation_steps = self
            .usage
            .evaluation_steps
            .checked_add(delta.evaluation_steps)
            .ok_or(UsageError::CountOverflow)?;
        let visited_states = self
            .usage
            .visited_states
            .checked_add(delta.visited_states)
            .ok_or(UsageError::CountOverflow)?;
        let next_transition = self.transition.next().ok_or(UsageError::CountOverflow)?;
        self.usage.captures = captures;
        self.usage.evaluation_steps = evaluation_steps;
        self.usage.visited_states = visited_states;
        self.usage.peak_lineage = self.usage.peak_lineage.max(delta.lineage_entries);
        self.usage.peak_request_bytes = self.usage.peak_request_bytes.max(delta.request_bytes);
        self.usage.peak_result_bytes = self.usage.peak_result_bytes.max(delta.result_bytes);
        self.usage.peak_member_bytes = self.usage.peak_member_bytes.max(delta.member_bytes);
        self.transition.commit(next_transition);
        Ok(())
    }

    /// Returns the count of retained positions, independent of total input length.
    pub const fn carried_len(&self) -> usize {
        self.len
    }

    /// Returns carried metadata in oldest-to-newest order.
    pub fn carried_position(&self, offset: usize) -> Option<CarriedPosition> {
        if offset >= self.len || self.positions.is_empty() {
            return None;
        }
        let index = (self.start + offset) % self.positions.len();
        self.positions[index]
    }

    /// Returns a cell by deterministic read-order index, or semantic false after a closed end.
    pub fn cell_by_read_order(&self, position: u64, slot: u64) -> Option<AtomCell> {
        let slot = usize::try_from(slot).ok()?;
        if slot >= self.slot_count {
            return None;
        }
        for offset in 0..self.len {
            let index = (self.start + offset) % self.positions.len();
            let carried = self.positions[index]?;
            if carried.position == position {
                if carried.synthetic_false {
                    return Some(AtomCell::Known(false));
                }
                return self
                    .cells
                    .get(index * self.slot_count + slot)
                    .copied()
                    .flatten();
            }
        }
        None
    }

    /// Returns the exact key for a retained non-synthetic cell.
    pub fn cell_key_by_read_order(&self, position: u64, read_order: u64) -> Option<AtomCellKey> {
        let read_order = usize::try_from(read_order).ok()?;
        if read_order >= self.slot_count {
            return None;
        }
        let carried = (0..self.len)
            .filter_map(|offset| self.carried_position(offset))
            .find(|row| row.position == position)?;
        if carried.synthetic_false {
            return None;
        }
        let slot = usize::try_from(*self.property.plan.read_order.get(read_order)?).ok()?;
        let identity = self.property.plan.graph.atom_slots().get(slot)?.identity();
        Some(AtomCellKey {
            position,
            slot: identity,
        })
    }

    /// Advances one binding with a single new owner position.
    pub fn advance<H: ExecutionHost>(
        &mut self,
        property: PreparedProperty<'plan, 'graph>,
        input: AdvanceInput,
        host: &mut H,
    ) -> Result<AdvanceResult, ExecutionError<H::Payload>> {
        self.advance_inner(property, input, false, |_| Ok(()), host)
            .map(|(result, _)| result)
    }

    /// Advances one position and returns the undo for the committed visit.
    ///
    /// An open boundary has no committed visit and returns no handle.
    ///
    /// Implements: FR-043-AC-11
    pub fn advance_reversible<H: ExecutionHost>(
        &mut self,
        property: PreparedProperty<'plan, 'graph>,
        input: AdvanceInput,
        host: &mut H,
    ) -> Result<(AdvanceResult, Option<ExecutionUndo>), ExecutionError<H::Payload>> {
        self.advance_inner(property, input, true, |_| Ok(()), host)
    }

    // Check structural undo bounds and prepare displaced data before atom reads.
    fn advance_inner<H, E>(
        &mut self,
        property: PreparedProperty<'plan, 'graph>,
        input: AdvanceInput,
        reversible: bool,
        check_undo: impl FnOnce(usize) -> Result<(), E>,
        host: &mut H,
    ) -> Result<(AdvanceResult, Option<ExecutionUndo>), E>
    where
        H: ExecutionHost,
        E: From<ExecutionError<H::Payload>>,
    {
        if property.key != self.property.key || !std::ptr::eq(property.plan, self.property.plan) {
            return Err(ExecutionError::PropertyMismatch.into());
        }
        if self.closure.is_some() {
            return Err(ExecutionError::StreamFinished.into());
        }
        if self
            .last_cursor
            .is_some_and(|previous| input.cursor <= previous)
        {
            return Err(ExecutionError::PositionOrder.into());
        }
        #[cfg(feature = "infinite-trace")]
        if self.loop_closed {
            return Err(ExecutionError::InvalidLoopClosure.into());
        }
        #[cfg(feature = "infinite-trace")]
        let closes_loop = input.closes_loop;
        #[cfg(not(feature = "infinite-trace"))]
        let closes_loop = false;
        #[cfg(feature = "infinite-trace")]
        if (closes_loop
            && (property.plan.graph.profile() != DiscreteProfile::InfiniteTraceV1
                || input.loop_start != Some(input.position)))
            || (!closes_loop && input.loop_start.is_some())
        {
            return Err(ExecutionError::InvalidLoopClosure.into());
        }
        if !closes_loop
            && self
                .last_position
                .is_some_and(|previous| input.position <= previous)
        {
            return Err(ExecutionError::PositionOrder.into());
        }
        let extent = property.plan.graph.extent();
        if let DiscreteExtent::Open { origin } = extent {
            if input.position < origin || input.position < self.stream.origin {
                return Err(ExecutionError::PositionOrder.into());
            }
        }
        if input.position < self.stream.origin {
            return Err(ExecutionError::PositionOrder.into());
        }
        if matches!(extent, DiscreteExtent::Open { .. })
            && self
                .stream
                .cutoff
                .is_some_and(|cutoff| input.position > cutoff)
        {
            return Ok((AdvanceResult::OpenBoundary, None));
        }
        if !closes_loop
            && self.last_position.is_none()
            && input.position == self.stream.origin
            && input.active != self.stream.active
        {
            return Err(ExecutionError::ActivationMismatch.into());
        }
        host.poll_cancel().map_err(ExecutionError::Host)?;
        let synthetic_false = !closes_loop
            && matches!(extent, DiscreteExtent::Closed { last } if input.position > self.stream.cutoff.map_or(last, |cutoff| cutoff.min(last)));
        let index = if self.len < self.positions.len() {
            (self.start + self.len) % self.positions.len()
        } else {
            self.start
        };
        let positions = self
            .usage
            .positions
            .checked_add(1)
            .ok_or(ExecutionError::CountOverflow)?;
        let visited_states = self
            .usage
            .visited_states
            .checked_add(1)
            .ok_or(ExecutionError::CountOverflow)?;
        let valuations = if synthetic_false || closes_loop {
            self.usage.valuations
        } else {
            self.usage
                .valuations
                .checked_add(
                    u64::try_from(self.slot_count).map_err(|_| ExecutionError::CountOverflow)?,
                )
                .ok_or(ExecutionError::CountOverflow)?
        };
        let next_len = if self.len < self.positions.len() {
            self.len + 1
        } else {
            self.len
        };
        let peak_history = self
            .usage
            .peak_history
            .max(u64::try_from(next_len).map_err(|_| ExecutionError::CountOverflow)?);
        let next_transition = self
            .transition
            .next()
            .ok_or(ExecutionError::CountOverflow)?;
        if !reversible {
            let charge = if synthetic_false {
                1
            } else {
                u64::try_from(self.slot_count)
                    .ok()
                    .and_then(|slots| slots.checked_add(1))
                    .and_then(|work| {
                        if closes_loop {
                            u64::try_from(self.len)
                                .ok()
                                .and_then(|scan| work.checked_add(scan))
                        } else {
                            Some(work)
                        }
                    })
                    .ok_or(ExecutionError::CountOverflow)?
            };
            host.charge_work(charge).map_err(ExecutionError::Host)?;
        }
        #[cfg(feature = "infinite-trace")]
        let loop_source_index = if closes_loop {
            let source = (0..self.len)
                .map(|offset| (self.start + offset) % self.positions.len())
                .find(|index| {
                    self.positions[*index].is_some_and(|row| row.position == input.position)
                })
                .ok_or(ExecutionError::InvalidLoopClosure)?;
            if self.positions[source]
                .is_none_or(|row| row.synthetic_false || row.active != input.active)
            {
                return Err(ExecutionError::InvalidLoopClosure.into());
            }
            Some(source)
        } else {
            None
        };
        #[cfg(not(feature = "infinite-trace"))]
        let loop_source_index: Option<usize> = None;
        if !closes_loop
            && matches!(extent, DiscreteExtent::Open { .. })
            && !host
                .position_available(input.position)
                .map_err(ExecutionError::Host)?
        {
            return Ok((AdvanceResult::OpenBoundary, None));
        }
        let undo = if reversible {
            let displaced_cells = if self.positions[index].is_some() {
                self.slot_count
            } else {
                0
            };
            check_undo(displaced_cells)?;
            Some(self.append_undo::<H::Payload>(index, next_transition)?)
        } else {
            None
        };
        if closes_loop {
            let source = loop_source_index.ok_or(ExecutionError::InvalidLoopClosure)?;
            let start = source
                .checked_mul(self.slot_count)
                .ok_or(ExecutionError::CountOverflow)?;
            self.scratch.clear();
            for offset in 0..self.slot_count {
                self.scratch.push(
                    self.cells
                        .get(start + offset)
                        .copied()
                        .flatten()
                        .ok_or(ExecutionError::InvalidLoopClosure)?,
                );
            }
        } else if !synthetic_false {
            self.scratch.clear();
            for (offset, slot_index) in property.plan.read_order.iter().copied().enumerate() {
                let slot =
                    usize::try_from(slot_index).map_err(|_| ExecutionError::CountOverflow)?;
                let slot_identity = property
                    .plan
                    .graph
                    .atom_slots()
                    .get(slot)
                    .ok_or(ExecutionError::CountOverflow)?
                    .identity();
                let cell = host
                    .read_atom(input.position, slot_identity)
                    .map_err(ExecutionError::Host)?;
                if offset != self.scratch.len() {
                    return Err(ExecutionError::CountOverflow.into());
                }
                self.scratch.push(cell);
            }
        }
        if self.len < self.positions.len() {
            self.len += 1;
        } else {
            self.start = (self.start + 1) % self.positions.len();
        }
        self.positions[index] = Some(CarriedPosition {
            cursor: input.cursor,
            position: input.position,
            progressed: input.progressed,
            counted_edge: input.counted_edge,
            active: input.active,
            #[cfg(feature = "infinite-trace")]
            closes_loop,
            #[cfg(feature = "infinite-trace")]
            loop_start: if closes_loop {
                Some(input.position)
            } else {
                None
            },
            synthetic_false,
        });
        let cells_start = index * self.slot_count;
        for slot in 0..self.slot_count {
            self.cells[cells_start + slot] = if synthetic_false {
                None
            } else {
                Some(self.scratch[slot])
            };
        }
        self.last_cursor = Some(input.cursor);
        self.last_position = Some(input.position);
        #[cfg(feature = "infinite-trace")]
        {
            self.loop_closed = closes_loop;
        }
        self.usage.positions = positions;
        self.usage.visited_states = visited_states;
        self.usage.valuations = valuations;
        self.usage.peak_history = peak_history;
        self.transition.commit(next_transition);
        let result = if synthetic_false {
            AdvanceResult::SyntheticFalse
        } else {
            AdvanceResult::Observed
        };
        Ok((result, undo))
    }
}

/// One ordered owner input position.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdvanceInput {
    /// Monotone execution cursor for this binding.
    pub cursor: u64,
    /// Owner position.
    pub position: u64,
    /// Whether the position makes temporal progress.
    pub progressed: bool,
    /// Whether the edge contributes to a statistical count.
    pub counted_edge: bool,
    /// Whether the binding is active at this position.
    pub active: bool,
    /// Whether this edge closes a lasso.
    #[cfg(feature = "infinite-trace")]
    pub closes_loop: bool,
    /// Earlier retained position targeted by the lasso-closing edge.
    #[cfg(feature = "infinite-trace")]
    pub loop_start: Option<u64>,
}

#[path = "discrete/carry.rs"]
mod carry;
pub use carry::{
    ExecutionCarryHeader, ExecutionCarryInput, ExecutionRestoreError, ExecutionRestoreHost,
    EXECUTION_CARRY_V1,
};
#[path = "discrete/transaction.rs"]
mod transaction;
use transaction::TransitionIdentity;
pub use transaction::{
    ExecutionCloseError, ExecutionClosure, ExecutionEnd, ExecutionRollbackError, ExecutionUndo,
};

#[path = "discrete/evaluate.rs"]
mod evaluate;
pub use evaluate::{
    evaluate_all, evaluate_all_with_fairness, evaluate_at, evaluate_at_with_fairness,
    DiscreteEvaluation, DiscreteEvaluationBatch, DiscreteEvaluationError, DiscreteEvaluationLimits,
    DiscreteEvaluationPossibilities, DiscreteEvaluationReason, DiscreteEvaluationStop,
    DiscreteEvaluationStopLimit, DistanceMode,
};
