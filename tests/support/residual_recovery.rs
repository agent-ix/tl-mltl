//! Sparse bounded-future recovery corpus for the Apache residual authority.

use super::*;
use tl_mltl::{AtomCellKey, DiscreteEvaluation, DiscreteEvaluationBatch, DiscreteEvaluationError};

const POSITIONS: [u64; 12] = [0, 2, 3, 7, 8, 12, 13, 21, 22, 24, 31, 40];
const QUARTILES: [usize; 3] = [3, 6, 9];
const WINDOW_START: usize = 2;
const WINDOW_END: usize = 8;
const SUPPORT_LEN: usize = WINDOW_END - WINDOW_START + 1;
const COMPLETIONS: u64 = 4;
// Two graph nodes, then a root entry/exit and a cell entry/exit for
// each in-window candidate on each completion, then the ordered support.
const EXACT_WORK: u64 = 2 + COMPLETIONS * (2 + 2 * SUPPORT_LEN as u64) + SUPPORT_LEN as u64;
const EXACT: DiscreteEvaluationLimits = DiscreteEvaluationLimits {
    max_diagnostic_polls: 1,
    max_work: EXACT_WORK,
    max_completions: COMPLETIONS,
    max_scratch_bytes: 100_000,
};
const SHORT: [(DiscreteEvaluationLimits, DiscreteEvaluationStopLimit); 2] = [
    (
        DiscreteEvaluationLimits {
            max_completions: COMPLETIONS - 1,
            ..EXACT
        },
        DiscreteEvaluationStopLimit::Completions,
    ),
    (
        DiscreteEvaluationLimits {
            max_work: EXACT_WORK - 1,
            ..EXACT
        },
        DiscreteEvaluationStopLimit::Work,
    ),
];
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
}

impl<'plan, 'graph> Owner<'plan, 'graph> {
    const ACTIVATION: &'static str = "sparse bounded-future recovery";
    const RETENTION: ResidualLimits = ResidualLimits {
        max_evidence_keys: SUPPORT_LEN as u64,
        max_undo_bytes: 4096,
    };

    fn start(self, host: &mut TestHost) -> Residual<'plan, 'graph> {
        self.program
            .start(
                self.binding,
                self.stream,
                execution_limits(1),
                Self::ACTIVATION,
                Self::RETENTION,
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
                    limits: Self::RETENTION,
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

// Trace: TC-213, FR-043-AC-14, FR-044-AC-14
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
                    EXACT,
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
            check_close_and_rollback(&mut residual, &mut host, &direct, closure, &prefix);
            let (closed, undo) = residual.close(closure, EXACT, &mut host).unwrap();
            assert_eq!(closed, direct);
            drop(undo.unwrap());
            assert_eq!(atom_callbacks(&host), (observed, observed));

            let closed_checkpoint = residual_data(&residual);
            let (restored, mut closed_host) = owner.restore(&closed_checkpoint);
            assert_eq!(restored.execution().closure(), Some(closure));
            for (limits, cause) in SHORT {
                assert_eq!(
                    restored.settle_closed(limits, &mut closed_host).unwrap(),
                    stopped(cause)
                );
            }
            let charged = closed_host.charged;
            let reservations = closed_host.reserve_requests.len();
            let leased = closed_host.reserved.load(Ordering::Relaxed);
            assert_eq!(
                restored.settle_closed(EXACT, &mut closed_host).unwrap(),
                direct
            );
            assert_eq!(closed_host.charged - charged, EXACT_WORK);
            assert_eq!(closed_host.reserve_requests.len() - reservations, 2);
            assert_eq!(closed_host.reserved.load(Ordering::Relaxed), leased);
            assert_eq!(residual_data(&restored), closed_checkpoint);
            assert_eq!(atom_callbacks(&closed_host), (0, 0));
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
    let mut evaluate = |limits| {
        tl_mltl::evaluate_at(
            owner.property,
            &retained,
            0,
            DistanceMode::Position,
            limits,
            &mut host,
        )
        .unwrap()
    };
    for (limits, cause) in SHORT {
        assert_eq!(evaluate(limits), stopped(cause));
    }
    let exact = evaluate(EXACT);
    assert_eq!(atom_callbacks(&host), callbacks);
    exact
}

fn check_close_and_rollback(
    residual: &mut Residual<'_, '_>,
    host: &mut TestHost,
    direct: &DiscreteEvaluationBatch<u32>,
    closure: ExecutionClosure,
    prefix: &FixtureResidual,
) {
    let leased = host.reserved.load(Ordering::Relaxed);
    let atom_callbacks_before = atom_callbacks(host);
    assert_still_open(residual, host);
    host.stop_cancel = Some(HostStop::Cancelled(40));
    assert_eq!(
        residual.close(closure, EXACT, host).unwrap_err(),
        ResidualError::Close(ExecutionCloseError::Host(HostStop::Cancelled(40)))
    );
    host.stop_reserve = Some(HostStop::Storage(41));
    assert_eq!(
        residual.close(closure, EXACT, host).unwrap_err(),
        ResidualError::Host(HostStop::Storage(41))
    );
    for (limits, cause) in SHORT {
        let (batch, undo) = residual.close(closure, limits, host).unwrap();
        assert_eq!(batch, stopped(cause));
        assert!(undo.is_none());
        assert_eq!(residual_data(residual), *prefix);
        assert_eq!(host.reserved.load(Ordering::Relaxed), leased);
    }
    let (batch, undo) = residual.close(closure, EXACT, host).unwrap();
    assert_eq!(&batch, direct);
    let closed = residual_data(residual);
    assert_eq!(&residual.settle_closed(EXACT, host).unwrap(), direct);
    assert_eq!(residual_data(residual), closed);
    residual.rollback(&mut undo.unwrap()).unwrap();
    assert_eq!(residual_data(residual), *prefix);
    assert_eq!(host.reserved.load(Ordering::Relaxed), leased);
    assert_still_open(residual, host);
    assert_eq!(atom_callbacks(host), atom_callbacks_before);
}

fn assert_still_open(residual: &Residual<'_, '_>, host: &mut TestHost) {
    let accounting = (host.charged, host.polls, host.reserve_requests.len());
    assert_eq!(
        residual.settle_closed(EXACT, host),
        Err(ResidualError::StillOpen)
    );
    assert_eq!(
        (host.charged, host.polls, host.reserve_requests.len()),
        accounting
    );
}

fn stopped(cause: DiscreteEvaluationStopLimit) -> DiscreteEvaluationBatch<u32> {
    DiscreteEvaluationBatch {
        completed: Vec::new(),
        stopped_at: Some((0, 0, DiscreteEvaluationStop::Limit(cause))),
    }
}

fn atom_callbacks(host: &TestHost) -> (u64, u64) {
    (host.reads, host.availability_reads)
}
