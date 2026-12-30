//! Deterministic negation-normal-form compilation for prepared properties.

use tl_syntax::formula::discrete::{DiscreteInterval, DiscreteNodeKind};

use super::PreparedProperty;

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
    positive_root: u64,
    negative_root: u64,
    rows: Vec<TemporalFormulaRow>,
    acceptance: Vec<TemporalAcceptanceObligation>,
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
        Ok(Self {
            property: property.key(),
            positive_root: root[0],
            negative_root: root[1],
            rows,
            acceptance,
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
