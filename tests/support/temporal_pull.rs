use super::{atom_graph, limits, prepare_plan};
use std::sync::atomic::AtomicBool;
use tl_mltl::discrete::{
    AtomAnswer, TemporalActivationMode, TemporalAtoms, TemporalBindingContext,
    TemporalBindingIdentity, TemporalClosure, TemporalError, TemporalLimits, TemporalLoopAdmission,
    TemporalLoopScope, TemporalObservation, TemporalProgram, TemporalPullLoopAdmission,
    TemporalPullLoopScope, TemporalReadError, TemporalState, TemporalVisit,
};
use tl_mltl::{
    AtomCell, AtomCellIdentity, AtomCellKey, DistanceMode, ExecutionRegistryIdentity,
    ExecutionStream,
};
use tl_syntax::formula::discrete::{
    AtomSlotIdentity, DiscreteAtomSlot, DiscreteExtent, DiscreteInterval, DiscreteNode,
    DiscreteNodeKind, PreparedSubformulaIdentity,
};

const BINDING: TemporalBindingIdentity = TemporalBindingIdentity::new(42);
const BOUNDS: TemporalLimits = TemporalLimits {
    max_states: 24,
    max_marks: 24,
    max_work: 128,
    max_past_positions: 4,
};

fn property(
    kinds: &[DiscreteNodeKind],
    identities: &[u64],
    extent: DiscreteExtent,
) -> TemporalProgram {
    property_with_profile("tl-syntax.mixed-finite/v1", kinds, identities, extent)
}

fn property_with_profile(
    profile: &str,
    kinds: &[DiscreteNodeKind],
    identities: &[u64],
    extent: DiscreteExtent,
) -> TemporalProgram {
    let nodes = kinds
        .iter()
        .copied()
        .enumerate()
        .map(|(index, kind)| DiscreteNode {
            occurrence_index: u64::try_from(index).unwrap(),
            subformula: PreparedSubformulaIdentity::new(u64::try_from(index).unwrap()),
            kind,
        })
        .collect::<Vec<_>>();
    let slots = identities
        .iter()
        .map(|&id| DiscreteAtomSlot::new(AtomSlotIdentity::new(id)))
        .collect::<Vec<_>>();
    let graph = atom_graph(profile, extent, &nodes, &slots);
    let registry = ExecutionRegistryIdentity::new(identities.first().copied().unwrap_or(457));
    let (plan, _) = prepare_plan(graph, registry, limits());
    TemporalProgram::compile(plan.property()).expect("prepared property")
}

#[doc = "Trace: FR-114-AC-10"]
#[test]
fn temporal_live_once_stabilizes_at_equal_keys_without_absolute_ages() {
    use DiscreteNodeKind::{Atom, Globally, Once};
    let open = DiscreteInterval {
        start: 0,
        end: None,
    };
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            Atom { slot: 0 },
            Once {
                interval: open,
                operand: 0,
            },
            Globally {
                interval: open,
                operand: 1,
            },
        ],
        &[71],
        extent,
    );
    let cancel = AtomicBool::new(false);
    for distance in [DistanceMode::Position, DistanceMode::Counted] {
        let plan = program
            .prepare_liveness(true, BINDING, context(extent, distance))
            .unwrap();
        let mut source = Reads::new(&[(71, Ok(AtomAnswer::Cell(AtomCell::Known(true))))]);
        let initial = program
            .initial_live(
                &plan,
                origin(TemporalClosure::Open),
                &mut source,
                BOUNDS,
                &cancel,
            )
            .unwrap();
        let [root] = initial.as_slice() else {
            panic!("one true branch");
        };
        for position in [1, 2, 500] {
            let mut source = Reads::new(&[(71, Ok(AtomAnswer::Cell(AtomCell::Known(false))))]);
            let visit = TemporalVisit {
                position,
                progressed: true,
                counted_edge: position != 2,
                active: false,
                closure: TemporalClosure::Open,
            };
            assert_eq!(
                program
                    .advance_live(&plan, &root.state, visit, &mut source, BOUNDS, &cancel)
                    .unwrap(),
                initial
            );
            assert_eq!(source.keys(), [(position, 71)]);
        }
    }
}

#[doc = "Trace: FR-114-AC-10"]
#[test]
fn temporal_live_plateau_keeps_the_order_of_witness_and_guard() {
    use tl_mltl::discrete::{HistoryTransform, LivePastMemory, LivePhase};
    use DiscreteNodeKind::{Atom, Since};

    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            Atom { slot: 0 },
            Atom { slot: 1 },
            Since {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(2),
                },
                left: 0,
                right: 1,
            },
        ],
        &[72, 73],
        extent,
    );
    let mut context = context(extent, DistanceMode::Counted);
    context.activation = TemporalActivationMode::Each;
    let plan = program.prepare_liveness(true, BINDING, context).unwrap();
    let cancel = AtomicBool::new(false);
    let visit = |position| TemporalVisit {
        position,
        active: false,
        ..origin(TemporalClosure::Open)
    };
    let answers = |value| {
        [
            (72, Ok(AtomAnswer::Cell(AtomCell::Known(value)))),
            (73, Ok(AtomAnswer::Cell(AtomCell::Known(value)))),
        ]
    };
    for (first, expected) in [
        (true, HistoryTransform::Reject),
        (false, HistoryTransform::Witness),
    ] {
        let initial = program
            .initial_live(
                &plan,
                visit(0),
                &mut Reads::new(&answers(first)),
                BOUNDS,
                &cancel,
            )
            .unwrap();
        let later = program
            .advance_live(
                &plan,
                &initial[0].state,
                visit(1),
                &mut Reads::new(&answers(!first)),
                BOUNDS,
                &cancel,
            )
            .unwrap();
        assert_eq!(later[0].state.proof_view().phase, LivePhase::Waiting);
        let [(_, LivePastMemory::Window { bands, .. })] = later[0].state.proof_view().history
        else {
            panic!("one ordered past region");
        };
        assert_eq!(bands[0].transform, expected);
        assert_eq!(bands[0].youngest, 0);
        assert_eq!(
            bands[0].oldest,
            if expected == HistoryTransform::Reject {
                2
            } else {
                0
            }
        );
    }
}

