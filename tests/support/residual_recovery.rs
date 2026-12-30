//! Sparse bounded-future recovery corpus for the Apache residual authority.

use super::*;
use tl_mltl::{AtomCellKey, DiscreteEvaluation, DiscreteEvaluationBatch, DiscreteEvaluationError};

const POSITIONS: [u64; 12] = [0, 2, 3, 7, 8, 12, 13, 21, 22, 24, 31, 40];
const QUARTILES: [usize; 3] = [3, 6, 9];
const WINDOW_START: usize = 2;
const WINDOW_END: usize = 8;
const SUPPORT_LEN: usize = WINDOW_END - WINDOW_START + 1;
const EVALUATION_LIMITS: DiscreteEvaluationLimits = DiscreteEvaluationLimits {
    max_diagnostic_polls: 4,
    max_work: 1_000,
    max_completions: 16,
    max_scratch_bytes: 100_000,
};

type Residual<'plan, 'graph> = ResidualExecution<'plan, 'graph, &'static str>;

struct Word {
    name: &'static str,
    cells: [(usize, AtomCell); 3],
    possibilities: DiscreteEvaluationPossibilities,
    reason: Option<DiscreteEvaluationReason>,
    witness_ordinal: Option<usize>,
}

const CORPUS: [Word; 3] = [
    Word {
        name: "false window with outside unknowns",
        cells: [
            (0, AtomCell::Missing(AtomCellIdentity::new(80))),
            (10, AtomCell::Conflicting(AtomCellIdentity::new(81))),
            (11, AtomCell::Known(false)),
        ],
        possibilities: DiscreteEvaluationPossibilities::False,
        reason: None,
        witness_ordinal: None,
    },
    Word {
        name: "late true after missing",
        cells: [
            (3, AtomCell::Missing(AtomCellIdentity::new(82))),
            (7, AtomCell::Known(true)),
            (10, AtomCell::Conflicting(AtomCellIdentity::new(83))),
        ],
        possibilities: DiscreteEvaluationPossibilities::True,
        reason: Some(DiscreteEvaluationReason::MissingCell),
        witness_ordinal: Some(7),
    },
    Word {
        name: "conflicting then missing",
        cells: [
            (2, AtomCell::Conflicting(AtomCellIdentity::new(84))),
            (8, AtomCell::Missing(AtomCellIdentity::new(85))),
            (11, AtomCell::Known(false)),
        ],
        possibilities: DiscreteEvaluationPossibilities::Both,
        reason: Some(DiscreteEvaluationReason::ConflictingCell),
        witness_ordinal: None,
    },
];

#[derive(Clone, Copy)]
struct Owner<'plan, 'graph> {
    property: PreparedProperty<'plan, 'graph>,
    program: ResidualProgram<'plan, 'graph>,
    binding: ExecutionBindingIdentity,
    stream: ExecutionStream,
    detail: ResidualDetail,
}

impl<'plan, 'graph> Owner<'plan, 'graph> {
    const ACTIVATION: &'static str = "sparse bounded-future recovery";
    fn retention(self) -> ResidualLimits {
        ResidualLimits {
            detail: self.detail,
            max_evidence_keys: if self.detail == ResidualDetail::OutcomeOnly {
                0
            } else {
                SUPPORT_LEN as u64
            },
            max_undo_bytes: 4096,
        }
    }

    fn start(self, host: &mut TestHost) -> Residual<'plan, 'graph> {
        self.program
            .start(
                self.binding,
                self.stream,
                execution_limits(1),
                Self::ACTIVATION,
                self.retention(),
                host,
            )
            .unwrap()
    }

    fn restore(self, fixture: &FixtureResidual) -> (Residual<'plan, 'graph>, TestHost) {
        let mut host = TestHost {
            residual_context: Some((
                self.property.key(),
                self.binding,
                self.stream,
                Self::ACTIVATION,
            )),
            saved_residual: Some(fixture.clone()),
            ..TestHost::default()
        };
        let restored = self
            .program
            .restore(
                ResidualRestoreRequest {
                    binding: self.binding,
                    stream: self.stream,
                    execution_limits: execution_limits(1),
                    activation: Self::ACTIVATION,
                    limits: self.retention(),
                    checkpoint: residual_input(fixture),
                },
                &mut host,
            )
            .unwrap();
        assert_eq!(host.authentications, 1);
        assert_eq!(atom_callbacks(&host), (0, 0));
        assert_eq!(residual_data(&restored), *fixture);
        (restored, host)
    }
}

