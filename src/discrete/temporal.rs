//! Deterministic negation-normal-form compilation for prepared properties.

use std::hash::{Hash, Hasher};
use tl_syntax::formula::discrete::{DiscreteExtent, DiscreteInterval, DiscreteNodeKind};

use super::{AtomCell, ExecutionStream, PreparedProperty};
use crate::discrete::DistanceMode;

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

/// One unbounded existential-future acceptance obligation in source traversal order.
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
    read_order: Vec<u64>,
    positive_root: u64,
    negative_root: u64,
    rows: Vec<TemporalFormulaRow>,
    acceptance: Vec<TemporalAcceptanceObligation>,
    past_plans: Vec<TemporalPastPlan>,
}

/// Activation policy interpreted by the TL binding, independent of a model.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TemporalActivationMode {
    /// The formula starts once at the binding origin.
    Origin,
    /// The owner marks each observation that starts a fresh activation.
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

/// One complete TL-level observation for an initial or advance step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TemporalObservation<'a> {
    /// Owner position represented by this observation.
    pub position: u64,
    /// Whether this observation is a real progressed visit.
    pub progressed: bool,
    /// Whether the traversed edge contributes counted distance.
    pub counted_edge: bool,
    /// Whether this observation activates the binding.
    pub active: bool,
    /// Open, finite-close, or loop-close semantics at this observation.
    pub closure: TemporalClosure<'a>,
    /// Atom cells in the compiled program's original prepared read order.
    pub atoms: &'a [AtomCell],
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
    context: TemporalBindingContext,
    position: Option<u64>,
    age: u64,
    pending: Vec<TemporalTask>,
    resolutions: Vec<TemporalCellResolution>,
    past_memory: Vec<TemporalPastMemory>,
}

impl PartialEq for TemporalState {
    fn eq(&self, other: &Self) -> bool {
        self.property == other.property
            && self.context == other.context
            && self.age == other.age
            && self.pending == other.pending
            && self.resolutions == other.resolutions
            && self.past_memory == other.past_memory
    }
}

impl Eq for TemporalState {}

impl Hash for TemporalState {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.property.hash(state);
        self.context.hash(state);
        self.age.hash(state);
        self.pending.hash(state);
        self.resolutions.hash(state);
        self.past_memory.hash(state);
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
    /// Finite false-extension settlement needs synthetic progression support.
    FiniteClosureUnsupported,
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
    /// A validated program row or atom slot was unavailable.
    InvalidProgramRow,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct TemporalTask {
    row: u64,
    positive: bool,
    start: u64,
    end: Option<u64>,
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
        let mut owned_read_order = Vec::new();
        owned_read_order
            .try_reserve_exact(read_order.len())
            .map_err(|_| TemporalCompileError::Allocation)?;
        owned_read_order.extend_from_slice(read_order);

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
        let root = roots
            .get(root_index)
            .ok_or(TemporalCompileError::InvalidPreparedGraph)?;
        let acceptance = acceptance_obligations(&rows, root[0])?;
        let past_plans = past_plans(&rows, root[0])?;
        Ok(Self {
            property: property.key(),
            extent: graph.extent(),
            read_order: owned_read_order,
            positive_root: root[0],
            negative_root: root[1],
            rows,
            acceptance,
            past_plans,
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

    /// Returns generalized-Büchi obligations reachable from the positive root.
    pub fn acceptance_obligations(&self) -> &[TemporalAcceptanceObligation] {
        &self.acceptance
    }

    /// Starts a binding at its admitted origin and consumes its first observation.
    pub fn initial(
        &self,
        context: TemporalBindingContext,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        if context.stream.extent != self.extent {
            return Err(TemporalError::StreamExtentMismatch);
        }
        if !observation.progressed || observation.position != context.stream.origin {
            return Err(TemporalError::PositionOrder);
        }
        if context.activation == TemporalActivationMode::Origin
            && observation.active != context.stream.active
        {
            return Err(TemporalError::InvalidActivation);
        }
        self.validate_position(context, observation.position, observation.closure)?;
        if observation.atoms.len() != self.read_order.len() {
            return Err(TemporalError::AtomCountMismatch);
        }
        let root = self.positive_root;
        let mut pending = Vec::new();
        if observation.active {
            pending
                .try_reserve_exact(1)
                .map_err(|_| TemporalError::Allocation)?;
            pending.push(self.task(root, true)?);
        }
        let state = TemporalState {
            property: self.property,
            context,
            position: None,
            age: 0,
            pending,
            resolutions: Vec::new(),
            past_memory: self
                .past_plans
                .iter()
                .map(|plan| TemporalPastMemory {
                    row: plan.row,
                    samples: Vec::new(),
                })
                .collect(),
        };
        self.progress(state, observation, limits)
    }

    /// Advances one binding-local state by one semantic observation.
    pub fn advance(
        &self,
        state: &TemporalState,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        if state.property != self.property {
            return Err(TemporalError::PropertyMismatch);
        }
        if !observation.progressed {
            if observation.position != state.position.unwrap_or(state.context.stream.origin)
                || observation.active
                || !observation.atoms.is_empty()
                || !matches!(observation.closure, TemporalClosure::Open)
            {
                return Err(TemporalError::InvalidNonvisit);
            }
            let mut unchanged = Vec::new();
            unchanged
                .try_reserve_exact(1)
                .map_err(|_| TemporalError::Allocation)?;
            unchanged.push(TemporalTransition {
                state: state.clone(),
                marks: Vec::new(),
                loop_target: None,
            });
            return Ok(unchanged);
        }
        if observation.atoms.len() != self.read_order.len() {
            return Err(TemporalError::AtomCountMismatch);
        }
        let previous = state.position.ok_or(TemporalError::PositionOrder)?;
        if observation.position <= previous {
            return Err(TemporalError::PositionOrder);
        }
        if state.context.activation == TemporalActivationMode::Origin && observation.active {
            return Err(TemporalError::InvalidActivation);
        }
        self.validate_position(state.context, observation.position, observation.closure)?;
        let mut next = state.clone();
        if next.context.activation == TemporalActivationMode::Each && observation.active {
            push_task(&mut next.pending, self.task(self.positive_root, true)?)?;
        }
        self.progress(next, observation, limits)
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
            if target
                .position
                .is_none_or(|target_position| target_position >= position)
            {
                return Err(TemporalError::InvalidClosure);
            }
        }
        Ok(())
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
        })
    }