#[doc = "Trace: FR-114-AC-11"]
#[test]
fn temporal_live_waiting_tracks_mixed_history_after_the_sample_expires() {
    use tl_mltl::discrete::{LiveAcceptance, LivePhase};
    use DiscreteNodeKind::{Atom, Future, Once};

    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            Atom { slot: 0 },
            Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
            Once {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 1,
            },
        ],
        &[74],
        extent,
    );
    let mut context = context(extent, DistanceMode::Position);
    context.activation = TemporalActivationMode::Each;
    let plan = program.prepare_liveness(true, BINDING, context).unwrap();
    let eventual_history = plan
        .acceptance_catalog()
        .iter()
        .position(|entry| {
            matches!(
                entry, LiveAcceptance::HistoryLeast { occurrence, .. }
                    if occurrence.source == 1 && occurrence.positive
            )
        })
        .expect("the sampled eventuality has its own acceptance set");
    let owes_witness = |candidate: &tl_mltl::discrete::TemporalLiveTransition| {
        let proof = candidate.state.proof_view();
        !proof.accepting[eventual_history]
            && proof.assertions.iter().all(|fact| fact.occurrence.positive)
            && proof.assertions.iter().any(|fact| fact.history.is_some())
    };
    let cancel = AtomicBool::new(false);
    let limits = TemporalLimits {
        max_states: 128,
        max_work: 1024,
        max_marks: 1024,
        ..BOUNDS
    };
    let visit = |position, active| TemporalVisit {
        position,
        active,
        ..origin(TemporalClosure::Open)
    };
    let answers = |value| [(74, Ok(AtomAnswer::Cell(AtomCell::Known(value))))];
    let start = program
        .initial_live(
            &plan,
            visit(0, false),
            &mut Reads::new(&answers(false)),
            limits,
            &cancel,
        )
        .unwrap();
    let pending = start
        .iter()
        .find(|branch| {
            branch.state.proof_view().phase == LivePhase::Waiting && owes_witness(branch)
        })
        .expect("waiting still owes a positive history assertion");
    let second = program
        .advance_live(
            &plan,
            &pending.state,
            visit(1, false),
            &mut Reads::new(&answers(false)),
            limits,
            &cancel,
        )
        .unwrap();
    let third = program
        .advance_live(
            &plan,
            &second
                .iter()
                .find(|candidate| owes_witness(candidate))
                .expect("no witness on the second letter")
                .state,
            visit(2, false),
            &mut Reads::new(&answers(false)),
            limits,
            &cancel,
        )
        .unwrap();
    let pending = third
        .iter()
        .find(|candidate| owes_witness(candidate))
        .expect("the first sample has been evicted while its eventuality is live");
    let witnessed = program
        .advance_live(
            &plan,
            &pending.state,
            visit(3, true),
            &mut Reads::new(&answers(true)),
            limits,
            &cancel,
        )
        .unwrap();
    assert!(witnessed.iter().any(|branch| {
        let proof = branch.state.proof_view();
        proof.phase == LivePhase::Active && proof.accepting[eventual_history]
    }));
}

#[doc = "Trace: FR-114-AC-11"]
#[test]
fn temporal_live_virtual_future_consumes_its_false_letter_before_origin() {
    use DiscreteNodeKind::{Atom, Future, Once};
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            Atom { slot: 0 },
            Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 0,
            },
            Once {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 1,
            },
        ],
        &[75],
        extent,
    );
    let plan = program
        .prepare_liveness(true, BINDING, context(extent, DistanceMode::Position))
        .unwrap();
    let mut source = Reads::new(&[(75, Ok(AtomAnswer::Cell(AtomCell::Known(true))))]);
    assert!(program
        .initial_live(
            &plan,
            origin(TemporalClosure::Open),
            &mut source,
            BOUNDS,
            &AtomicBool::new(false),
        )
        .unwrap()
        .is_empty());
    assert_eq!(source.keys(), [(0, 75)]);
}

#[doc = "Trace: FR-114-AC-11"]
#[test]
fn temporal_live_mixed_cycles_match_the_infinite_suffix_oracle() {
    use tl_mltl::discrete::{TemporalLiveState, TemporalLiveness};
    use DiscreteNodeKind::{Atom, Future, Globally, Once};

    let extent = DiscreteExtent::Open { origin: 0 };
    let open = DiscreteInterval {
        start: 0,
        end: None,
    };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            Atom { slot: 0 },
            Future {
                interval: open,
                operand: 0,
            },
            Once {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 1,
            },
            Globally {
                interval: open,
                operand: 2,
            },
        ],
        &[76],
        extent,
    );
    let plan = program
        .prepare_liveness(true, BINDING, context(extent, DistanceMode::Position))
        .unwrap();
    let limits = TemporalLimits {
        max_states: 128,
        max_work: 1024,
        max_marks: 1024,
        ..BOUNDS
    };
    let cancel = AtomicBool::new(false);
    let answer = |value| [(76, Ok(AtomAnswer::Cell(AtomCell::Known(value))))];
    let cases: &[(&[bool], &[bool])] = &[
        (&[], &[false]),
        (&[], &[true]),
        (&[], &[false, true]),
        (&[true, true], &[false]),
        (&[false, false], &[true, false]),
    ];
    for &(prefix, period) in cases {
        let letters = [prefix, period].concat();
        let initial = program
            .initial_live(
                &plan,
                origin(TemporalClosure::Open),
                &mut Reads::new(&answer(letters[0])),
                limits,
                &cancel,
            )
            .unwrap();
        let mut keyed: Vec<(usize, TemporalLiveState)> = initial
            .into_iter()
            .map(|branch| (0, branch.state))
            .collect();
        let mut edges = Vec::<Vec<usize>>::new();
        while edges.len() < keyed.len() {
            assert!(
                keyed.len() < 128,
                "the finite product must close for {prefix:?}/{period:?}"
            );
            let index = edges.len();
            let (phase, previous) = &keyed[index];
            let next = if *phase + 1 < letters.len() {
                *phase + 1
            } else {
                prefix.len()
            };
            let visit = TemporalVisit {
                position: index as u64 + 1,
                active: false,
                counted_edge: true,
                ..origin(TemporalClosure::Open)
            };
            let states = program
                .advance_live(
                    &plan,
                    previous,
                    visit,
                    &mut Reads::new(&answer(letters[next])),
                    limits,
                    &cancel,
                )
                .unwrap();
            let mut outgoing = Vec::new();
            for branch in states {
                let pair = (next, branch.state);
                let target = keyed
                    .iter()
                    .position(|state| state == &pair)
                    .unwrap_or_else(|| {
                        keyed.push(pair);
                        keyed.len() - 1
                    });
                outgoing.push(target);
            }
            edges.push(outgoing);
        }

        // Independent finite-relation closure. The word satisfies G(Y F p)
        // exactly when its repeating suffix contains at least one p.
        let accepted = accepts_repeating_component(&keyed, &edges, &plan);
        assert_eq!(accepted, period.contains(&true), "{prefix:?}/{period:?}");
    }

    fn accepts_repeating_component(
        states: &[(usize, TemporalLiveState)],
        edges: &[Vec<usize>],
        plan: &TemporalLiveness,
    ) -> bool {
        let mut reaches = vec![vec![false; states.len()]; states.len()];
        for (source, targets) in edges.iter().enumerate() {
            for &target in targets {
                reaches[source][target] = true;
            }
        }
        for via in 0..states.len() {
            for source in 0..states.len() {
                for target in 0..states.len() {
                    let through_via = reaches[source][via] && reaches[via][target];
                    reaches[source][target] |= through_via;
                }
            }
        }
        (0..states.len()).any(|source| {
            reaches[source][source]
                && (0..plan.acceptance_catalog().len()).all(|mark| {
                    (0..states.len()).any(|target| {
                        reaches[source][target]
                            && reaches[target][source]
                            && states[target].1.proof_view().accepting[mark]
                    })
                })
        })
    }
}