#[doc = "Trace: TC-213, FR-043-AC-14, FR-044-AC-14"]
#[test]
fn sparse_bounded_future_recovers_at_checkpoint_quartiles() {
    let nodes = [
        one_atom_nodes()[0],
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1002),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: WINDOW_START as u64,
                    end: Some(WINDOW_END as u64),
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.online-prefix/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(18), limits());
    let property = plan.property();
    let owner = Owner {
        property,
        program: property.residual_program().unwrap(),
        binding: ExecutionBindingIdentity::new(6),
        stream: execution_stream(property),
        detail: ResidualDetail::default(),
    };
    let closure = closure_at(POSITIONS[POSITIONS.len() - 1]);
    for word in CORPUS {
        let mut cells = [AtomCell::Known(false); POSITIONS.len()];
        for (ordinal, cell) in word.cells {
            cells[ordinal] = cell;
        }
        let direct = retained_word(owner, &cells, closure);
        assert_eq!(direct.completed.len(), 1, "{}", word.name);
        let key = |position| AtomCellKey {
            position,
            slot: slots[0].identity(),
        };
        let witness = word.witness_ordinal.map(|ordinal| POSITIONS[ordinal]);
        assert_eq!(
            direct.completed[0],
            DiscreteEvaluation {
                cursor: 0,
                position: 0,
                active: true,
                possibilities: word.possibilities,
                reason: word.reason,
                support: POSITIONS[WINDOW_START..=WINDOW_END]
                    .iter()
                    .copied()
                    .map(key)
                    .collect(),
                decisive_atom: witness.map(key),
                decisive_position: witness,
            },
            "{}",
            word.name
        );

        for detail in [ResidualDetail::OutcomeOnly, ResidualDetail::OrderedSupport] {
            let owner = Owner { detail, ..owner };
            let mut expected = direct.clone();
            if detail == ResidualDetail::OutcomeOnly {
                expected.completed[0].support.clear();
            }
            let mut uninterrupted = None;
            for split in std::iter::once(None).chain(QUARTILES.map(Some)) {
                let mut host = TestHost::default();
                let mut residual = owner.start(&mut host);
                let skip = if let Some(split) = split {
                    advance(&mut residual, &mut host, &cells, 0..split);
                    assert_eq!(residual.execution().usage().positions, split as u64);
                    assert_eq!(residual.execution().carried_len(), 1);
                    assert_eq!(
                        residual.execution().carried_position(0).unwrap().position,
                        POSITIONS[split - 1]
                    );
                    (residual, host) = owner.restore(&residual_data(&residual));
                    split
                } else {
                    0
                };
                advance(&mut residual, &mut host, &cells, skip..POSITIONS.len());
                let observed = (POSITIONS.len() - skip) as u64;
                assert_eq!(atom_callbacks(&host), (observed, observed));
                assert_eq!(
                    residual.execution().usage().positions,
                    POSITIONS.len() as u64
                );
                assert_eq!(residual.execution().carried_len(), 1);
                assert_eq!(
                    tl_mltl::evaluate_at(
                        property,
                        residual.execution(),
                        0,
                        DistanceMode::Position,
                        EVALUATION_LIMITS,
                        &mut host
                    ),
                    Err(DiscreteEvaluationError::AnchorNotRetained {
                        index: 0,
                        cursor: 0
                    })
                );
                let prefix = residual_data(&residual);
                if let Some(expected) = &uninterrupted {
                    assert_eq!(&prefix, expected, "{} at {split:?}", word.name);
                } else {
                    uninterrupted = Some(prefix.clone());
                }
                assert_eq!(prefix.2, expected.completed[0].support);
                check_close_and_rollback(&mut residual, &mut host, &expected, closure, &prefix);
                let (closed, undo) = residual
                    .close(closure, EVALUATION_LIMITS, &mut host)
                    .unwrap();
                assert_eq!(closed.detail, detail);
                assert_eq!(closed.completed, expected.completed);
                drop(undo.unwrap());
                assert_eq!(atom_callbacks(&host), (observed, observed));

                let closed_checkpoint = residual_data(&residual);
                let (restored, mut closed_host) = owner.restore(&closed_checkpoint);
                assert_eq!(restored.execution().closure(), Some(closure));
                assert_eq!(
                    restored
                        .settle_closed(EVALUATION_LIMITS, &mut closed_host)
                        .unwrap()
                        .completed,
                    expected.completed
                );
                assert_eq!(residual_data(&restored), closed_checkpoint);
                assert_eq!(atom_callbacks(&closed_host), (0, 0));
            }
        }
    }
}