    fn progress(
        &self,
        state: TemporalState,
        observation: TemporalObservation<'_>,
        limits: TemporalLimits,
    ) -> Result<Vec<TemporalTransition>, TemporalError> {
        let loop_target = match observation.closure {
            TemporalClosure::Loop { target } => {
                if target.property != self.property || target.context != state.context {
                    return Err(TemporalError::LoopTargetMismatch);
                }
                Some(target.clone())
            }
            _ => None,
        };
        let delta = match state.context.distance {
            DistanceMode::Position => 1,
            DistanceMode::Counted => u64::from(observation.counted_edge),
        };
        let age = if state.position.is_none() {
            0
        } else {
            next_age(state.age, delta, &self.past_plans)?
        };
        let initial = ExpansionBranch {
            work: state.pending,
            next: Vec::new(),
            resolutions: Vec::new(),
            past_memory: state.past_memory,
            age,
        };
        let mut work = 0_u64;
        let mut complete = Vec::new();
        let mut stack = Vec::new();
        push_branch(&mut stack, initial, limits)?;
        stack = seed_past_memory(
            stack,
            &self.past_plans,
            &self.rows,
            &self.read_order,
            &observation,
            delta,
            limits,
            &mut work,
        )?;
        while let Some(mut branch) = stack.pop() {
            work = work.checked_add(1).ok_or(TemporalError::CountOverflow)?;
            if work > limits.max_work {
                return Err(TemporalError::WorkLimit);
            }
            let Some(task) = branch.work.pop() else {
                if complete.len()
                    >= usize::try_from(limits.max_states)
                        .map_err(|_| TemporalError::CountOverflow)?
                {
                    return Err(TemporalError::StateLimit);
                }
                complete
                    .try_reserve(1)
                    .map_err(|_| TemporalError::Allocation)?;
                let mut marks = branch_marks(&branch, self.acceptance_obligations())?;
                let total_marks = complete
                    .iter()
                    .try_fold(marks.len(), |total, transition: &TemporalTransition| {
                        total.checked_add(transition.marks.len())
                    })
                    .ok_or(TemporalError::CountOverflow)?;
                if u64::try_from(total_marks).map_err(|_| TemporalError::CountOverflow)?
                    > limits.max_marks
                {
                    return Err(TemporalError::MarkLimit);
                }
                let next_state = TemporalState {
                    property: self.property,
                    context: state.context,
                    position: Some(observation.position),
                    age,
                    pending: branch.next,
                    resolutions: branch.resolutions,
                    past_memory: branch.past_memory,
                };
                marks.sort_by_key(mark_order);
                complete.push(TemporalTransition {
                    state: next_state,
                    marks,
                    loop_target: loop_target.clone(),
                });
                continue;
            };
            self.expand_task(task, &observation, delta, limits, branch, &mut stack)?;
        }
        Ok(complete)
    }