#[doc = "Trace: FR-114-AC-11, FR-114-AC-12"]
#[test]
fn temporal_live_keeps_only_owner_declared_recurring_cell_choices() {
    use DiscreteNodeKind::{And, Atom, Future, Not};
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            Atom { slot: 0 },
            Not { operand: 0 },
            Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 1,
            },
            And { left: 0, right: 2 },
        ],
        &[77],
        extent,
    );
    let identity = AtomCellIdentity::new(30);
    let plan = || {
        program
            .prepare_liveness(true, BINDING, context(extent, DistanceMode::Position))
            .unwrap()
    };
    let recurring = plan().with_recurring_cells(&[identity]).unwrap();
    let local = plan();
    let answers = [(77, Ok(AtomAnswer::Cell(AtomCell::Missing(identity))))];
    let cancel = AtomicBool::new(false);
    let start = |plan| {
        program
            .initial_live(
                plan,
                origin(TemporalClosure::Open),
                &mut Reads::new(&answers),
                BOUNDS,
                &cancel,
            )
            .unwrap()
    };
    let stable = start(&recurring);
    let fresh = start(&local);
    assert!(stable[0].state.proof_view().correlations[0].value);
    assert!(fresh[0].state.proof_view().correlations.is_empty());
    let successor = TemporalVisit {
        position: 1,
        active: false,
        counted_edge: true,
        ..origin(TemporalClosure::Open)
    };
    let advance = |plan, previous| {
        program.advance_live(
            plan,
            previous,
            successor,
            &mut Reads::new(&answers),
            BOUNDS,
            &cancel,
        )
    };
    assert!(advance(&recurring, &stable[0].state).unwrap().is_empty());
    let transient = advance(&local, &fresh[0].state).unwrap();
    assert!(matches!(
        transient[0].marks.as_slice(),
        [tl_mltl::discrete::TemporalMark::CellResolution { value: false, .. }]
    ));
    assert_eq!(
        advance(&local, &stable[0].state),
        Err(TemporalReadError::Temporal(TemporalError::BindingMismatch))
    );
}

#[doc = "Trace: FR-114-AC-12"]
#[test]
fn temporal_live_proof_manifest_recovers_shared_source_paths() {
    use DiscreteNodeKind::{And, Atom, Future};
    let nodes: Vec<_> = [
        Atom { slot: 0 },
        Future {
            interval: DiscreteInterval {
                start: 0,
                end: None,
            },
            operand: 0,
        },
        And { left: 1, right: 1 },
    ]
    .into_iter()
    .enumerate()
    .map(|(index, kind)| DiscreteNode {
        occurrence_index: index as u64,
        subformula: PreparedSubformulaIdentity::new(index as u64),
        kind,
    })
    .collect();
    let slots = [DiscreteAtomSlot::new(AtomSlotIdentity::new(78))];
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("mltl.infinite-trace/v1", extent, &nodes, &slots);
    let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(78), limits());
    let program = TemporalProgram::compile(plan.property()).unwrap();
    let manifest = program.liveness_source_manifest(plan.property()).unwrap();
    let And { left, right } = manifest.occurrences[manifest.root as usize].kind else {
        panic!("the original conjunction is preserved");
    };
    assert_eq!((left, right), (1, 1));
    let plan = program
        .prepare_liveness(true, BINDING, context(extent, DistanceMode::Position))
        .unwrap();
    let branches = program
        .initial_live(
            &plan,
            origin(TemporalClosure::Open),
            &mut Reads::new(&[(78, Ok(AtomAnswer::Cell(AtomCell::Known(false))))]),
            BOUNDS,
            &AtomicBool::new(false),
        )
        .unwrap();
    let [assertion] = branches[0].state.proof_view().assertions else {
        panic!("identical reached facts are idempotent");
    };
    assert_eq!(assertion.occurrence.source, left);
    assert!(assertion.occurrence.positive);
}

#[doc = "Trace: FR-114-AC-11"]
#[test]
fn temporal_live_dual_history_assertions_reuse_the_same_past_memory() {
    use DiscreteNodeKind::{Atom, Future, Once};
    let at_zero = DiscreteInterval {
        start: 0,
        end: Some(0),
    };
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            Atom { slot: 0 },
            Once {
                interval: at_zero,
                operand: 0,
            },
            Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 1,
            },
            Once {
                interval: at_zero,
                operand: 2,
            },
        ],
        &[79],
        extent,
    );
    let mut context = context(extent, DistanceMode::Position);
    context.activation = TemporalActivationMode::Each;
    let plan = program.prepare_liveness(true, BINDING, context).unwrap();
    let visit = |position| TemporalVisit {
        position,
        active: false,
        ..origin(TemporalClosure::Open)
    };
    let cancel = AtomicBool::new(false);
    let answers = |value| [(79, Ok(AtomAnswer::Cell(AtomCell::Known(value))))];
    let started = program
        .initial_live(
            &plan,
            visit(0),
            &mut Reads::new(&answers(false)),
            BOUNDS,
            &cancel,
        )
        .unwrap();
    let prior = &started
        .iter()
        .find(|branch| {
            branch
                .state
                .proof_view()
                .assertions
                .iter()
                .any(|fact| fact.occurrence.source == 2 && !fact.occurrence.positive)
        })
        .expect("the waiting phase can assert a false future operand")
        .state;
    let advance = |value| {
        program.advance_live(
            &plan,
            prior,
            visit(1),
            &mut Reads::new(&answers(value)),
            BOUNDS,
            &cancel,
        )
    };
    assert!(!advance(false).unwrap().is_empty());
    assert!(advance(true).unwrap().is_empty());
}

fn context(extent: DiscreteExtent, distance: DistanceMode) -> TemporalBindingContext {
    TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance,
        activation: TemporalActivationMode::Origin,
    }
}