fn advance(
    residual: &mut Residual<'_, '_>,
    host: &mut TestHost,
    cells: &[AtomCell; POSITIONS.len()],
    ordinals: std::ops::Range<usize>,
) {
    for ordinal in ordinals {
        host.cell = Some(cells[ordinal]);
        let (result, undo) = residual
            .advance(transition_input(POSITIONS[ordinal]), host)
            .unwrap();
        assert_eq!(result, AdvanceResult::Observed);
        drop(undo.unwrap());
    }
}

fn retained_word(
    owner: Owner<'_, '_>,
    cells: &[AtomCell; POSITIONS.len()],
    closure: ExecutionClosure,
) -> DiscreteEvaluationBatch<u32> {
    let mut host = TestHost::default();
    let mut retained = ExecutionState::new(
        owner.property,
        owner.binding,
        owner.stream,
        execution_limits(POSITIONS.len() as u64),
        &mut host,
    )
    .unwrap();
    for (position, cell) in POSITIONS.into_iter().zip(cells.iter().copied()) {
        host.cell = Some(cell);
        assert_eq!(
            retained
                .advance(owner.property, transition_input(position), &mut host)
                .unwrap(),
            AdvanceResult::Observed
        );
    }
    drop(retained.close(owner.property, closure, &mut host).unwrap());
    let callbacks = atom_callbacks(&host);
    let result = tl_mltl::evaluate_at(
        owner.property,
        &retained,
        0,
        DistanceMode::Position,
        EVALUATION_LIMITS,
        &mut host,
    )
    .unwrap();
    assert_eq!(atom_callbacks(&host), callbacks);
    result
}

fn check_close_and_rollback(
    residual: &mut Residual<'_, '_>,
    host: &mut TestHost,
    direct: &DiscreteEvaluationBatch<u32>,
    closure: ExecutionClosure,
    prefix: &FixtureResidual,
) {
    let atom_callbacks_before = atom_callbacks(host);
    assert_still_open(residual, host);

    let wrong_end = ExecutionClosure { last: None };
    assert_eq!(
        residual
            .close(wrong_end, EVALUATION_LIMITS, host)
            .unwrap_err(),
        ResidualError::Close(ExecutionCloseError::EndMismatch)
    );
    assert_eq!(residual_data(residual), *prefix);

    for (limits, expected_limit) in [
        (
            DiscreteEvaluationLimits {
                max_completions: 1,
                ..EVALUATION_LIMITS
            },
            DiscreteEvaluationStopLimit::Completions,
        ),
        (
            DiscreteEvaluationLimits {
                max_scratch_bytes: 1,
                ..EVALUATION_LIMITS
            },
            DiscreteEvaluationStopLimit::ScratchBytes,
        ),
    ] {
        let (limited, undo) = residual.close(closure, limits, host).unwrap();
        assert!(limited.completed.is_empty());
        assert!(matches!(
            limited.stopped_at,
            Some((_, _, DiscreteEvaluationStop::Limit(limit))) if limit == expected_limit
        ));
        assert!(undo.is_none());
        assert_eq!(residual_data(residual), *prefix);
    }

    let (batch, undo) = residual.close(closure, EVALUATION_LIMITS, host).unwrap();
    assert_eq!(&batch.completed, &direct.completed);
    let closed = residual_data(residual);
    assert_eq!(
        &residual
            .settle_closed(EVALUATION_LIMITS, host)
            .unwrap()
            .completed,
        &direct.completed
    );
    assert_eq!(residual_data(residual), closed);
    residual.rollback(&mut undo.unwrap()).unwrap();
    assert_eq!(residual_data(residual), *prefix);
    assert_still_open(residual, host);
    assert_eq!(atom_callbacks(host), atom_callbacks_before);
}

