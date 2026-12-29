//! Prepared execution for wide, borrowed discrete formula graphs.

use std::mem::size_of;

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
    /// Scratch bytes used to produce the immutable summary.
    pub scratch_bytes: u64,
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
    /// The graph has no root row.
    EmptyGraph,
    /// Past history is unbounded and cannot fit a finite carry window.
    UnboundedPastReach,
}

impl From<DiscreteGraphError> for PreparationError {
    fn from(error: DiscreteGraphError) -> Self {
        Self::Graph(error)
    }
}

/// Immutable, borrowed graph preparation shared by multiple bindings.
#[derive(Debug)]
pub struct PreparedPlan<'a> {
    graph: DiscreteGraphView<'a>,
    registry: ExecutionRegistryIdentity,
    summary: PreparedPlanSummary,
    read_order: Vec<u64>,
}

impl<'a> PreparedPlan<'a> {
    /// Validates a graph and derives its reusable plan with host-provided limits.
    pub fn prepare(
        input: DiscreteGraphInput<'a>,
        registry: ExecutionRegistryIdentity,
        limits: PreparationLimits,
    ) -> Result<Self, PreparationError> {
        let graph = DiscreteGraphView::new(input, limits.graph)?;
        if graph.profile() == DiscreteProfile::InfiniteTraceV1 && !cfg!(feature = "infinite-trace")
        {
            return Err(PreparationError::InfiniteFeatureDisabled);
        }
        let nodes = graph.nodes();
        if nodes.is_empty() {
            return Err(PreparationError::EmptyGraph);
        }
        let node_count = u64::try_from(nodes.len()).map_err(|_| PreparationError::CountOverflow)?;
        let slot_count =
            u64::try_from(graph.atom_slots().len()).map_err(|_| PreparationError::CountOverflow)?;
        let node_size =
            u64::try_from(size_of::<NodeReach>()).map_err(|_| PreparationError::CountOverflow)?;
        let node_bytes = node_count
            .checked_mul(node_size)
            .ok_or(PreparationError::CountOverflow)?;
        let seen_bytes = slot_count;
        let order_bytes = slot_count
            .checked_mul(size_of::<u64>() as u64)
            .ok_or(PreparationError::CountOverflow)?;
        let scratch_bytes = node_bytes
            .checked_add(seen_bytes)
            .and_then(|bytes| bytes.checked_add(order_bytes))
            .ok_or(PreparationError::CountOverflow)?;
        if scratch_bytes > limits.max_plan_bytes {
            return Err(PreparationError::ScratchLimitExceeded {
                bytes: scratch_bytes,
                limit: limits.max_plan_bytes,
            });
        }
        let mut reaches = Vec::new();
        reaches.try_reserve_exact(nodes.len()).map_err(|_| {
            PreparationError::AllocationFailure {
                requested_bytes: node_bytes,
            }
        })?;
        let mut seen = Vec::new();
        seen.try_reserve_exact(graph.atom_slots().len())
            .map_err(|_| PreparationError::AllocationFailure {
                requested_bytes: seen_bytes,
            })?;
        seen.resize(graph.atom_slots().len(), false);
        let mut read_order = Vec::new();
        read_order
            .try_reserve_exact(graph.atom_slots().len())
            .map_err(|_| PreparationError::AllocationFailure {
                requested_bytes: order_bytes,
            })?;
        let mut work = 0_u64;
        for node in nodes {
            work = work.checked_add(1).ok_or(PreparationError::CountOverflow)?;
            if work > limits.max_work {
                return Err(PreparationError::WorkLimitExceeded {
                    work,
                    limit: limits.max_work,
                });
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
                    if !*was_seen {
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
                        });
                    }
                    reach = child(operand)?;
                    if matches!(node.kind, DiscreteNodeKind::StrongPrevious { .. }) {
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
                        });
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
                        });
                    }
                    reach = child(operand)?;
                    if matches!(
                        node.kind,
                        DiscreteNodeKind::Future { .. } | DiscreteNodeKind::Globally { .. }
                    ) {
                        reach.future = reach.future.add(interval.end)?;
                        reach.past = reach.past.add(interval.end)?;
                    } else {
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
                        });
                    }
                    reach = child(left)?.max(child(right)?);
                    if matches!(
                        node.kind,
                        DiscreteNodeKind::Until { .. } | DiscreteNodeKind::Release { .. }
                    ) {
                        reach.future = reach.future.add(interval.end)?;
                        reach.past = reach.past.add(interval.end)?;
                    } else {
                        reach.past = reach.past.add(interval.end)?;
                    }
                }
            }
            reaches.push(reach);
        }
        let root = usize::try_from(graph.root()).map_err(|_| PreparationError::CountOverflow)?;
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
            scratch_bytes,
        };
        Ok(Self {
            graph,
            registry,
            summary,
            read_order,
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

    /// Returns the graph-local atom-slot indices in deterministic first-use order.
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

/// One atom cell supplied by the owner for a single observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AtomCell {
    /// Complete known Boolean value.
    Known(bool),
    /// Value is explicitly unavailable.
    Missing,
    /// More than one owner source gave conflicting values.
    Conflicting,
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
    fn reserve_storage(&mut self, bytes: u64) -> Result<(), HostStop<Self::Payload>>;
    /// Releases the reservation made by `reserve_storage`.
    fn release_storage(&mut self, bytes: u64);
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
    /// State size exceeds the caller's byte limit.
    StorageLimitTooSmall { bytes: u64, limit: u64 },
    /// A size or usage counter overflowed.
    CountOverflow,
    /// An allocation failed after the host reservation succeeded.
    AllocationFailure { requested_bytes: u64 },
    /// The host stopped the operation with its original payload.
    Host(HostStop<P>),
}

/// Metadata for one position retained in a binding's carry window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CarriedPosition {
    /// Owner position.
    pub position: u64,
    /// Whether the owner reported progress at this position.
    pub progressed: bool,
    /// Whether this edge contributes to the requested count.
    pub counted_edge: bool,
    /// Whether this is the lasso-closing edge.
    pub closes_loop: bool,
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

/// State and ring storage for one binding or monitor.
#[derive(Debug)]
pub struct ExecutionState {
    property: PreparedPropertyKey,
    binding: ExecutionBindingIdentity,
    positions: Vec<Option<CarriedPosition>>,
    cells: Vec<Option<AtomCell>>,
    scratch: Vec<AtomCell>,
    start: usize,
    len: usize,
    slot_count: usize,
    storage_bytes: u64,
    last_position: Option<u64>,
    usage: ExecutionUsage,
}

impl ExecutionState {
    /// Creates an isolated state after checking the required carry bound.
    pub fn new<H: ExecutionHost>(
        property: PreparedProperty<'_, '_>,
        binding: ExecutionBindingIdentity,
        limits: ExecutionLimits,
        host: &mut H,
    ) -> Result<Self, ExecutionError<H::Payload>> {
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
        host.reserve_storage(storage_bytes_u64)
            .map_err(ExecutionError::Host)?;
        let mut positions = Vec::new();
        if positions.try_reserve_exact(capacity).is_err() {
            host.release_storage(storage_bytes_u64);
            return Err(ExecutionError::AllocationFailure {
                requested_bytes: u64::try_from(position_bytes)
                    .map_err(|_| ExecutionError::CountOverflow)?,
            });
        }
        positions.resize(capacity, None);
        let mut cells = Vec::new();
        if cells.try_reserve_exact(cell_capacity).is_err() {
            host.release_storage(storage_bytes_u64);
            return Err(ExecutionError::AllocationFailure {
                requested_bytes: u64::try_from(cell_bytes)
                    .map_err(|_| ExecutionError::CountOverflow)?,
            });
        }
        cells.resize(cell_capacity, None);
        let mut scratch = Vec::new();
        if scratch.try_reserve_exact(slot_count).is_err() {
            host.release_storage(storage_bytes_u64);
            return Err(ExecutionError::AllocationFailure {
                requested_bytes: u64::try_from(scratch_bytes)
                    .map_err(|_| ExecutionError::CountOverflow)?,
            });
        }
        scratch.resize(slot_count, AtomCell::Missing);
        Ok(Self {
            property: property.key,
            binding,
            positions,
            cells,
            scratch,
            start: 0,
            len: 0,
            slot_count,
            storage_bytes: storage_bytes_u64,
            last_position: None,
            usage: ExecutionUsage {
                peak_formula_nodes: property.plan.summary.occurrence_count,
                peak_instances: 1,
                peak_support: property.plan.summary.atom_read_count,
                ..ExecutionUsage::default()
            },
        })
    }

    /// Returns this state's binding identity.
    pub const fn binding(&self) -> ExecutionBindingIdentity {
        self.binding
    }

    /// Returns the property key this state was created for.
    pub const fn property_key(&self) -> PreparedPropertyKey {
        self.property
    }

    /// Returns cumulative and peak usage.
    pub const fn usage(&self) -> ExecutionUsage {
        self.usage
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

    /// Advances one binding with a single new owner position.
    pub fn advance<H: ExecutionHost>(
        &mut self,
        property: PreparedProperty<'_, '_>,
        input: AdvanceInput,
        host: &mut H,
    ) -> Result<AdvanceResult, ExecutionError<H::Payload>> {
        if property.key != self.property {
            return Err(ExecutionError::PropertyMismatch);
        }
        if self
            .last_position
            .is_some_and(|previous| input.position <= previous)
        {
            return Err(ExecutionError::PositionOrder);
        }
        let extent = property.plan.graph.extent();
        if let DiscreteExtent::Open { origin } = extent {
            if input.position < origin {
                return Err(ExecutionError::PositionOrder);
            }
        }
        host.poll_cancel().map_err(ExecutionError::Host)?;
        let synthetic_false =
            matches!(extent, DiscreteExtent::Closed { last } if input.position > last);
        let charge = if synthetic_false {
            1
        } else {
            u64::try_from(self.slot_count)
                .ok()
                .and_then(|slots| slots.checked_add(1))
                .ok_or(ExecutionError::CountOverflow)?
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
        let valuations = if synthetic_false {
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
        host.charge_work(charge).map_err(ExecutionError::Host)?;
        if !synthetic_false {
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
                self.scratch[offset] = host
                    .read_atom(input.position, slot_identity)
                    .map_err(ExecutionError::Host)?;
            }
        }
        let index = if self.len < self.positions.len() {
            let index = (self.start + self.len) % self.positions.len();
            self.len += 1;
            index
        } else {
            let index = self.start;
            self.start = (self.start + 1) % self.positions.len();
            index
        };
        self.positions[index] = Some(CarriedPosition {
            position: input.position,
            progressed: input.progressed,
            counted_edge: input.counted_edge,
            closes_loop: input.closes_loop,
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
        self.last_position = Some(input.position);
        self.usage.positions = positions;
        self.usage.visited_states = visited_states;
        self.usage.valuations = valuations;
        self.usage.peak_history = peak_history;
        Ok(if synthetic_false {
            AdvanceResult::SyntheticFalse
        } else {
            AdvanceResult::Observed
        })
    }

    /// Releases the one host reservation owned by this state.
    pub fn release<H: ExecutionHost>(self, host: &mut H) {
        host.release_storage(self.storage_bytes);
    }
}

/// One ordered owner input position.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdvanceInput {
    /// Owner position.
    pub position: u64,
    /// Whether the position makes temporal progress.
    pub progressed: bool,
    /// Whether the edge contributes to a statistical count.
    pub counted_edge: bool,
    /// Whether this edge closes a lasso.
    pub closes_loop: bool,
}