fn origin(closure: TemporalClosure<'_>) -> TemporalVisit<'_> {
    TemporalVisit {
        position: 0,
        progressed: true,
        counted_edge: false,
        active: true,
        closure,
    }
}

fn dense<'a>(visit: TemporalVisit<'a>, atoms: &'a [AtomCell]) -> TemporalObservation<'a> {
    TemporalObservation {
        position: visit.position,
        progressed: visit.progressed,
        counted_edge: visit.counted_edge,
        active: visit.active,
        closure: visit.closure,
        atoms,
    }
}

struct Reads<'a> {
    answers: &'a [(u64, Result<AtomAnswer, String>)],
    seen: Vec<AtomCellKey>,
}

impl<'a> Reads<'a> {
    fn new(answers: &'a [(u64, Result<AtomAnswer, String>)]) -> Self {
        Self {
            answers,
            seen: Vec::new(),
        }
    }

    fn keys(&self) -> Vec<(u64, u64)> {
        self.seen
            .iter()
            .map(|key| (key.position, key.slot.value()))
            .collect()
    }
}

impl TemporalAtoms for Reads<'_> {
    type Error = String;

    fn read(&mut self, key: AtomCellKey) -> Result<AtomAnswer, Self::Error> {
        self.seen.push(key);
        self.answers
            .iter()
            .find(|(slot, _)| *slot == key.slot.value())
            .unwrap_or_else(|| panic!("unexpected demand {key:?}"))
            .1
            .clone()
    }
}

#[doc = "Trace: FR-114-AC-8"]
#[test]
fn temporal_each_inactive_origin_seeds_history_before_the_first_activation() {
    use DiscreteNodeKind::{And, Atom, Future, Once};
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property(
        &[
            Atom { slot: 0 },
            Atom { slot: 1 },
            Once {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 0,
            },
            Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 1,
            },
            And { left: 2, right: 3 },
        ],
        &[71, 29],
        extent,
    );
    let context = TemporalBindingContext {
        activation: TemporalActivationMode::Each,
        ..context(extent, DistanceMode::Position)
    };
    let wait = TemporalVisit {
        active: false,
        ..origin(TemporalClosure::Open)
    };
    let cancel = AtomicBool::new(false);
    let initial = |past| {
        let answers = [(71, Ok(AtomAnswer::Cell(AtomCell::Known(past))))];
        let mut reads = Reads::new(&answers);
        let states = program
            .initial_pull_for_binding_cancellable(
                program.positive_root(),
                BINDING,
                context,
                wait,
                &mut reads,
                BOUNDS,
                &cancel,
            )
            .unwrap();
        assert_eq!(reads.keys(), [(0, 71)]);
        let [branch] = states.as_slice() else {
            panic!("one lane must wait")
        };
        assert!(branch.state.is_waiting_for_activation());
        assert!(branch.marks.is_empty());
        assert_eq!(
            states,
            program
                .initial_for_binding(
                    program.positive_root(),
                    BINDING,
                    context,
                    dense(wait, &[AtomCell::Known(past), AtomCell::Known(false)]),
                    BOUNDS,
                )
                .unwrap()
        );
        states.into_iter().next().unwrap().state
    };
    let advance = |state: &TemporalState, position, current| {
        let answers = [
            (71, Ok(AtomAnswer::Cell(AtomCell::Known(false)))),
            (29, Ok(AtomAnswer::Cell(AtomCell::Known(current)))),
        ];
        let mut reads = Reads::new(&answers);
        let visit = TemporalVisit {
            position,
            active: true,
            ..wait
        };
        let states = program
            .advance_pull_for_binding_cancellable(
                BINDING, state, visit, &mut reads, BOUNDS, &cancel,
            )
            .unwrap();
        assert_eq!(
            states,
            program
                .advance_for_binding(
                    BINDING,
                    state,
                    dense(visit, &[AtomCell::Known(false), AtomCell::Known(current)]),
                    BOUNDS,
                )
                .unwrap()
        );
        (states, reads.keys())
    };
    let (started, demands) = advance(&initial(true), 1, true);
    assert!(demands.contains(&(1, 29)));
    let [started] = started.as_slice() else {
        panic!("the retained past makes the root true")
    };
    assert!(!started.state.is_waiting_for_activation());
    assert_eq!(
        started.marks,
        [tl_mltl::discrete::TemporalMark::Acceptance {
            obligation: 0,
            accepting: true
        }]
    );
    assert!(advance(&initial(false), 1, true).0.is_empty());
    let (continued, demands) = advance(&started.state, 2, false);
    assert_eq!(continued.len(), 1);
    assert!(!demands.contains(&(2, 29)));
}

#[doc = "Trace: FR-114-AC-11"]
#[test]
fn temporal_live_guessed_history_never_enables_a_dependent_read() {
    use DiscreteNodeKind::{And, Atom, Future, Once};
    let extent = DiscreteExtent::Open { origin: 0 };
    let current = DiscreteInterval {
        start: 0,
        end: Some(0),
    };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            Atom { slot: 0 },
            Atom { slot: 1 },
            Future {
                interval: current,
                operand: 0,
            },
            Once {
                interval: current,
                operand: 2,
            },
            And { left: 3, right: 1 },
        ],
        &[80, 81],
        extent,
    );
    let plan = program
        .prepare_liveness(true, BINDING, context(extent, DistanceMode::Position))
        .unwrap();
    let answers = [
        (80, Ok(AtomAnswer::Blocked)),
        (81, Err("dependent".to_owned())),
    ];
    let mut source = Reads::new(&answers);
    assert!(matches!(
        program.initial_live(&plan, origin(TemporalClosure::Open), &mut source, BOUNDS, &AtomicBool::new(false)),
        Err(TemporalReadError::Blocked { key }) if key.slot.value() == 80
    ));
    assert_eq!(source.keys(), [(0, 80)]);
}

#[doc = "Trace: FR-114-AC-11"]
#[test]
fn temporal_live_real_witness_determines_past_with_a_blocked_virtual_sample() {
    use DiscreteNodeKind::{And, Atom, Future, Once, Or};
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            Atom { slot: 0 },
            Atom { slot: 1 },
            Atom { slot: 2 },
            Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 0,
            },
            Or { left: 1, right: 3 },
            Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 4,
            },
            And { left: 5, right: 2 },
        ],
        &[86, 87, 88],
        extent,
    );
    let plan = program
        .prepare_liveness(true, BINDING, context(extent, DistanceMode::Position))
        .unwrap();
    let answers = [
        (86, Ok(AtomAnswer::Blocked)),
        (87, Ok(AtomAnswer::Cell(AtomCell::Known(true)))),
        (88, Err("independent".to_owned())),
    ];
    let mut source = Reads::new(&answers);
    assert!(matches!(
        program.initial_live(&plan, origin(TemporalClosure::Open), &mut source, BOUNDS, &AtomicBool::new(false)),
        Err(TemporalReadError::Atom { key, source }) if key.slot.value() == 88 && source == "independent"
    ));
    assert_eq!(source.keys(), [(0, 86), (0, 87), (0, 88)]);
}