fn assert_still_open(residual: &Residual<'_, '_>, host: &mut TestHost) {
    assert_eq!(
        residual.settle_closed(EVALUATION_LIMITS, host),
        Err(ResidualError::StillOpen)
    );
}

fn atom_callbacks(host: &TestHost) -> (u64, u64) {
    (host.reads, host.availability_reads)
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: TC-214, FR-044-AC-15, FR-044-AC-16, FR-114-AC-3"]
#[test]
fn open_global_keeps_first_concrete_breach_after_eviction() {
    let nodes = [
        one_atom_nodes()[0],
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1002),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(19), limits());
    let property = plan.property();
    let program = property.residual_program().unwrap();
    assert_eq!(
        program.instruction(),
        ResidualInstruction::ForAllOpenPositions {
            atom: slots[0].identity()
        }
    );
    let evaluate = DiscreteEvaluationLimits {
        max_completions: 1_024,
        max_work: 100_000,
        ..EVALUATION_LIMITS
    };
    for detail in [ResidualDetail::OutcomeOnly, ResidualDetail::OrderedSupport] {
        let owner = Owner {
            property,
            program,
            binding: ExecutionBindingIdentity::new(7),
            stream: execution_stream(property),
            detail,
        };
        for before_breach in [
            AtomCell::Known(true),
            AtomCell::Missing(AtomCellIdentity::new(89)),
            AtomCell::Conflicting(AtomCellIdentity::new(90)),
        ] {
            let mut host = TestHost::default();
            let mut retained = ExecutionState::new(
                property,
                owner.binding,
                owner.stream,
                execution_limits(4),
                &mut host,
            )
            .unwrap();
            let mut residual = owner.start(&mut host);
            assert_eq!(
                residual.settle_open(evaluate, &mut host),
                Err(ResidualError::MissingAnchor)
            );
            host.available = false;
            host.cell = Some(AtomCell::Known(false));
            let reads = host.reads;
            let (unobserved, undo) = residual
                .advance_with_breach(transition_input(0), &mut host)
                .unwrap();
            assert_eq!(unobserved.visit, AdvanceResult::OpenBoundary);
            assert_eq!(unobserved.concrete_breach, None);
            assert_eq!(unobserved.successor, None);
            assert!(undo.is_none());
            assert_eq!(host.reads, reads);
            host.available = true;
            assert!(matches!(
                tl_mltl::evaluate_at(
                    property,
                    &retained,
                    0,
                    DistanceMode::Position,
                    evaluate,
                    &mut host
                ),
                Err(DiscreteEvaluationError::AnchorNotRetained { .. })
            ));
            let mut breach_undo = None;
            for (position, cell) in [
                (0, AtomCell::Known(true)),
                (2, before_breach),
                (5, AtomCell::Known(false)),
                (7, AtomCell::Known(false)),
            ] {
                let input = transition_input(position);
                host.cell = Some(cell);
                retained.advance(property, input, &mut host).unwrap();
                let (advanced, undo) = residual.advance_with_breach(input, &mut host).unwrap();
                assert_eq!(advanced.visit, AdvanceResult::Observed);
                let successor = advanced.successor.unwrap();
                assert_eq!(successor.property, property.key());
                assert_eq!(successor.binding, owner.binding);
                assert_eq!(successor.position.position, position);
                assert_eq!(
                    successor.first_witness.map(|key| key.position),
                    (position >= 5).then_some(5)
                );
                assert_eq!(
                    advanced.concrete_breach,
                    (cell == AtomCell::Known(false)).then_some(AtomCellKey {
                        position,
                        slot: slots[0].identity(),
                    })
                );
                let settled = assert_open_matches_retained(
                    property, &retained, &residual, evaluate, &mut host,
                );
                if position >= 5 {
                    assert_eq!(settled, Some(5));
                    assert_eq!(
                        residual.execution().carried_position(0).unwrap().position,
                        position
                    );
                    let (mut restored, mut restore_host) = owner.restore(&residual_data(&residual));
                    assert_eq!(
                        restored.settle_open(evaluate, &mut restore_host).unwrap(),
                        residual.settle_open(evaluate, &mut host).unwrap()
                    );
                    assert_eq!(atom_callbacks(&restore_host), (0, 0));
                    if position == 5 {
                        restore_host.cell = Some(AtomCell::Known(false));
                        let (new_visit, restored_undo) = restored
                            .advance_with_breach(transition_input(7), &mut restore_host)
                            .unwrap();
                        assert_eq!(
                            new_visit.concrete_breach,
                            Some(AtomCellKey {
                                position: 7,
                                slot: slots[0].identity(),
                            })
                        );
                        assert_eq!(
                            new_visit.successor.unwrap().first_witness,
                            advanced.concrete_breach
                        );
                        assert_eq!(
                            restored
                                .settle_open(evaluate, &mut restore_host)
                                .unwrap()
                                .concrete_breach,
                            advanced.concrete_breach
                        );
                        restored.rollback(&mut restored_undo.unwrap()).unwrap();
                        breach_undo = undo;
                    } else {
                        residual.rollback(&mut undo.unwrap()).unwrap();
                        let (retried, retry_undo) =
                            residual.advance_with_breach(input, &mut host).unwrap();
                        assert_eq!(retried, advanced);
                        residual.rollback(&mut retry_undo.unwrap()).unwrap();
                        assert_eq!(
                            residual
                                .settle_open(evaluate, &mut host)
                                .unwrap()
                                .concrete_breach
                                .unwrap()
                                .position,
                            5
                        );
                    }
                } else {
                    assert_eq!(settled, None);
                }
            }
            let loop_input = AdvanceInput {
                closes_loop: true,
                loop_start: Some(2),
                ..transition_input(2)
            };
            assert!(matches!(
                residual.advance(loop_input, &mut host),
                Err(ResidualError::Execution(ExecutionError::InvalidLoopClosure))
            ));
            assert_eq!(
                residual
                    .close(closure_at(7), evaluate, &mut host)
                    .unwrap_err(),
                ResidualError::Close(ExecutionCloseError::NotFiniteOpen)
            );
            residual.rollback(&mut breach_undo.unwrap()).unwrap();
            let pending = residual.settle_open(evaluate, &mut host).unwrap();
            assert_eq!(
                pending.completed[0].possibilities,
                DiscreteEvaluationPossibilities::Both
            );
            assert_eq!(pending.concrete_breach, None);
            host.cell = Some(AtomCell::Known(true));
            for position in [5, 7, 9, 11, 13] {
                drop(
                    residual
                        .advance(transition_input(position), &mut host)
                        .unwrap()
                        .1,
                );
            }
            let before = residual_data(&residual);
            let reads = host.reads;
            let next = residual.advance(transition_input(15), &mut host);
            if detail == ResidualDetail::OrderedSupport {
                assert!(matches!(next, Err(ResidualError::EvidenceLimit)));
                assert_eq!(residual_data(&residual), before);
                assert_eq!(host.reads, reads);
            } else {
                assert_eq!(next.unwrap().0, AdvanceResult::Observed);
                assert!(residual.checkpoint_evidence().is_empty());
            }
        }
    }
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: TC-214, FR-044-AC-15"]
#[test]
fn open_global_checks_convergence_coordinates_and_completions() {
    let nodes = [
        one_atom_nodes()[0],
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1002),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    for (origin, observed_unknowns) in [
        (u64::MAX, 0),
        (u64::MAX - 2, 0),
        (u64::MAX - 3, 0),
        (u64::MAX - 3, 1),
        (0, 61),
    ] {
        let graph = atom_graph(
            "mltl.infinite-trace/v1",
            DiscreteExtent::Open { origin },
            &nodes,
            &slots,
        );
        let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(20), limits());
        let property = plan.property();
        let owner = Owner {
            property,
            program: property.residual_program().unwrap(),
            binding: ExecutionBindingIdentity::new(8),
            stream: execution_stream(property),
            detail: ResidualDetail::OutcomeOnly,
        };
        let mut host = TestHost::default();
        let count = observed_unknowns.max(1);
        let mut retained = ExecutionState::new(
            property,
            owner.binding,
            owner.stream,
            execution_limits(count),
            &mut host,
        )
        .unwrap();
        let mut residual = owner.start(&mut host);
        host.cell = Some(if observed_unknowns == 0 {
            AtomCell::Known(true)
        } else {
            AtomCell::Missing(AtomCellIdentity::new(91))
        });
        for ordinal in 0..count {
            let input = AdvanceInput {
                position: origin + ordinal,
                ..transition_input(ordinal)
            };
            retained.advance(property, input, &mut host).unwrap();
            drop(residual.advance(input, &mut host).unwrap().1);
        }
        let before = residual_data(&residual);
        let callbacks = atom_callbacks(&host);
        let limits = DiscreteEvaluationLimits {
            max_work: 100_000,
            ..EVALUATION_LIMITS
        };
        if origin > u64::MAX - 3 {
            assert_eq!(
                tl_mltl::evaluate_at(
                    property,
                    &retained,
                    0,
                    DistanceMode::Position,
                    limits,
                    &mut host
                ),
                Err(DiscreteEvaluationError::CountOverflow)
            );
            assert_eq!(
                residual.settle_open(limits, &mut host),
                Err(ResidualError::Evaluation(
                    DiscreteEvaluationError::CountOverflow
                ))
            );
        } else {
            let caps: &[(u64, bool)] = match observed_unknowns {
                0 => &[(7, true), (8, false)],
                1 => &[(15, true), (16, false)],
                _ => &[(u64::MAX, true)],
            };
            for &(max_completions, refused) in caps {
                let limits = DiscreteEvaluationLimits {
                    max_completions,
                    ..limits
                };
                let oracle = tl_mltl::evaluate_at(
                    property,
                    &retained,
                    0,
                    DistanceMode::Position,
                    limits,
                    &mut host,
                )
                .unwrap();
                let result = residual.settle_open(limits, &mut host).unwrap();
                if refused {
                    let stop = Some((
                        0,
                        0,
                        DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::Completions),
                    ));
                    assert_eq!(result.stopped_at, stop);
                    assert_eq!(result.evaluation, oracle);
                } else {
                    assert_eq!(
                        assert_open_matches_retained(
                            property, &retained, &residual, limits, &mut host
                        ),
                        None
                    );
                }
            }
        }
        assert_eq!(residual_data(&residual), before);
        assert_eq!(atom_callbacks(&host), callbacks);
    }
}