    fn expand_task(
        &self,
        task: TemporalTask,
        observation: &TemporalObservation<'_>,
        delta: u64,
        limits: TemporalLimits,
        mut branch: ExpansionBranch,
        stack: &mut Vec<ExpansionBranch>,
    ) -> Result<(), TemporalError> {
        let row_index = usize::try_from(task.row).map_err(|_| TemporalError::CountOverflow)?;
        let row = self
            .rows
            .get(row_index)
            .ok_or(TemporalError::InvalidProgramRow)?;
        let child_task = |row: u64, positive: bool| self.task(row, positive);
        match row.kind {
            TemporalFormulaKind::False | TemporalFormulaKind::True => {
                let value = matches!(row.kind, TemporalFormulaKind::True) == task.positive;
                if value {
                    push_branch(stack, branch, limits)?;
                }
                Ok(())
            }
            TemporalFormulaKind::Literal { slot, positive } => {
                let read_index = self
                    .read_order
                    .iter()
                    .position(|candidate| *candidate == slot)
                    .ok_or(TemporalError::InvalidProgramRow)?;
                let cell = *observation
                    .atoms
                    .get(read_index)
                    .ok_or(TemporalError::AtomCountMismatch)?;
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
                        if let Some(existing) = branch.resolutions.iter().find(|resolution| {
                            resolution.slot == slot && resolution.identity == identity.value()
                        }) {
                            if existing.value == wanted {
                                push_branch(stack, branch, limits)?;
                            }
                            return Ok(());
                        }
                        for value in [false, true] {
                            if value != wanted {
                                continue;
                            }
                            let mut alternative = branch.clone();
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
                    let mut right_branch = branch.clone();
                    push_task(&mut right_branch.work, child_task(right, false)?)?;
                    push_branch(stack, right_branch, limits)?;
                    push_task(&mut branch.work, child_task(left, false)?)?;
                    push_branch(stack, branch, limits)?;
                }
                Ok(())
            }
            TemporalFormulaKind::Or { left, right } => {
                if task.positive {
                    let mut right_branch = branch.clone();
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
                let continuation = temporal_continuation(task, delta);
                let can_continue = temporal_has_next(task, delta);
                if can_continue && matches!(observation.closure, TemporalClosure::Finite) {
                    return Err(TemporalError::FiniteClosureUnsupported);
                }
                if existential {
                    if can_continue {
                        let mut continuing = branch.clone();
                        push_task(&mut continuing.next, continuation)?;
                        push_branch(stack, continuing, limits)?;
                    }
                    if task.start == 0 {
                        let mut witness = branch.clone();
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
            TemporalFormulaKind::Until { left, right, .. } if task.positive => {
                self.expand_until(task, left, right, observation, delta, limits, branch, stack)
            }
            TemporalFormulaKind::Until { left, right, .. } => {
                self.expand_release(task, left, right, observation, delta, limits, branch, stack)
            }
            TemporalFormulaKind::Release { left, right, .. } if task.positive => {
                self.expand_release(task, left, right, observation, delta, limits, branch, stack)
            }
            TemporalFormulaKind::Release { left, right, .. } => {
                self.expand_until(task, left, right, observation, delta, limits, branch, stack)
            }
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
                let plan = self
                    .past_plans
                    .iter()
                    .find(|plan| plan.row == task.row)
                    .ok_or(TemporalError::PastProgressionUnavailable)?;
                if evaluate_past(plan, memory, task.positive, branch.age) {
                    push_branch(stack, branch, limits)?;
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
        observation: &TemporalObservation<'_>,
        delta: u64,
        limits: TemporalLimits,
        mut branch: ExpansionBranch,
        stack: &mut Vec<ExpansionBranch>,
    ) -> Result<(), TemporalError> {
        if task.start == 0 {
            let mut witness = branch.clone();
            push_task(&mut witness.work, self.task(right, task.positive)?)?;
            let continuation = temporal_continuation(task, delta);
            if temporal_has_next(task, delta) {
                if !matches!(observation.closure, TemporalClosure::Finite) {
                    push_task(&mut branch.work, self.task(left, task.positive)?)?;
                    push_task(&mut branch.next, continuation)?;
                    push_branch(stack, branch, limits)?;
                }
            }
            push_branch(stack, witness, limits)?;
            return Ok(());
        }
        let continuation = temporal_continuation(task, delta);
        let can_continue = temporal_has_next(task, delta);
        if can_continue && matches!(observation.closure, TemporalClosure::Finite) {
            return Err(TemporalError::FiniteClosureUnsupported);
        }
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
        observation: &TemporalObservation<'_>,
        delta: u64,
        limits: TemporalLimits,
        mut branch: ExpansionBranch,
        stack: &mut Vec<ExpansionBranch>,
    ) -> Result<(), TemporalError> {
        if task.start == 0 {
            push_task(&mut branch.work, self.task(right, task.positive)?)?;
            let continuation = temporal_continuation(task, delta);
            let can_continue = temporal_has_next(task, delta);
            if can_continue && matches!(observation.closure, TemporalClosure::Finite) {
                return Err(TemporalError::FiniteClosureUnsupported);
            }
            if can_continue {
                let mut left_branch = branch.clone();
                push_task(&mut left_branch.work, self.task(left, task.positive)?)?;
                push_task(&mut branch.next, continuation)?;
                push_branch(stack, branch, limits)?;
                push_branch(stack, left_branch, limits)?;
                return Ok(());
            }
            push_task(&mut branch.work, self.task(left, task.positive)?)?;
            push_branch(stack, branch, limits)?;
            return Ok(());
        }

        let continuation = temporal_continuation(task, delta);
        let can_continue = temporal_has_next(task, delta);
        if can_continue && matches!(observation.closure, TemporalClosure::Finite) {
            return Err(TemporalError::FiniteClosureUnsupported);
        }
        if can_continue {
            let mut continuation_branch = branch.clone();
            push_task(&mut continuation_branch.next, continuation)?;
            push_branch(stack, continuation_branch, limits)?;
        }
        push_task(&mut branch.work, self.task(left, !task.positive)?)?;
        push_branch(stack, branch, limits)?;
        Ok(())
    }
}

#[derive(Clone, Debug)]
struct ExpansionBranch {
    work: Vec<TemporalTask>,
    next: Vec<TemporalTask>,
    resolutions: Vec<TemporalCellResolution>,
    past_memory: Vec<TemporalPastMemory>,
    age: u64,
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
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct TemporalPastSample {
    distance: u64,
    left: bool,
    right: bool,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct TemporalPastMemory {
    row: u64,
    samples: Vec<TemporalPastSample>,
}

fn seed_past_memory(
    mut branches: Vec<ExpansionBranch>,
    plans: &[TemporalPastPlan],
    rows: &[TemporalFormulaRow],
    read_order: &[u64],
    observation: &TemporalObservation<'_>,
    delta: u64,
    limits: TemporalLimits,
    work: &mut u64,
) -> Result<Vec<ExpansionBranch>, TemporalError> {
    for plan in plans {
        let mut updated = Vec::new();
        for branch in branches {
            *work = work.checked_add(1).ok_or(TemporalError::CountOverflow)?;
            if *work > limits.max_work {
                return Err(TemporalError::WorkLimit);
            }
            let left_branches = resolve_formula(
                branch,
                plan.left,
                plans,
                rows,
                read_order,
                observation,
                limits,
                0,
            )?;
            for (left_branch, left_value) in left_branches {
                let right_branches = if let Some(right) = plan.right {
                    resolve_formula(
                        left_branch,
                        right,
                        plans,
                        rows,
                        read_order,
                        observation,
                        limits,
                        0,
                    )?
                } else {
                    let mut only = Vec::new();
                    only.try_reserve_exact(1)
                        .map_err(|_| TemporalError::Allocation)?;
                    only.push((left_branch, left_value));
                    only
                };
                for (mut branch, right_value) in right_branches {
                    let right_value = plan.right.map_or(left_value, |_| right_value);
                    let memory = branch
                        .past_memory
                        .iter_mut()
                        .find(|memory| memory.row == plan.row)
                        .ok_or(TemporalError::InvalidProgramRow)?;
                    for sample in &mut memory.samples {
                        sample.distance = sample
                            .distance
                            .checked_add(delta)
                            .ok_or(TemporalError::CountOverflow)?;
                    }
                    memory.samples.retain(|sample| {
                        plan.interval.end.is_none_or(|end| sample.distance <= end)
                    });
                    memory
                        .samples
                        .try_reserve(1)
                        .map_err(|_| TemporalError::Allocation)?;
                    memory.samples.insert(
                        0,
                        TemporalPastSample {
                            distance: 0,
                            left: left_value,
                            right: right_value,
                        },
                    );
                    if memory.samples.len()
                        > usize::try_from(limits.max_past_positions)
                            .map_err(|_| TemporalError::CountOverflow)?
                    {
                        return Err(TemporalError::PastMemoryLimit);
                    }
                    if updated.len()
                        >= usize::try_from(limits.max_states)
                            .map_err(|_| TemporalError::CountOverflow)?
                    {
                        return Err(TemporalError::StateLimit);
                    }
                    updated
                        .try_reserve(1)
                        .map_err(|_| TemporalError::Allocation)?;
                    updated.push(branch);
                }
            }
        }
        branches = updated;
    }
    Ok(branches)
}

fn resolve_formula(
    branch: ExpansionBranch,
    row_id: u64,
    plans: &[TemporalPastPlan],
    rows: &[TemporalFormulaRow],
    read_order: &[u64],
    observation: &TemporalObservation<'_>,
    limits: TemporalLimits,
    depth: u32,
) -> Result<Vec<(ExpansionBranch, bool)>, TemporalError> {
    if depth > crate::MAX_RECURSION_DEPTH {
        return Err(TemporalError::WorkLimit);
    }
    let row_index = usize::try_from(row_id).map_err(|_| TemporalError::CountOverflow)?;
    let row = rows
        .get(row_index)
        .ok_or(TemporalError::InvalidProgramRow)?;
    match row.kind {
        TemporalFormulaKind::True => Ok(vec![(branch, true)]),
        TemporalFormulaKind::False => Ok(vec![(branch, false)]),
        TemporalFormulaKind::Literal { slot, positive } => {
            let read_index = read_order
                .iter()
                .position(|candidate| *candidate == slot)
                .ok_or(TemporalError::InvalidProgramRow)?;
            let cell = *observation
                .atoms
                .get(read_index)
                .ok_or(TemporalError::AtomCountMismatch)?;
            match cell {
                AtomCell::Known(value) => Ok(vec![(branch, value == positive)]),
                AtomCell::Missing(identity) | AtomCell::Conflicting(identity) => {
                    if let Some(resolution) = branch.resolutions.iter().find(|resolution| {
                        resolution.slot == slot && resolution.identity == identity.value()
                    }) {
                        let value = resolution.value == positive;
                        return Ok(vec![(branch, value)]);
                    }
                    let missing = matches!(cell, AtomCell::Missing(_));
                    let mut values = Vec::new();
                    values
                        .try_reserve_exact(2)
                        .map_err(|_| TemporalError::Allocation)?;
                    for value in [false, true] {
                        let mut alternative = branch.clone();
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
                            return Err(TemporalError::StateLimit);
                        }
                        values.push((alternative, value == positive));
                    }
                    Ok(values)
                }
            }
        }
        TemporalFormulaKind::And { left, right } => {
            let left_values = resolve_formula(
                branch,
                left,
                plans,
                rows,
                read_order,
                observation,
                limits,
                depth + 1,
            )?;
            let mut result = Vec::new();
            for (branch, left_value) in left_values {
                if !left_value {
                    result
                        .try_reserve(1)
                        .map_err(|_| TemporalError::Allocation)?;
                    result.push((branch, false));
                } else {
                    let right_values = resolve_formula(
                        branch,
                        right,
                        plans,
                        rows,
                        read_order,
                        observation,
                        limits,
                        depth + 1,
                    )?;
                    result
                        .try_reserve(right_values.len())
                        .map_err(|_| TemporalError::Allocation)?;
                    result.extend(right_values);
                }
            }
            Ok(result)
        }
        TemporalFormulaKind::Or { left, right } => {
            let left_values = resolve_formula(
                branch,
                left,
                plans,
                rows,
                read_order,
                observation,
                limits,
                depth + 1,
            )?;
            let mut result = Vec::new();
            for (branch, left_value) in left_values {
                if left_value {
                    result
                        .try_reserve(1)
                        .map_err(|_| TemporalError::Allocation)?;
                    result.push((branch, true));
                } else {
                    let right_values = resolve_formula(
                        branch,
                        right,
                        plans,
                        rows,
                        read_order,
                        observation,
                        limits,
                        depth + 1,
                    )?;
                    result
                        .try_reserve(right_values.len())
                        .map_err(|_| TemporalError::Allocation)?;
                    result.extend(right_values);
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
            let value = evaluate_past(plan, memory, true, branch.age);
            let mut result = Vec::new();
            result
                .try_reserve_exact(1)
                .map_err(|_| TemporalError::Allocation)?;
            result.push((branch, value));
            Ok(result)
        }
        _ => Err(TemporalError::PastProgressionUnavailable),
    }
}

fn evaluate_past(
    plan: &TemporalPastPlan,
    memory: &TemporalPastMemory,
    positive: bool,
    age: u64,
) -> bool {
    let in_interval = |sample: &&TemporalPastSample| {
        sample.distance >= plan.interval.start
            && plan.interval.end.is_none_or(|end| sample.distance <= end)
    };
    match plan.kind {
        TemporalPastKind::Once => {
            let witnessed = memory
                .samples
                .iter()
                .filter(in_interval)
                .any(|sample| sample.right);
            if positive {
                witnessed
            } else {
                !witnessed
            }
        }
        TemporalPastKind::Historically => {
            let pre_origin_offset = plan.interval.end.is_none_or(|end| end > age);
            let held = !pre_origin_offset
                && memory
                    .samples
                    .iter()
                    .filter(in_interval)
                    .all(|sample| sample.right);
            if positive {
                held
            } else {
                !held
            }
        }
        TemporalPastKind::StrongPrevious => {
            let previous = memory
                .samples
                .iter()
                .filter(|sample| sample.distance == 1)
                .any(|sample| sample.right);
            if positive {
                previous
            } else {
                !previous
            }
        }
        TemporalPastKind::WeakPrevious => {
            let previous_samples = memory.samples.iter().filter(|sample| sample.distance == 1);
            let mut found = false;
            let mut previous = false;
            for sample in previous_samples {
                found = true;
                previous |= sample.right;
            }
            if positive {
                !found || previous
            } else {
                found && !previous
            }
        }
        TemporalPastKind::Since => {
            let since = since_value(memory, plan.interval, false, false);
            if positive {
                since
            } else {
                !since
            }
        }
        TemporalPastKind::Triggered => {
            let triggered = !since_value(memory, plan.interval, true, true);
            if positive {
                triggered
            } else {
                !triggered
            }
        }
    }
}

fn since_value(
    memory: &TemporalPastMemory,
    interval: DiscreteInterval,
    negate_left: bool,
    negate_right: bool,
) -> bool {
    for (candidate_index, candidate) in memory.samples.iter().enumerate() {
        if candidate.distance < interval.start
            || interval.end.is_some_and(|end| candidate.distance > end)
            || (candidate.right == negate_right)
        {
            continue;
        }
        let guard_holds = memory.samples[..candidate_index]
            .iter()
            .filter(|sample| {
                sample.distance >= interval.start && sample.distance <= candidate.distance
            })
            .all(|sample| sample.left != negate_left);
        if guard_holds {
            return true;
        }
    }
    false
}

fn push_branch(
    stack: &mut Vec<ExpansionBranch>,
    branch: ExpansionBranch,
    limits: TemporalLimits,
) -> Result<(), TemporalError> {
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

fn temporal_continuation(task: TemporalTask, delta: u64) -> TemporalTask {
    TemporalTask {
        start: task.start.saturating_sub(delta),
        end: task.end.map(|end| end.saturating_sub(delta)),
        ..task
    }
}

fn temporal_has_next(task: TemporalTask, delta: u64) -> bool {
    task.end.is_none_or(|end| end >= delta)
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
            .any(|task| task.row == obligation.formula_row);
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
                if interval.end.is_none() {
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
                if interval.end.is_none() {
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
        });
    }
    Ok(plans)
}