#[doc = "Trace: FR-114-AC-11"]
#[test]
fn temporal_live_since_current_witness_does_not_need_blocked_guard_truth() {
    use DiscreteNodeKind::{And, Atom, Since};
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            Atom { slot: 0 },
            Atom { slot: 1 },
            Atom { slot: 2 },
            Since {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                left: 0,
                right: 1,
            },
            And { left: 3, right: 2 },
        ],
        &[82, 83, 84],
        extent,
    );
    let plan = program
        .prepare_liveness(true, BINDING, context(extent, DistanceMode::Position))
        .unwrap();
    let answers = [
        (82, Ok(AtomAnswer::Blocked)),
        (83, Ok(AtomAnswer::Cell(AtomCell::Known(true)))),
        (84, Err("independent".to_owned())),
    ];
    let mut source = Reads::new(&answers);
    assert!(matches!(
        program.initial_live(&plan, origin(TemporalClosure::Open), &mut source, BOUNDS, &AtomicBool::new(false)),
        Err(TemporalReadError::Atom { key, source }) if key.slot.value() == 84 && source == "independent"
    ));
    assert_eq!(source.keys(), [(0, 82), (0, 83), (0, 84)]);
}

#[doc = "Trace: FR-114-AC-10, FR-114-AC-12"]
#[test]
fn temporal_live_positional_virtual_history_matches_the_first_all_real_key() {
    use DiscreteNodeKind::{Atom, Globally, Not, Once};
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            Atom { slot: 0 },
            Once {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(2),
                },
                operand: 0,
            },
            Not { operand: 1 },
            Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 2,
            },
        ],
        &[85],
        extent,
    );
    let cancel = AtomicBool::new(false);
    let answers = [(85, Ok(AtomAnswer::Cell(AtomCell::Known(false))))];
    let plan = program
        .prepare_liveness(true, BINDING, context(extent, DistanceMode::Position))
        .unwrap();
    let initial_visit = origin(TemporalClosure::Open);
    let initial = program
        .initial_live(
            &plan,
            initial_visit,
            &mut Reads::new(&answers),
            BOUNDS,
            &cancel,
        )
        .unwrap();
    let mut current = initial[0].state.clone();
    for position in 1..=4 {
        let visit = TemporalVisit {
            position,
            active: false,
            counted_edge: true,
            ..initial_visit
        };
        let next = program
            .advance_live(
                &plan,
                &current,
                visit,
                &mut Reads::new(&answers),
                BOUNDS,
                &cancel,
            )
            .unwrap();
        assert_eq!(next, initial, "position {position}");
        current = next.into_iter().next().unwrap().state;
    }
}

#[doc = "Trace: FR-114-AC-10, FR-114-AC-11"]
#[test]
fn temporal_live_maximum_virtual_window_keeps_a_stationary_summary() {
    use DiscreteNodeKind::{Future, Once, True};
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            True,
            Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(u64::MAX),
                },
                operand: 0,
            },
            Once {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(u64::MAX),
                },
                operand: 1,
            },
        ],
        &[],
        extent,
    );
    let plan = program
        .prepare_liveness(true, BINDING, context(extent, DistanceMode::Position))
        .unwrap();
    let mut source = Reads::new(&[]);
    assert!(!program
        .initial_live(
            &plan,
            origin(TemporalClosure::Open),
            &mut source,
            BOUNDS,
            &AtomicBool::new(false),
        )
        .unwrap()
        .is_empty());
    assert!(source.keys().is_empty());
}

#[doc = "Trace: FR-114-AC-11"]
#[test]
fn temporal_live_virtual_since_keeps_a_witness_when_its_guard_blocks() {
    use DiscreteNodeKind::{And, Atom, Future, Since, True};
    let extent = DiscreteExtent::Open { origin: 0 };
    let one = DiscreteInterval {
        start: 1,
        end: Some(1),
    };
    let program = property_with_profile(
        "mltl.infinite-trace/v1",
        &[
            Atom { slot: 0 },
            Atom { slot: 1 },
            True,
            Future {
                interval: one,
                operand: 0,
            },
            Since {
                interval: one,
                left: 3,
                right: 2,
            },
            And { left: 4, right: 1 },
        ],
        &[89, 90],
        extent,
    );
    let plan = program
        .prepare_liveness(true, BINDING, context(extent, DistanceMode::Position))
        .unwrap();
    let answers = [
        (89, Ok(AtomAnswer::Blocked)),
        (90, Err("independent".to_owned())),
    ];
    let mut source = Reads::new(&answers);
    assert!(matches!(
        program.initial_live(&plan, origin(TemporalClosure::Open), &mut source, BOUNDS, &AtomicBool::new(false)),
        Err(TemporalReadError::Atom { key, source }) if key.slot.value() == 90 && source == "independent"
    ));
    assert_eq!(source.keys(), [(0, 89), (0, 90)]);
}

#[doc = "Trace: FR-114-AC-8"]
#[test]
fn temporal_pull_blocks_only_dependent_demands_and_preserves_abort() {
    use DiscreteNodeKind::{And, Atom, Once, Or};
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property(
        &[
            Atom { slot: 0 },
            Atom { slot: 1 },
            Atom { slot: 2 },
            And { left: 1, right: 2 },
            Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 3,
            },
            Or { left: 4, right: 0 },
        ],
        &[83, 17, 51],
        extent,
    );
    let run = |answers: &[(u64, Result<AtomAnswer, String>)]| {
        let mut source = Reads::new(answers);
        let result = program.initial_pull_for_binding_cancellable(
            program.positive_root(),
            BINDING,
            context(extent, DistanceMode::Position),
            origin(TemporalClosure::Open),
            &mut source,
            BOUNDS,
            &AtomicBool::new(false),
        );
        (result, source.keys())
    };
    let (blocked, keys) = run(&[
        (17, Ok(AtomAnswer::Blocked)),
        (83, Ok(AtomAnswer::Cell(AtomCell::Known(true)))),
    ]);
    assert_eq!(keys, [(0, 17), (0, 83)]);
    assert_eq!(
        blocked,
        Err(TemporalReadError::Blocked {
            key: AtomCellKey {
                position: 0,
                slot: AtomSlotIdentity::new(17)
            },
        })
    );

    let (aborted, keys) = run(&[(17, Err("owner stopped".to_owned()))]);
    assert_eq!(keys, [(0, 17)]);
    assert_eq!(
        aborted,
        Err(TemporalReadError::Atom {
            key: AtomCellKey {
                position: 0,
                slot: AtomSlotIdentity::new(17)
            },
            source: "owner stopped".to_owned(),
        })
    );

    let (pulled, keys) = run(&[
        (17, Ok(AtomAnswer::Cell(AtomCell::Known(false)))),
        (83, Ok(AtomAnswer::Cell(AtomCell::Known(true)))),
    ]);
    assert_eq!(keys, [(0, 17), (0, 83)]);
    assert_eq!(
        pulled.unwrap(),
        program
            .initial_for_binding(
                program.positive_root(),
                BINDING,
                context(extent, DistanceMode::Position),
                dense(
                    origin(TemporalClosure::Open),
                    &[
                        AtomCell::Known(true),
                        AtomCell::Known(false),
                        AtomCell::Known(false)
                    ]
                ),
                BOUNDS,
            )
            .unwrap(),
    );
}