#[cfg(feature = "infinite-trace")]
fn assert_open_matches_retained(
    property: PreparedProperty<'_, '_>,
    retained: &ExecutionState<'_, '_>,
    residual: &Residual<'_, '_>,
    limits: DiscreteEvaluationLimits,
    host: &mut TestHost,
) -> Option<u64> {
    let callbacks = atom_callbacks(host);
    let oracle =
        tl_mltl::evaluate_at(property, retained, 0, DistanceMode::Position, limits, host).unwrap();
    let result = residual.settle_open(limits, host).unwrap();
    let actual = &result.completed[0];
    let expected = &oracle.completed[0];
    assert_eq!(
        (
            actual.cursor,
            actual.position,
            actual.active,
            actual.possibilities,
            actual.reason,
            actual.decisive_atom
        ),
        (
            expected.cursor,
            expected.position,
            expected.active,
            expected.possibilities,
            expected.reason,
            expected.decisive_atom
        )
    );
    let last = residual.execution().carried_position(0).unwrap().position;
    let support: Vec<_> = match result.detail {
        ResidualDetail::OutcomeOnly => Vec::new(),
        ResidualDetail::OrderedSupport => expected
            .support
            .iter()
            .copied()
            .filter(|key| key.position <= last)
            .collect(),
    };
    assert_eq!(actual.support, support);
    assert_eq!(atom_callbacks(host), callbacks);
    result.concrete_breach.map(|key| key.position)
}