#[doc = "Trace: FR-114-AC-8"]
#[test]
fn temporal_pull_keeps_reading_when_the_relevant_past_anchor_is_known() {
    use DiscreteNodeKind::{And, Atom, Future, Once};
    let extent = DiscreteExtent::Open { origin: 0 };
    let one = DiscreteInterval {
        start: 1,
        end: Some(1),
    };
    let program = property(
        &[
            Atom { slot: 0 },
            Atom { slot: 1 },
            Once {
                interval: one,
                operand: 0,
            },
            And { left: 2, right: 1 },
            Future {
                interval: one,
                operand: 3,
            },
        ],
        &[71, 29],
        extent,
    );
    let initial_answers = [(71, Ok(AtomAnswer::Cell(AtomCell::Known(true))))];
    let mut initial = Reads::new(&initial_answers);
    let start = program
        .initial_pull_for_binding_cancellable(
            program.positive_root(),
            BINDING,
            context(extent, DistanceMode::Position),
            origin(TemporalClosure::Open),
            &mut initial,
            BOUNDS,
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(initial.keys(), [(0, 71)]);

    let next_answers = [
        (71, Ok(AtomAnswer::Blocked)),
        (29, Ok(AtomAnswer::Cell(AtomCell::Known(true)))),
    ];
    let mut source = Reads::new(&next_answers);
    let visit = TemporalVisit {
        position: 1,
        active: false,
        ..origin(TemporalClosure::Open)
    };
    assert_eq!(
        program.advance_pull_for_binding_cancellable(
            BINDING,
            &start[0].state,
            visit,
            &mut source,
            BOUNDS,
            &AtomicBool::new(false),
        ),
        Err(TemporalReadError::Blocked {
            key: AtomCellKey {
                position: 1,
                slot: AtomSlotIdentity::new(71),
            }
        }),
    );
    assert_eq!(source.keys(), [(1, 71), (1, 29)]);
}

#[doc = "Trace: FR-114-AC-8"]
#[test]
fn temporal_pull_keeps_a_decisive_nested_branch_after_its_sibling_blocks() {
    use DiscreteNodeKind::{And, Atom, Future, Once, Or, True};
    let extent = DiscreteExtent::Open { origin: 0 };
    let now = DiscreteInterval {
        start: 0,
        end: Some(0),
    };
    let program = property(
        &[
            Atom { slot: 0 },
            True,
            Or { left: 0, right: 1 },
            Future {
                interval: now,
                operand: 2,
            },
            Once {
                interval: now,
                operand: 3,
            },
            Atom { slot: 1 },
            And { left: 4, right: 5 },
        ],
        &[71, 29],
        extent,
    );
    let answers = [
        (71, Ok(AtomAnswer::Blocked)),
        (29, Ok(AtomAnswer::Cell(AtomCell::Known(true)))),
    ];
    let mut source = Reads::new(&answers);
    assert_eq!(
        program.initial_pull_for_binding_cancellable(
            program.positive_root(),
            BINDING,
            context(extent, DistanceMode::Position),
            origin(TemporalClosure::Open),
            &mut source,
            BOUNDS,
            &AtomicBool::new(false),
        ),
        Err(TemporalReadError::Blocked {
            key: AtomCellKey {
                position: 0,
                slot: AtomSlotIdentity::new(71),
            }
        }),
    );
    assert_eq!(source.keys(), [(0, 71), (0, 29)]);
}

#[doc = "Trace: FR-114-AC-8"]
#[test]
fn temporal_pull_preserves_the_completion_choice_of_a_blocked_residual() {
    use DiscreteNodeKind::{And, Atom, Future, Not, Once, Or};
    let extent = DiscreteExtent::Open { origin: 0 };
    let now = DiscreteInterval {
        start: 0,
        end: Some(0),
    };
    let program = property(
        &[
            Atom { slot: 0 },
            Atom { slot: 1 },
            Atom { slot: 2 },
            Atom { slot: 3 },
            Not { operand: 0 },
            And { left: 4, right: 1 },
            Or { left: 5, right: 0 },
            Future {
                interval: now,
                operand: 6,
            },
            Once {
                interval: now,
                operand: 7,
            },
            And { left: 4, right: 2 },
            And { left: 0, right: 3 },
            Or { left: 9, right: 10 },
            Once {
                interval: now,
                operand: 11,
            },
            Or { left: 8, right: 12 },
        ],
        &[83, 71, 29, 31],
        extent,
    );
    let run = |d, e| {
        let answers = [
            (
                83,
                Ok(AtomAnswer::Cell(AtomCell::Missing(AtomCellIdentity::new(
                    27,
                )))),
            ),
            (71, Ok(AtomAnswer::Blocked)),
            (29, d),
            (31, e),
        ];
        let mut source = Reads::new(&answers);
        let result = program.initial_pull_for_binding_cancellable(
            program.positive_root(),
            BINDING,
            context(extent, DistanceMode::Position),
            origin(TemporalClosure::Open),
            &mut source,
            BOUNDS,
            &AtomicBool::new(false),
        );
        (result, source.keys())
    };
    let known = Ok(AtomAnswer::Cell(AtomCell::Known(true)));
    let (blocked, keys) = run(known.clone(), known);
    assert_eq!(
        blocked,
        Err(TemporalReadError::Blocked {
            key: AtomCellKey {
                position: 0,
                slot: AtomSlotIdentity::new(71),
            }
        }),
    );
    assert_eq!(keys, [(0, 83), (0, 71), (0, 29), (0, 31)]);

    let (aborted, keys) = run(
        Err("earlier abort".to_owned()),
        Err("later abort".to_owned()),
    );
    assert_eq!(
        aborted,
        Err(TemporalReadError::Atom {
            key: AtomCellKey {
                position: 0,
                slot: AtomSlotIdentity::new(29)
            },
            source: "earlier abort".to_owned(),
        }),
    );
    assert_eq!(keys, [(0, 83), (0, 71), (0, 29)]);
}

#[doc = "Trace: FR-114-AC-8"]
#[test]
fn temporal_pull_does_not_retain_top_level_blocked_completion_history() {
    use DiscreteNodeKind::{Atom, Or};
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property(
        &[
            Atom { slot: 0 },
            Atom { slot: 1 },
            Atom { slot: 2 },
            Atom { slot: 3 },
            Or { left: 2, right: 3 },
            Or { left: 1, right: 4 },
            Or { left: 0, right: 5 },
        ],
        &[11, 19, 29, 41],
        extent,
    );
    let answers = [11, 19, 29, 41].map(|id| (id, Ok(AtomAnswer::Blocked)));
    let mut source = Reads::new(&answers);
    assert_eq!(
        program.initial_pull_for_binding_cancellable(
            program.positive_root(),
            BINDING,
            context(extent, DistanceMode::Position),
            origin(TemporalClosure::Open),
            &mut source,
            TemporalLimits {
                max_states: 2,
                ..BOUNDS
            },
            &AtomicBool::new(false),
        ),
        Err(TemporalReadError::Blocked {
            key: AtomCellKey {
                position: 0,
                slot: AtomSlotIdentity::new(11),
            }
        }),
    );
    assert_eq!(source.keys(), [(0, 11), (0, 19), (0, 29), (0, 41)]);
}

#[doc = "Trace: FR-114-AC-8"]
#[test]
fn temporal_pull_does_not_force_an_expired_past_sample() {
    use DiscreteNodeKind::{Atom, Future, Once};
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property(
        &[
            Atom { slot: 0 },
            Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 0,
            },
            Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 1,
            },
            Future {
                interval: DiscreteInterval {
                    start: 2,
                    end: Some(2),
                },
                operand: 2,
            },
        ],
        &[71],
        extent,
    );
    let mut source = Reads::new(&[]);
    let start = program
        .initial_pull_for_binding_cancellable(
            program.positive_root(),
            BINDING,
            context(extent, DistanceMode::Position),
            origin(TemporalClosure::Open),
            &mut source,
            BOUNDS,
            &AtomicBool::new(false),
        )
        .unwrap();
    let visit = TemporalVisit {
        position: 1,
        active: false,
        ..origin(TemporalClosure::Open)
    };
    let advanced = program
        .advance_pull_for_binding_cancellable(
            BINDING,
            &start[0].state,
            visit,
            &mut source,
            BOUNDS,
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(
        advanced,
        program
            .advance_for_binding(
                BINDING,
                &start[0].state,
                dense(visit, &[AtomCell::Known(true)]),
                BOUNDS,
            )
            .unwrap(),
    );
    assert!(source.seen.is_empty());
}

#[doc = "Trace: FR-114-AC-8"]
#[test]
fn temporal_pull_memoization_ends_at_the_visit_boundary() {
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property(
        &[
            DiscreteNodeKind::Atom { slot: 0 },
            DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 0,
            },
        ],
        &[47],
        extent,
    );
    let positive = [(47, Ok(AtomAnswer::Cell(AtomCell::Known(true))))];
    let negative = [(47, Ok(AtomAnswer::Cell(AtomCell::Known(false))))];
    let mut source = Reads::new(&positive);
    let cancel = AtomicBool::new(false);
    let first = program
        .initial_pull_for_binding_cancellable(
            program.positive_root(),
            BINDING,
            context(extent, DistanceMode::Position),
            origin(TemporalClosure::Open),
            &mut source,
            BOUNDS,
            &cancel,
        )
        .unwrap();
    source.answers = &negative;
    let unchanged = program
        .advance_pull_for_binding_cancellable(
            BINDING,
            &first[0].state,
            TemporalVisit {
                progressed: false,
                active: false,
                ..origin(TemporalClosure::Open)
            },
            &mut source,
            BOUNDS,
            &cancel,
        )
        .unwrap();
    assert_eq!(unchanged[0].state, first[0].state);
    assert_eq!(source.keys(), [(0, 47)]);
    let second = program
        .advance_pull_for_binding_cancellable(
            BINDING,
            &unchanged[0].state,
            TemporalVisit {
                position: 1,
                active: false,
                counted_edge: true,
                ..origin(TemporalClosure::Open)
            },
            &mut source,
            BOUNDS,
            &cancel,
        )
        .unwrap();
    assert!(second.is_empty());
    assert_eq!(source.keys(), [(0, 47), (1, 47)]);
}

#[doc = "Trace: FR-114-AC-8"]
#[test]
fn temporal_pull_memoizes_raw_cells_across_polarities_and_nested_residuals() {
    use DiscreteNodeKind::{Atom, Future, Not, Once, Or};
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property(
        &[
            Atom { slot: 0 },
            Not { operand: 0 },
            Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 0,
            },
            Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 2,
            },
            Or { left: 3, right: 1 },
        ],
        &[67],
        extent,
    );
    let cell_id = AtomCellIdentity::new(765);
    for cell in [
        AtomCell::Known(false),
        AtomCell::Missing(cell_id),
        AtomCell::Conflicting(cell_id),
    ] {
        for root in [program.positive_root(), program.negative_root()] {
            let answers = [(67, Ok(AtomAnswer::Cell(cell)))];
            let mut source = Reads::new(&answers);
            let ctx = context(extent, DistanceMode::Position);
            let visit = origin(TemporalClosure::Open);
            let actual = program
                .initial_pull_for_binding_cancellable(
                    root,
                    BINDING,
                    ctx,
                    visit,
                    &mut source,
                    BOUNDS,
                    &AtomicBool::new(false),
                )
                .unwrap();
            assert_eq!(
                actual,
                program
                    .initial_for_binding(root, BINDING, ctx, dense(visit, &[cell]), BOUNDS)
                    .unwrap(),
            );
            assert_eq!(source.keys(), [(0, 67)]);
        }
    }
}

#[doc = "Trace: FR-114-AC-8"]
#[test]
fn temporal_pull_skips_synthetic_cells_and_checks_preconditions_before_reads() {
    let extent = DiscreteExtent::Closed { last: 0 };
    let program = property(
        &[
            DiscreteNodeKind::Atom { slot: 0 },
            DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 0,
            },
        ],
        &[19],
        extent,
    );
    let visit = origin(TemporalClosure::Finite);
    let ctx = context(extent, DistanceMode::Position);
    let mut source = Reads::new(&[]);
    let run = |source: &mut Reads<'_>, limits, cancelled| {
        program.initial_pull_for_binding_cancellable(
            program.positive_root(),
            BINDING,
            ctx,
            visit,
            source,
            limits,
            &AtomicBool::new(cancelled),
        )
    };
    assert!(run(&mut source, BOUNDS, false).unwrap().is_empty());
    assert_eq!(
        run(&mut source, BOUNDS, true),
        Err(TemporalError::Cancelled.into())
    );
    assert_eq!(
        run(
            &mut source,
            TemporalLimits {
                max_work: 0,
                ..BOUNDS
            },
            false
        ),
        Err(TemporalError::WorkLimit.into()),
    );
    assert!(source.seen.is_empty());
}

#[doc = "Trace: FR-114-AC-8"]
#[test]
fn temporal_pull_rejects_a_partially_prepared_root_before_the_source_runs() {
    use DiscreteNodeKind::{And, Atom, Not};
    let extent = DiscreteExtent::Open { origin: 0 };
    let program = property(
        &[
            Atom { slot: 0 },
            Atom { slot: 1 },
            And { left: 0, right: 1 },
            Not { operand: 0 },
        ],
        &[17, 29],
        extent,
    );
    let incomplete_root = program
        .rows()
        .iter()
        .position(|row| matches!(row.kind, tl_mltl::discrete::TemporalFormulaKind::And { .. }))
        .and_then(|index| u64::try_from(index).ok())
        .expect("the alternate conjunction is compiled");
    let mut source = Reads::new(&[]);
    assert_eq!(
        program.initial_pull_for_binding_cancellable(
            incomplete_root,
            BINDING,
            context(extent, DistanceMode::Position),
            origin(TemporalClosure::Open),
            &mut source,
            BOUNDS,
            &AtomicBool::new(false),
        ),
        Err(TemporalError::InvalidProgramRow.into()),
    );
    assert!(source.seen.is_empty());
}

struct ClosingSource<'a> {
    atoms: Reads<'a>,
    position: u64,
    property: tl_mltl::PreparedPropertyKey,
    target: &'a tl_mltl::discrete::TemporalState,
    authorizations: usize,
}

impl TemporalAtoms for ClosingSource<'_> {
    type Error = String;

    fn read(&mut self, key: AtomCellKey) -> Result<AtomAnswer, Self::Error> {
        assert_eq!(
            self.authorizations, 1,
            "must authorize the loop before the read"
        );
        self.atoms.read(key)
    }
}

impl TemporalPullLoopAdmission for ClosingSource<'_> {
    fn admits(&mut self, scope: &TemporalPullLoopScope<'_>) -> bool {
        self.authorizations += 1;
        scope.target() == self.target
            && scope.binding() == BINDING
            && scope.property() == self.property
            && scope.closing_position() == self.position
            && scope.target_position() == 0
            && scope.context().distance == DistanceMode::Counted
            && !scope.counted_edge()
    }
}

struct DenseClosing;

impl TemporalLoopAdmission for DenseClosing {
    fn admits(&self, scope: &TemporalLoopScope<'_>) -> bool {
        assert_eq!(scope.closing_observation().atoms, [AtomCell::Known(false)]);
        true
    }
}

#[doc = "Trace: FR-114-AC-9"]
#[test]
fn temporal_pull_checked_loop_requires_the_exact_source_authority_before_reading() {
    let extent = DiscreteExtent::Open { origin: 0 };
    let formula = [
        DiscreteNodeKind::Atom { slot: 0 },
        DiscreteNodeKind::Future {
            interval: DiscreteInterval {
                start: 0,
                end: Some(0),
            },
            operand: 0,
        },
    ];
    let program = property(&formula, &[51], extent);
    let foreign = property(&formula, &[52], extent);
    assert_ne!(program.property_key(), foreign.property_key());
    let cells = [AtomCell::Known(false)];
    let initial = program
        .initial_for_binding(
            program.positive_root(),
            BINDING,
            context(extent, DistanceMode::Counted),
            dense(origin(TemporalClosure::Open), &cells),
            BOUNDS,
        )
        .unwrap();
    let target = &initial[0].state;
    let visit = TemporalVisit {
        position: 1,
        progressed: true,
        counted_edge: false,
        active: false,
        closure: TemporalClosure::Loop { target },
    };
    let answers = [(51, Ok(AtomAnswer::Cell(cells[0])))];
    let source = |position| ClosingSource {
        atoms: Reads::new(&answers),
        position,
        target,
        property: program.property_key(),
        authorizations: 0,
    };
    let mut stale = source(2);
    assert_eq!(
        program.advance_pull_checked_loop(BINDING, target, visit, &mut stale, BOUNDS, None),
        Err(TemporalError::InvalidClosure.into()),
    );
    assert_eq!(stale.authorizations, 1);
    assert!(stale.atoms.seen.is_empty());
    let mut owner = source(1);
    let foreign_initial = foreign
        .initial_for_binding(
            foreign.positive_root(),
            BINDING,
            context(extent, DistanceMode::Counted),
            dense(origin(TemporalClosure::Open), &cells),
            BOUNDS,
        )
        .unwrap();
    assert_eq!(
        program.advance_pull_checked_loop(
            BINDING,
            &foreign_initial[0].state,
            visit,
            &mut owner,
            BOUNDS,
            None,
        ),
        Err(TemporalError::PropertyMismatch.into()),
    );
    assert_eq!(
        program.advance_pull_checked_loop(
            BINDING,
            target,
            TemporalVisit {
                counted_edge: true,
                ..visit
            },
            &mut owner,
            BOUNDS,
            None,
        ),
        Err(TemporalError::InvalidClosure.into()),
    );
    assert_eq!(
        program.advance_pull_checked_loop(
            TemporalBindingIdentity::new(43),
            target,
            visit,
            &mut owner,
            BOUNDS,
            None,
        ),
        Err(TemporalError::BindingMismatch.into()),
    );
    assert_eq!(owner.authorizations, 0);
    assert!(owner.atoms.seen.is_empty());
    let pulled = program
        .advance_pull_checked_loop(BINDING, target, visit, &mut owner, BOUNDS, None)
        .unwrap();
    assert_eq!(owner.authorizations, 1);
    assert_eq!(owner.atoms.keys(), [(1, 51)]);
    assert!(pulled.iter().any(|transition| {
        transition.loop_target.as_ref() == Some(target) && !transition.marks.is_empty()
    }));
    assert_eq!(
        pulled,
        program
            .advance_checked_loop(
                BINDING,
                target,
                dense(visit, &cells),
                BOUNDS,
                &DenseClosing,
                None
            )
            .unwrap(),
    );
}
