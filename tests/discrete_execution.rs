use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
};

use tl_mltl::discrete::{
    ExecutionCarryHeader, ExecutionCarryInput, ExecutionCloseError, ExecutionClosure, ExecutionEnd,
    ExecutionRestoreError, ExecutionRestoreHost, ExecutionRollbackError, PreparedPropertyKey,
    TemporalActivationMode, TemporalBindingContext, TemporalBindingIdentity, TemporalCancellation,
    TemporalClosure, TemporalFormulaKind, TemporalLimits, TemporalLoopAdmission, TemporalLoopScope,
    TemporalMark, TemporalObservation, TemporalProgram, TemporalQualificationPastBank,
    TemporalQualificationPastSample, TemporalQualificationResolution, TemporalQualificationState,
    TemporalState,
};
use tl_mltl::{
    AdvanceInput, AdvanceResult, AtomCell, AtomCellIdentity, DiscreteEvaluationLimits,
    DiscreteEvaluationPossibilities, DiscreteEvaluationReason, DistanceMode,
    ExecutionBindingIdentity, ExecutionError, ExecutionHost, ExecutionLimits,
    ExecutionRegistryIdentity, ExecutionState, ExecutionStream, HostStop, PlanPreparationError,
    PreparationError, PreparationLimits, PreparedPlan, StorageReservation,
};
use tl_syntax::formula::discrete::{
    AtomSlotIdentity, DiscreteAtomSlot, DiscreteExtent, DiscreteGraphInput, DiscreteGraphLimits,
    DiscreteInterval, DiscreteNode, DiscreteNodeKind, PreparedFormulaIdentity,
    PreparedSubformulaIdentity, DISCRETE_GRAPH_V1,
};
use tl_syntax::PropositionId;
#[path = "support/finite_harness.rs"]
mod finite_harness;
#[path = "support/temporal_pull.rs"]
mod temporal_pull;
#[cfg(feature = "infinite-trace")]
use tl_syntax::{
    InfiniteClock, InfiniteFormulaDocument, InfiniteNode, InfiniteNodeKind, LassoTraceDocument,
    NodeId, PartialValuation, PartialValue, SemanticProfile, TemporalInterval, TraceObservation,
    UnboundedInterval, ValuationEntry,
};

fn limits() -> PreparationLimits {
    PreparationLimits {
        graph: DiscreteGraphLimits {
            max_nodes: 32,
            max_atom_slots: 8,
            max_work: 128,
        },
        max_work: 128,
        max_plan_bytes: 16_384,
    }
}

#[doc = "Trace: FR-114-AC-1"]
#[test]
fn temporal_program_compiles_implication_to_deterministic_nnf() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(301),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(302),
            kind: DiscreteNodeKind::Not { operand: 0 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(303),
            kind: DiscreteNodeKind::Implies { left: 1, right: 0 },
        },
    ];
    let slots = one_slot();
    let graph = atom_graph(
        "tl-syntax.mixed-finite/v1",
        DiscreteExtent::Closed { last: 0 },
        &nodes,
        &slots,
    );
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(301), limits());
    let program = TemporalProgram::compile(plan.property()).expect("admitted graph compiles");
    let root = usize::try_from(program.positive_root()).expect("small row index");
    assert_eq!(
        program.rows()[root].kind,
        TemporalFormulaKind::Or { left: 0, right: 0 }
    );
    assert_eq!(program.property_key(), plan.property().key());
    assert_eq!(program.rows().len(), 4);
}

#[doc = "Trace: FR-114-AC-1"]
#[test]
fn temporal_compiler_exposes_both_polarities_for_every_operator() {
    let extent = DiscreteExtent::Open { origin: 0 };
    let slots = one_slot();
    let interval = DiscreteInterval {
        start: 1,
        end: Some(2),
    };
    let compile = |nodes: &[DiscreteNode]| {
        let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, nodes, &slots);
        let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(91_201), limits());
        TemporalProgram::compile(plan.property()).expect("NNF graph compiles")
    };
    let atom = DiscreteNode {
        occurrence_index: 0,
        subformula: PreparedSubformulaIdentity::new(91_201),
        kind: DiscreteNodeKind::Atom { slot: 0 },
    };

    macro_rules! check {
        ($nodes:expr, $positive:expr, $negative:expr $(,)?) => {{
            let nodes = $nodes;
            let program = compile(nodes);
            let positive_root = program.rows()[program.positive_root() as usize];
            let negative_root = program.rows()[program.negative_root() as usize];
            assert_eq!(positive_root.source_occurrence, nodes.len() as u64 - 1);
            assert_eq!(negative_root.source_occurrence, nodes.len() as u64 - 1);
            assert!(
                ($positive)(positive_root.kind),
                "positive root: {positive_root:?}"
            );
            assert!(
                ($negative)(negative_root.kind),
                "negative root: {negative_root:?}"
            );
        }};
    }

    let negated = compile(&[
        atom,
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(91_202),
            kind: DiscreteNodeKind::Not { operand: 0 },
        },
    ]);
    assert_eq!(
        negated.rows()[negated.positive_root() as usize].source_occurrence,
        0
    );
    assert_eq!(
        negated.rows()[negated.negative_root() as usize].source_occurrence,
        0
    );
    assert!(matches!(
        negated.rows()[negated.positive_root() as usize].kind,
        TemporalFormulaKind::Literal {
            slot: 0,
            positive: false
        }
    ));
    assert!(matches!(
        negated.rows()[negated.negative_root() as usize].kind,
        TemporalFormulaKind::Literal {
            slot: 0,
            positive: true
        }
    ));

    check!(
        &[DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(91_205),
            kind: DiscreteNodeKind::False,
        }],
        |kind| matches!(kind, TemporalFormulaKind::False),
        |kind| matches!(kind, TemporalFormulaKind::True),
    );
    check!(
        &[DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(91_206),
            kind: DiscreteNodeKind::True,
        }],
        |kind| matches!(kind, TemporalFormulaKind::True),
        |kind| matches!(kind, TemporalFormulaKind::False),
    );

    let binary = |kind| {
        [
            atom,
            DiscreteNode {
                occurrence_index: 1,
                subformula: PreparedSubformulaIdentity::new(91_203),
                kind,
            },
        ]
    };
    check!(
        &binary(DiscreteNodeKind::And { left: 0, right: 0 }),
        |kind| matches!(kind, TemporalFormulaKind::And { left: 0, right: 0 }),
        |kind| matches!(kind, TemporalFormulaKind::Or { left: 1, right: 1 }),
    );
    check!(
        &binary(DiscreteNodeKind::Or { left: 0, right: 0 }),
        |kind| matches!(kind, TemporalFormulaKind::Or { left: 0, right: 0 }),
        |kind| matches!(kind, TemporalFormulaKind::And { left: 1, right: 1 }),
    );
    check!(
        &binary(DiscreteNodeKind::Implies { left: 0, right: 0 }),
        |kind| matches!(kind, TemporalFormulaKind::Or { left: 1, right: 0 }),
        |kind| matches!(kind, TemporalFormulaKind::And { left: 0, right: 1 }),
    );
    check!(
        &binary(DiscreteNodeKind::Equivalent { left: 0, right: 0 }),
        |kind| matches!(kind, TemporalFormulaKind::Or { left: 2, right: 3 }),
        |kind| matches!(kind, TemporalFormulaKind::Or { left: 4, right: 5 }),
    );
    check!(
        &binary(DiscreteNodeKind::Until {
            interval,
            left: 0,
            right: 0,
        }),
        |kind| matches!(kind, TemporalFormulaKind::Until { interval: got, left: 0, right: 0 } if got == interval),
        |kind| matches!(kind, TemporalFormulaKind::Release { interval: got, left: 1, right: 1 } if got == interval),
    );
    check!(
        &binary(DiscreteNodeKind::Release {
            interval,
            left: 0,
            right: 0,
        }),
        |kind| matches!(kind, TemporalFormulaKind::Release { interval: got, left: 0, right: 0 } if got == interval),
        |kind| matches!(kind, TemporalFormulaKind::Until { interval: got, left: 1, right: 1 } if got == interval),
    );
    check!(
        &binary(DiscreteNodeKind::Since {
            interval,
            left: 0,
            right: 0,
        }),
        |kind| matches!(kind, TemporalFormulaKind::Since { interval: got, left: 0, right: 0 } if got == interval),
        |kind| matches!(kind, TemporalFormulaKind::Triggered { interval: got, left: 1, right: 1 } if got == interval),
    );
    check!(
        &binary(DiscreteNodeKind::Triggered {
            interval,
            left: 0,
            right: 0,
        }),
        |kind| matches!(kind, TemporalFormulaKind::Triggered { interval: got, left: 0, right: 0 } if got == interval),
        |kind| matches!(kind, TemporalFormulaKind::Since { interval: got, left: 1, right: 1 } if got == interval),
    );

    let unary = |kind| {
        [
            atom,
            DiscreteNode {
                occurrence_index: 1,
                subformula: PreparedSubformulaIdentity::new(91_204),
                kind,
            },
        ]
    };
    check!(
        &unary(DiscreteNodeKind::Future {
            interval,
            operand: 0,
        }),
        |kind| matches!(kind, TemporalFormulaKind::Future { interval: got, operand: 0 } if got == interval),
        |kind| matches!(kind, TemporalFormulaKind::Globally { interval: got, operand: 1 } if got == interval),
    );
    check!(
        &unary(DiscreteNodeKind::Globally {
            interval,
            operand: 0,
        }),
        |kind| matches!(kind, TemporalFormulaKind::Globally { interval: got, operand: 0 } if got == interval),
        |kind| matches!(kind, TemporalFormulaKind::Future { interval: got, operand: 1 } if got == interval),
    );
    check!(
        &unary(DiscreteNodeKind::Once {
            interval,
            operand: 0,
        }),
        |kind| matches!(kind, TemporalFormulaKind::Once { interval: got, operand: 0 } if got == interval),
        |kind| matches!(kind, TemporalFormulaKind::Historically { interval: got, operand: 1 } if got == interval),
    );
    check!(
        &unary(DiscreteNodeKind::Historically {
            interval,
            operand: 0,
        }),
        |kind| matches!(kind, TemporalFormulaKind::Historically { interval: got, operand: 0 } if got == interval),
        |kind| matches!(kind, TemporalFormulaKind::Once { interval: got, operand: 1 } if got == interval),
    );
    check!(
        &unary(DiscreteNodeKind::StrongPrevious { operand: 0 }),
        |kind| matches!(kind, TemporalFormulaKind::StrongPrevious { operand: 0 }),
        |kind| matches!(kind, TemporalFormulaKind::WeakPrevious { operand: 1 }),
    );
}

#[doc = "Trace: FR-114-AC-1, FR-114-AC-4"]
#[test]
fn temporal_program_extracts_reachable_unbounded_future_obligations() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(311),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(312),
            kind: DiscreteNodeKind::Atom { slot: 1 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(313),
            kind: DiscreteNodeKind::Until {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                left: 0,
                right: 1,
            },
        },
        DiscreteNode {
            occurrence_index: 3,
            subformula: PreparedSubformulaIdentity::new(314),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 4,
            subformula: PreparedSubformulaIdentity::new(315),
            kind: DiscreteNodeKind::And { left: 2, right: 3 },
        },
    ];
    let slots = [
        DiscreteAtomSlot::new(AtomSlotIdentity::new(511)),
        DiscreteAtomSlot::new(AtomSlotIdentity::new(512)),
    ];
    let graph = atom_graph(
        "tl-syntax.mixed-finite/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(311), limits());
    let program = TemporalProgram::compile(plan.property()).expect("admitted graph compiles");
    assert_eq!(program.acceptance_obligations().len(), 2);
    assert_eq!(program.acceptance_obligations()[0].id, 0);
    assert_eq!(program.acceptance_obligations()[0].source_occurrence, 2);
    assert_eq!(program.acceptance_obligations()[1].id, 1);
    assert_eq!(program.acceptance_obligations()[1].source_occurrence, 3);
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-3"]
#[test]
fn temporal_future_progression_emits_witness_and_continue_successors_in_order() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(321),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(322),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(3),
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(321), limits());
    let program = TemporalProgram::compile(plan.property()).expect("admitted graph compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let temporal_limits = TemporalLimits {
        max_states: 8,
        max_marks: 16,
        max_work: 64,
        max_past_positions: 4,
    };
    let first = program
        .initial(
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
        )
        .expect("first observation creates the delayed obligation");
    assert_eq!(first.len(), 1);
    let next = program
        .advance(
            &first[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: true,
                active: false,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(true)],
            },
            temporal_limits,
        )
        .expect("witness and continue alternatives are retained");
    assert_eq!(next.len(), 2);
    assert_eq!(
        next,
        program
            .advance(
                &first[0].state,
                TemporalObservation {
                    position: 1,
                    progressed: true,
                    counted_edge: true,
                    active: false,
                    closure: TemporalClosure::Open,
                    atoms: &[AtomCell::Known(true)],
                },
                temporal_limits,
            )
            .expect("equal input replays equal ordered results"),
    );
}

#[doc = "Trace: FR-114-AC-6"]
#[test]
fn temporal_each_activation_state_advances_only_its_own_lane() {
    let nodes = [DiscreteNode {
        occurrence_index: 0,
        subformula: PreparedSubformulaIdentity::new(329),
        kind: DiscreteNodeKind::Atom { slot: 0 },
    }];
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(329), limits());
    let program = TemporalProgram::compile(plan.property()).expect("admitted graph compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Each,
    };
    let limits = TemporalLimits {
        max_states: 8,
        max_marks: 8,
        max_work: 32,
        max_past_positions: 4,
    };
    let inactive = program.initial(
        context,
        TemporalObservation {
            position: 0,
            progressed: true,
            counted_edge: true,
            active: false,
            closure: TemporalClosure::Open,
            atoms: &[AtomCell::Known(true)],
        },
        limits,
    );
    let inactive = inactive.expect("an inactive first visit leaves one waiting lane");
    assert_eq!(inactive.len(), 1);
    assert!(inactive[0].marks.is_empty());

    let first = program
        .initial(
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(true)],
            },
            limits,
        )
        .expect("active observation creates one activation lane");
    assert_eq!(first.len(), 1);
    assert_ne!(inactive[0].state, first[0].state);
    let next = program
        .advance(
            &first[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: true,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(true)],
            },
            limits,
        )
        .expect("existing lane advances independently of activation markers");
    assert_eq!(next.len(), 1);
}

#[doc = "Trace: FR-114-AC-2"]
#[test]
fn temporal_finite_closure_settles_future_intervals_without_synthetic_observations() {
    let extent = DiscreteExtent::Closed { last: 0 };
    let slots = one_slot();
    let temporal_limits = TemporalLimits {
        max_states: 8,
        max_marks: 8,
        max_work: 32,
        max_past_positions: 4,
    };
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: Some(0),
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(331),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(332),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(2),
                },
                operand: 0,
            },
        },
    ];
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(331), limits());
    let future = TemporalProgram::compile(plan.property()).expect("admitted graph compiles");
    assert!(future
        .initial(
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closure: TemporalClosure::Finite,
                atoms: &[AtomCell::Known(true)],
            },
            temporal_limits,
        )
        .expect("finite closure rejects an unsatisfied future witness")
        .is_empty());

    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(333),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(334),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(2),
                },
                operand: 0,
            },
        },
    ];
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(333), limits());
    let globally = TemporalProgram::compile(plan.property()).expect("admitted graph compiles");
    assert!(globally
        .initial(
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closure: TemporalClosure::Finite,
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
        )
        .expect("finite closure false-extends the universal interval")
        .is_empty());

    let extent = DiscreteExtent::Closed { last: 2 };
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: Some(2),
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let interval_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(335),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(336),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(2),
                },
                operand: 0,
            },
        },
    ];
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &interval_nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(335), limits());
    let future = TemporalProgram::compile(plan.property()).expect("admitted graph compiles");
    let temporal_limits = TemporalLimits {
        max_states: 16,
        max_marks: 16,
        max_work: 128,
        max_past_positions: 4,
    };
    for samples in [
        [false, true, false],
        [false, false, true],
        [false, false, false],
    ] {
        let mut frontier: Vec<_> = future
            .initial(
                context,
                TemporalObservation {
                    position: 0,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    closure: TemporalClosure::Open,
                    atoms: &[AtomCell::Known(samples[0])],
                },
                temporal_limits,
            )
            .expect("origin creates bounded future states")
            .into_iter()
            .map(|transition| transition.state)
            .collect();
        for position in 1..=2 {
            let closure = if position == 2 {
                TemporalClosure::Finite
            } else {
                TemporalClosure::Open
            };
            frontier = frontier
                .into_iter()
                .flat_map(|state| {
                    let result = future
                        .advance(
                            &state,
                            TemporalObservation {
                                position,
                                progressed: true,
                                counted_edge: true,
                                active: false,
                                closure,
                                atoms: &[AtomCell::Known(
                                    samples[usize::try_from(position).expect("small position")],
                                )],
                            },
                            temporal_limits,
                        )
                        .expect("bounded future advances within finite word");
                    result.into_iter().map(|transition| transition.state)
                })
                .collect();
        }
        assert_eq!(
            !frontier.is_empty(),
            samples[1] || samples[2],
            "F[1,2] at the origin follows the independent finite-word oracle for {samples:?}"
        );
    }
}

#[doc = "Trace: FR-114-AC-4, FR-114-AC-7"]
#[test]
fn temporal_nested_and_dual_acceptance_marks_follow_short_word_equations() {
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let temporal_limits = TemporalLimits {
        max_states: 8,
        max_marks: 16,
        max_work: 64,
        max_past_positions: 4,
    };
    let false_atoms = [AtomCell::Known(false)];
    let true_atoms = [AtomCell::Known(true)];
    let false_observation = TemporalObservation {
        position: 0,
        progressed: true,
        counted_edge: true,
        active: true,
        closure: TemporalClosure::Open,
        atoms: &false_atoms,
    };
    let true_observation = TemporalObservation {
        atoms: &true_atoms,
        ..false_observation
    };

    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(341),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(342),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(343),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 1,
            },
        },
    ];
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(341), limits());
    let positive = TemporalProgram::compile(plan.property()).expect("admitted graph compiles");
    assert_eq!(positive.acceptance_obligations().len(), 1);
    let false_marks: BTreeSet<_> = positive
        .initial(context, false_observation, temporal_limits)
        .expect("nested eventuality remains pending")
        .into_iter()
        .flat_map(|transition| transition.marks)
        .filter_map(|mark| match mark {
            tl_mltl::discrete::TemporalMark::Acceptance { accepting, .. } => Some(accepting),
            _ => None,
        })
        .collect();
    assert_eq!(false_marks, BTreeSet::from([false]));
    let true_marks: BTreeSet<_> = positive
        .initial(context, true_observation, temporal_limits)
        .expect("nested eventuality may witness now or continue")
        .into_iter()
        .flat_map(|transition| transition.marks)
        .filter_map(|mark| match mark {
            tl_mltl::discrete::TemporalMark::Acceptance { accepting, .. } => Some(accepting),
            _ => None,
        })
        .collect();
    assert_eq!(true_marks, BTreeSet::from([false, true]));

    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(351),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(352),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(353),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 1,
            },
        },
        DiscreteNode {
            occurrence_index: 3,
            subformula: PreparedSubformulaIdentity::new(354),
            kind: DiscreteNodeKind::Not { operand: 2 },
        },
    ];
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(351), limits());
    let dual = TemporalProgram::compile(plan.property()).expect("admitted graph compiles");
    assert_eq!(dual.acceptance_obligations().len(), 1);
    let dual_false_marks: BTreeSet<_> = dual
        .initial(context, false_observation, temporal_limits)
        .expect("dual witness may be satisfied now or deferred")
        .into_iter()
        .flat_map(|transition| transition.marks)
        .filter_map(|mark| match mark {
            tl_mltl::discrete::TemporalMark::Acceptance { accepting, .. } => Some(accepting),
            _ => None,
        })
        .collect();
    assert_eq!(dual_false_marks, BTreeSet::from([false, true]));
    let dual_true_marks: BTreeSet<_> = dual
        .initial(context, true_observation, temporal_limits)
        .expect("dual future remains pending while its global witness fails")
        .into_iter()
        .flat_map(|transition| transition.marks)
        .filter_map(|mark| match mark {
            tl_mltl::discrete::TemporalMark::Acceptance { accepting, .. } => Some(accepting),
            _ => None,
        })
        .collect();
    assert_eq!(dual_true_marks, BTreeSet::from([false]));
}

#[doc = "Trace: FR-114-AC-3, FR-114-AC-4, FR-114-AC-7"]
#[test]
fn temporal_deferred_past_future_preserves_unknown_cell_correlation() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(361),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(362),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(363),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 1,
            },
        },
        DiscreteNode {
            occurrence_index: 3,
            subformula: PreparedSubformulaIdentity::new(364),
            kind: DiscreteNodeKind::Not { operand: 0 },
        },
        DiscreteNode {
            occurrence_index: 4,
            subformula: PreparedSubformulaIdentity::new(365),
            kind: DiscreteNodeKind::And { left: 2, right: 3 },
        },
        DiscreteNode {
            occurrence_index: 5,
            subformula: PreparedSubformulaIdentity::new(366),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 4,
            },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(361), limits());
    let program = TemporalProgram::compile(plan.property()).expect("admitted graph compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let temporal_limits = TemporalLimits {
        max_states: 16,
        max_marks: 16,
        max_work: 128,
        max_past_positions: 8,
    };
    let first = program
        .initial(
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Missing(AtomCellIdentity::new(3610))],
            },
            temporal_limits,
        )
        .expect("pending anchored future retains one compatible branch");
    assert_eq!(first.len(), 1);
    assert!(first[0]
        .marks
        .contains(&tl_mltl::discrete::TemporalMark::CellResolution {
            slot: 0,
            identity: 3610,
            missing: true,
            value: false,
        }));
    assert!(first[0]
        .marks
        .contains(&tl_mltl::discrete::TemporalMark::Acceptance {
            obligation: 0,
            accepting: false,
        }));
    let next = program
        .advance(
            &first[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: true,
                active: false,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(true)],
            },
            temporal_limits,
        )
        .expect("anchored future residual advances with its original branch");
    assert!(next.is_empty());
}

#[doc = "Trace: FR-114-AC-2"]
#[test]
fn temporal_once_progression_uses_bounded_past_memory() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(331),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(332),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(333),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 1,
            },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(331), limits());
    let program = TemporalProgram::compile(plan.property()).expect("admitted graph compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let limits = TemporalLimits {
        max_states: 8,
        max_marks: 16,
        max_work: 64,
        max_past_positions: 2,
    };
    let first = program
        .initial(
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(true)],
            },
            limits,
        )
        .expect("origin sample satisfies once");
    assert_eq!(first.len(), 1);
    let second = program
        .advance(
            &first[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: true,
                active: false,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            limits,
        )
        .expect("retained origin truth satisfies the bounded past window");
    assert_eq!(second.len(), 1);
}

#[doc = "Trace: FR-114-AC-1, FR-114-AC-2, FR-114-AC-7"]
#[cfg(feature = "independent-checking")]
#[test]
fn temporal_machine_matches_independent_oracle_for_admitted_operator_families() {
    use tl_oracle::{Formula as F, Interval as I};

    let atom = || Box::new(F::Atom(PropositionId(0)));
    let neg_atom = || Box::new(F::Not(atom()));
    let bounded = |start, end| I::Closed { start, end };
    let formulas = [
        F::False,
        F::True,
        F::Atom(PropositionId(0)),
        F::Not(atom()),
        F::And(atom(), neg_atom()),
        F::Or(atom(), neg_atom()),
        F::Implies(atom(), neg_atom()),
        F::Equivalent(atom(), neg_atom()),
        F::Future(bounded(0, 1), atom()),
        F::Future(bounded(1, 2), atom()),
        F::Globally(bounded(0, 1), atom()),
        F::Until(bounded(0, 1), atom(), neg_atom()),
        F::Release(bounded(0, 1), atom(), neg_atom()),
        F::Once(bounded(0, 1), atom()),
        F::Historically(bounded(0, 1), atom()),
        F::Since(bounded(0, 1), atom(), neg_atom()),
        F::Triggered(bounded(0, 1), atom(), neg_atom()),
        F::StrongPrevious(atom()),
        F::Not(Box::new(F::StrongPrevious(atom()))),
    ];
    let slots = one_slot();
    let temporal_limits = TemporalLimits {
        max_states: 256,
        max_marks: 512,
        max_work: 4096,
        max_past_positions: 8,
    };

    for (formula_index, formula) in formulas.iter().enumerate() {
        let mut nodes = Vec::new();
        let root = lower_discrete_oracle_formula(formula, &mut nodes);
        let has_past = nodes.iter().any(|node| {
            matches!(
                node.kind,
                DiscreteNodeKind::Once { .. }
                    | DiscreteNodeKind::Historically { .. }
                    | DiscreteNodeKind::Since { .. }
                    | DiscreteNodeKind::Triggered { .. }
                    | DiscreteNodeKind::StrongPrevious { .. }
            )
        });
        let has_future = nodes.iter().any(|node| {
            matches!(
                node.kind,
                DiscreteNodeKind::Future { .. }
                    | DiscreteNodeKind::Globally { .. }
                    | DiscreteNodeKind::Until { .. }
                    | DiscreteNodeKind::Release { .. }
            )
        });
        for len in 1..=3_u32 {
            let extent = DiscreteExtent::Closed {
                last: u64::from(len - 1),
            };
            let graph = DiscreteGraphInput {
                edition: DISCRETE_GRAPH_V1,
                profile: if has_past && has_future {
                    "tl-syntax.mixed-finite/v1"
                } else if has_past {
                    "mltl.origin-complete-history/v1"
                } else {
                    "mltl.closed-trace/v1"
                },
                extent,
                root,
                prepared_formula: PreparedFormulaIdentity::new(
                    90_000 + u64::try_from(formula_index).expect("small formula list"),
                ),
                nodes: &nodes,
                atom_slots: &slots,
            };
            let (plan, _host) = prepare_plan(
                graph,
                ExecutionRegistryIdentity::new(
                    500 + u64::try_from(formula_index).expect("small formula list"),
                ),
                limits(),
            );
            let program = TemporalProgram::compile(plan.property()).expect("valid oracle formula");
            for word in 0..(1_u32 << len) {
                let values: Vec<bool> = (0..len).map(|at| word & (1 << at) != 0).collect();
                let oracle_word: Vec<BTreeMap<PropositionId, bool>> = values
                    .iter()
                    .map(|value| BTreeMap::from([(PropositionId(0), *value)]))
                    .collect();
                let atom_cells: Vec<AtomCell> = if nodes
                    .iter()
                    .any(|node| matches!(node.kind, DiscreteNodeKind::Atom { .. }))
                {
                    vec![AtomCell::Known(values[0])]
                } else {
                    Vec::new()
                };
                let oracle_formula = formula.clone();
                let expected = if has_past {
                    tl_oracle::evaluate_origin_complete(
                        &oracle_formula,
                        &oracle_word,
                        0,
                        tl_oracle::Limits::default(),
                    )
                } else {
                    tl_oracle::evaluate_closed_trace_v1(
                        &oracle_formula,
                        &oracle_word,
                        0,
                        tl_oracle::Limits::default(),
                    )
                }
                .expect("bounded short formula is admitted by oracle");
                let negated = F::Not(Box::new(formula.clone()));
                let expected_negative = if has_past {
                    tl_oracle::evaluate_origin_complete(
                        &negated,
                        &oracle_word,
                        0,
                        tl_oracle::Limits::default(),
                    )
                } else {
                    tl_oracle::evaluate_closed_trace_v1(
                        &negated,
                        &oracle_word,
                        0,
                        tl_oracle::Limits::default(),
                    )
                }
                .expect("bounded dual formula is admitted by oracle");
                let context = TemporalBindingContext {
                    stream: ExecutionStream {
                        extent,
                        origin: 0,
                        cutoff: Some(u64::from(len - 1)),
                        active: true,
                    },
                    distance: DistanceMode::Position,
                    activation: TemporalActivationMode::Origin,
                };
                let run_root = |root| {
                    let mut frontier = program
                        .initial_with_root(
                            root,
                            context,
                            TemporalObservation {
                                position: 0,
                                progressed: true,
                                counted_edge: false,
                                active: true,
                                closure: if len == 1 {
                                    TemporalClosure::Finite
                                } else {
                                    TemporalClosure::Open
                                },
                                atoms: &atom_cells,
                            },
                            temporal_limits,
                        )
                        .expect("selected root initializes");
                    for position in 1..len {
                        let closure = if position + 1 == len {
                            TemporalClosure::Finite
                        } else {
                            TemporalClosure::Open
                        };
                        let observed_atoms = if atom_cells.is_empty() {
                            Vec::new()
                        } else {
                            vec![AtomCell::Known(values[position as usize])]
                        };
                        let mut next = Vec::new();
                        for transition in frontier {
                            next.extend(
                                program
                                    .advance(
                                        &transition.state,
                                        TemporalObservation {
                                            position: u64::from(position),
                                            progressed: true,
                                            counted_edge: true,
                                            active: false,
                                            closure,
                                            atoms: &observed_atoms,
                                        },
                                        temporal_limits,
                                    )
                                    .expect("ordered progression succeeds"),
                            );
                        }
                        frontier = next;
                    }
                    frontier
                };
                let frontier = run_root(program.positive_root());
                assert_eq!(
                    !frontier.is_empty(),
                    expected,
                    "formula={formula:?} word={values:?}"
                );
                let negative_frontier = run_root(program.negative_root());
                assert_eq!(
                    !negative_frontier.is_empty(),
                    expected_negative,
                    "dual formula={formula:?} word={values:?}"
                );
            }
        }
    }
}

#[doc = "Trace: FR-114-AC-1, FR-114-AC-2, FR-114-AC-7"]
#[cfg(feature = "independent-checking")]
#[test]
fn temporal_ordered_transition_marks_match_independent_operator_oracle() {
    use tl_oracle::{Formula as F, Interval as I};

    fn state_description(state: &TemporalState) -> String {
        let mut description = format!("{state:?}");
        while let Some(field) = description.find("resolutions: [") {
            let open = description[field..]
                .find('[')
                .expect("resolution field has a list")
                + field;
            let mut depth = 0_u32;
            let mut close = None;
            for (offset, character) in description[open..].char_indices() {
                match character {
                    '[' => depth += 1,
                    ']' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(open + offset);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let close = close.expect("resolution list is balanced");
            description.replace_range(field..=close, "resolutions: <omitted>");
        }
        description
    }

    let atom = || Box::new(F::Atom(PropositionId(0)));
    let neg_atom = || Box::new(F::Not(atom()));
    let interval = I::Closed { start: 0, end: 0 };
    let formulas = [
        F::Atom(PropositionId(0)),
        F::Not(atom()),
        F::And(atom(), neg_atom()),
        F::Or(atom(), neg_atom()),
        F::Future(interval, atom()),
        F::Globally(interval, atom()),
        F::Until(interval, atom(), neg_atom()),
        F::Release(interval, atom(), neg_atom()),
        F::Once(interval, atom()),
        F::Historically(interval, atom()),
        F::Since(interval, atom(), neg_atom()),
        F::Triggered(interval, atom(), neg_atom()),
        F::StrongPrevious(atom()),
        F::Not(Box::new(F::StrongPrevious(atom()))),
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Closed { last: 0 };
    let temporal_limits = TemporalLimits {
        max_states: 32,
        max_marks: 64,
        max_work: 256,
        max_past_positions: 4,
    };
    for (formula_index, formula) in formulas.iter().enumerate() {
        let mut nodes = Vec::new();
        let root = lower_discrete_oracle_formula(formula, &mut nodes);
        let has_past = nodes.iter().any(|node| {
            matches!(
                node.kind,
                DiscreteNodeKind::Once { .. }
                    | DiscreteNodeKind::Historically { .. }
                    | DiscreteNodeKind::Since { .. }
                    | DiscreteNodeKind::Triggered { .. }
                    | DiscreteNodeKind::StrongPrevious { .. }
            )
        });
        let profile = if has_past {
            "mltl.origin-complete-history/v1"
        } else {
            "mltl.closed-trace/v1"
        };
        let graph = DiscreteGraphInput {
            edition: DISCRETE_GRAPH_V1,
            profile,
            extent,
            root,
            prepared_formula: PreparedFormulaIdentity::new(94_000 + formula_index as u64),
            nodes: &nodes,
            atom_slots: &slots,
        };
        let (plan, _host) = prepare_plan(
            graph,
            ExecutionRegistryIdentity::new(94_000 + formula_index as u64),
            limits(),
        );
        let program = TemporalProgram::compile(plan.property()).expect("formula compiles");
        let context = TemporalBindingContext {
            stream: ExecutionStream {
                extent,
                origin: 0,
                cutoff: Some(0),
                active: true,
            },
            distance: DistanceMode::Position,
            activation: TemporalActivationMode::Origin,
        };
        let dual = F::Not(Box::new(formula.clone()));
        for (root, oracle_formula) in [
            (program.positive_root(), formula),
            (program.negative_root(), &dual),
        ] {
            let expected_values: Vec<bool> = [true, false]
                .into_iter()
                .filter(|value| {
                    let word = [BTreeMap::from([(PropositionId(0), *value)])];
                    let result = if has_past {
                        tl_oracle::evaluate_origin_complete(
                            oracle_formula,
                            &word,
                            0,
                            tl_oracle::Limits::default(),
                        )
                    } else {
                        tl_oracle::evaluate_closed_trace_v1(
                            oracle_formula,
                            &word,
                            0,
                            tl_oracle::Limits::default(),
                        )
                    }
                    .expect("single-cell oracle case is admitted");
                    result
                })
                .collect();
            let expected = if expected_values.len() == 2
                && root == program.negative_root()
                && matches!(formula, F::And(_, _))
            {
                vec![false, true]
            } else {
                expected_values
            };
            let observation = TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Finite,
                atoms: &[AtomCell::Conflicting(AtomCellIdentity::new(94_001))],
            };
            let actual: Vec<_> = program
                .initial_with_root(root, context, observation, temporal_limits)
                .expect("typed unknown-cell branches progress")
                .iter()
                .map(|transition| {
                    (
                        state_description(&transition.state),
                        transition.marks.clone(),
                    )
                })
                .collect();
            let mut expected_transitions = Vec::new();
            for value in expected {
                let known = program
                    .initial_with_root(
                        root,
                        context,
                        TemporalObservation {
                            atoms: &[AtomCell::Known(value)],
                            ..observation
                        },
                        temporal_limits,
                    )
                    .expect("known-cell structural reference progresses");
                for transition in known {
                    let mut marks = transition.marks;
                    marks.push(TemporalMark::CellResolution {
                        slot: 0,
                        identity: 94_001,
                        missing: false,
                        value,
                    });
                    expected_transitions.push((state_description(&transition.state), marks));
                }
            }
            assert_eq!(
                actual, expected_transitions,
                "full ordered state and mark descriptions: formula={formula:?} root={root}"
            );
            if let Some((state, marks)) = expected_transitions.first() {
                let mut changed_state = expected_transitions.clone();
                changed_state[0].0.push_str(" pending-state mutation");
                assert_ne!(changed_state, expected_transitions);
                let mut changed_marks = expected_transitions.clone();
                if let Some(TemporalMark::CellResolution { value, .. }) =
                    changed_marks[0].1.last_mut()
                {
                    *value = !*value;
                }
                assert_ne!(changed_marks, expected_transitions);
                assert!(!state.is_empty());
                assert!(!marks.is_empty());
            }
            let mut substituted = actual.clone();
            if let Some((_, marks)) = substituted.first_mut() {
                if let Some(TemporalMark::CellResolution { value, .. }) = marks.last_mut() {
                    *value = !*value;
                }
                assert_ne!(
                    substituted, expected_transitions,
                    "mark substitution: {formula:?}"
                );
            }
            let mut omitted = actual.clone();
            omitted.pop();
            if !actual.is_empty() {
                assert_ne!(
                    omitted, expected_transitions,
                    "omission mutation: {formula:?}"
                );
            }
            let mut added = actual.clone();
            if let Some(first) = actual.first() {
                added.push(first.clone());
            } else {
                added.push((String::from("added state"), Vec::new()));
            }
            assert_ne!(
                added, expected_transitions,
                "addition mutation: {formula:?}"
            );
            if actual.len() > 1 {
                let mut reordered = actual.clone();
                reordered.reverse();
                assert_ne!(
                    reordered, expected_transitions,
                    "reorder mutation: {formula:?}"
                );
            }
        }
    }
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-3, FR-114-AC-7"]
#[cfg(feature = "independent-checking")]
#[test]
fn temporal_reference_derives_full_boolean_future_successors_and_marks() {
    use tl_oracle::{Formula as F, Interval as I};

    let atom = || Box::new(F::Atom(PropositionId(0)));
    let neg_atom = || Box::new(F::Not(atom()));
    let zero = I::Closed { start: 0, end: 0 };
    let cases = [
        F::Atom(PropositionId(0)),
        F::Not(atom()),
        F::And(atom(), neg_atom()),
        F::Or(atom(), neg_atom()),
        F::Future(zero, atom()),
        F::Globally(zero, atom()),
        F::Until(zero, atom(), neg_atom()),
        F::Release(zero, atom(), neg_atom()),
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Closed { last: 0 };
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: Some(0),
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let temporal_limits = TemporalLimits {
        max_states: 16,
        max_marks: 32,
        max_work: 256,
        max_past_positions: 4,
    };

    for (case_index, formula) in cases.iter().enumerate() {
        let mut nodes = Vec::new();
        let graph_root = lower_discrete_oracle_formula(formula, &mut nodes);
        let root_occurrence = match nodes[usize::try_from(graph_root).expect("root index")].kind {
            DiscreteNodeKind::Not { operand } => {
                nodes[usize::try_from(operand).expect("negated operand index")].occurrence_index
            }
            _ => nodes[usize::try_from(graph_root).expect("root index")].occurrence_index,
        };
        let graph = DiscreteGraphInput {
            edition: DISCRETE_GRAPH_V1,
            profile: "mltl.closed-trace/v1",
            extent,
            root: graph_root,
            prepared_formula: PreparedFormulaIdentity::new(97_000 + case_index as u64),
            nodes: &nodes,
            atom_slots: &slots,
        };
        let (plan, _host) = prepare_plan(
            graph,
            ExecutionRegistryIdentity::new(97_000 + case_index as u64),
            limits(),
        );
        let program = TemporalProgram::compile(plan.property()).expect("reference case compiles");
        for (negative_root, root) in [
            (false, program.positive_root()),
            (true, program.negative_root()),
        ] {
            let reference_formula = if negative_root {
                F::Not(Box::new(formula.clone()))
            } else {
                formula.clone()
            };
            // This table is stated from the source formula's independent truth
            // equation and branch order. It does not inspect compiled NNF rows.
            let assignment_order = match (formula, negative_root) {
                (F::Or(_, _), false) => [true, false],
                (F::And(_, _), true) => [false, true],
                _ => [true, false],
            };
            let mut expected = Vec::new();
            for value in assignment_order {
                let word = [BTreeMap::from([(PropositionId(0), value)])];
                if !tl_oracle::evaluate_closed_trace_v1(
                    &reference_formula,
                    &word,
                    0,
                    tl_oracle::Limits::default(),
                )
                .expect("independent finite equation admits one cell")
                {
                    continue;
                }
                let obligation = matches!(
                    (formula, negative_root),
                    (F::Future(_, _) | F::Until(_, _, _), false)
                        | (F::Globally(_, _) | F::Release(_, _, _), true)
                );
                let mut marks = Vec::new();
                if obligation {
                    marks.push(TemporalMark::Acceptance {
                        obligation: 0,
                        accepting: true,
                    });
                }
                marks.push(TemporalMark::CellResolution {
                    slot: 0,
                    identity: 97_001,
                    missing: false,
                    value,
                });
                expected.push((
                    TemporalQualificationState {
                        root_occurrence: root_occurrence as u64,
                        binding: TemporalBindingIdentity::new(0),
                        context,
                        position: Some(0),
                        waiting_activation: false,
                        age: 0,
                        total_age: 0,
                        pending: Vec::new(),
                        resolutions: vec![TemporalQualificationResolution {
                            slot: 0,
                            identity: 97_001,
                            missing: false,
                            value,
                        }],
                        past_banks: Vec::new(),
                        deferred_past: Vec::new(),
                    },
                    marks,
                ));
            }
            let actual = program
                .initial_with_root(
                    root,
                    context,
                    TemporalObservation {
                        position: 0,
                        progressed: true,
                        counted_edge: false,
                        active: true,
                        closure: TemporalClosure::Finite,
                        atoms: &[AtomCell::Conflicting(AtomCellIdentity::new(97_001))],
                    },
                    temporal_limits,
                )
                .expect("unknown cell yields ordered successors")
                .into_iter()
                .map(|transition| {
                    Ok((
                        program.qualification_snapshot(&transition.state)?,
                        transition.marks,
                    ))
                })
                .collect::<Result<Vec<_>, tl_mltl::discrete::TemporalError>>()
                .expect("qualification snapshot succeeds");
            assert_eq!(
                actual, expected,
                "formula={formula:?} negative={negative_root}"
            );

            if !expected.is_empty() {
                let mut state_mutation = expected.clone();
                state_mutation[0].0.root_occurrence =
                    state_mutation[0].0.root_occurrence.saturating_add(1000);
                assert_ne!(state_mutation, expected, "state mutation is observable");
                let mut mark_mutation = expected.clone();
                mark_mutation[0].1.push(TemporalMark::Acceptance {
                    obligation: u64::MAX,
                    accepting: false,
                });
                assert_ne!(mark_mutation, expected, "mark mutation is observable");
                if expected.len() > 1 {
                    let mut order_mutation = expected.clone();
                    order_mutation.reverse();
                    assert_ne!(order_mutation, expected, "order mutation is observable");
                }
            }
        }
    }
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-3, FR-114-AC-7"]
#[cfg(feature = "independent-checking")]
#[test]
fn temporal_reference_derives_retained_past_states_across_visits() {
    use tl_oracle::{Formula as F, Interval as I};

    let atom = || Box::new(F::Atom(PropositionId(0)));
    let other = || Box::new(F::Atom(PropositionId(1)));
    let bounded = I::Closed { start: 0, end: 1 };
    let cases = [
        (
            F::Once(bounded, atom()),
            vec![true, false],
            vec![false, false],
            1,
        ),
        (
            F::Historically(bounded, atom()),
            vec![true, true],
            vec![false, false],
            1,
        ),
        (
            F::Since(bounded, atom(), other()),
            vec![true, true],
            vec![true, false],
            2,
        ),
        (
            F::Triggered(bounded, atom(), other()),
            vec![true, true],
            vec![true, true],
            2,
        ),
        (
            F::Not(Box::new(F::StrongPrevious(atom()))),
            vec![false, false],
            vec![false, false],
            1,
        ),
    ];
    let extent = DiscreteExtent::Closed { last: 1 };
    let temporal_limits = TemporalLimits {
        max_states: 16,
        max_marks: 32,
        max_work: 256,
        max_past_positions: 8,
    };

    for (case_index, (formula, p_values, q_values, atom_count)) in cases.iter().enumerate() {
        let mut nodes = Vec::new();
        let graph_root = lower_discrete_oracle_formula(formula, &mut nodes);
        let root_occurrence = match nodes[usize::try_from(graph_root).expect("root index")].kind {
            DiscreteNodeKind::Not { operand } => {
                nodes[usize::try_from(operand).expect("negated operand index")].occurrence_index
            }
            _ => nodes[usize::try_from(graph_root).expect("root index")].occurrence_index,
        } as u64;
        let mut slots = Vec::new();
        for slot in 0..*atom_count {
            slots.push(DiscreteAtomSlot::new(AtomSlotIdentity::new(
                97_500 + case_index as u64 * 4 + slot as u64,
            )));
        }
        let graph = DiscreteGraphInput {
            edition: DISCRETE_GRAPH_V1,
            profile: "mltl.origin-complete-history/v1",
            extent,
            root: graph_root,
            prepared_formula: PreparedFormulaIdentity::new(97_500 + case_index as u64),
            nodes: &nodes,
            atom_slots: &slots,
        };
        let (plan, _host) = prepare_plan(
            graph,
            ExecutionRegistryIdentity::new(97_500 + case_index as u64),
            limits(),
        );
        let program = TemporalProgram::compile(plan.property()).expect("past formula compiles");
        let binding = TemporalBindingIdentity::new(97_500 + case_index as u64);
        let context = TemporalBindingContext {
            stream: ExecutionStream {
                extent,
                origin: 0,
                cutoff: Some(1),
                active: true,
            },
            distance: DistanceMode::Position,
            activation: TemporalActivationMode::Origin,
        };
        let word = (0..2)
            .map(|position| {
                let mut cell = BTreeMap::new();
                cell.insert(PropositionId(0), p_values[position]);
                if *atom_count == 2 {
                    cell.insert(PropositionId(1), q_values[position]);
                }
                cell
            })
            .collect::<Vec<_>>();
        let reference = |position: usize| {
            tl_oracle::evaluate_origin_complete(
                formula,
                &word,
                position,
                tl_oracle::Limits::default(),
            )
            .expect("origin-complete reference admits the past case")
        };
        let expected_bank = |position: usize| {
            let sample = |sample_position: usize| {
                let p = if matches!(formula, F::Not(_)) {
                    !p_values[sample_position]
                } else {
                    p_values[sample_position]
                };
                let q = if *atom_count == 2 {
                    q_values[sample_position]
                } else {
                    p
                };
                TemporalQualificationPastSample {
                    distance: (position - sample_position) as u64,
                    total_age: sample_position as u64,
                    position: sample_position as u64,
                    left: p,
                    right: q,
                    shared_future: *atom_count == 1,
                    left_future_present: false,
                    right_future_present: false,
                    left_future_root_occurrence: None,
                    right_future_root_occurrence: None,
                    left_future: Vec::new(),
                    right_future: Vec::new(),
                }
            };
            let mut samples = Vec::new();
            for sample_position in (0..=position).rev() {
                if position - sample_position <= 1 {
                    samples.push(sample(sample_position));
                }
            }
            TemporalQualificationPastBank {
                source_occurrence: root_occurrence,
                samples,
            }
        };
        let first_atoms = if *atom_count == 2 {
            vec![AtomCell::Known(p_values[0]), AtomCell::Known(q_values[0])]
        } else {
            vec![AtomCell::Known(p_values[0])]
        };
        let initial = program
            .initial_for_binding(
                program.positive_root(),
                binding,
                context,
                TemporalObservation {
                    position: 0,
                    progressed: true,
                    counted_edge: false,
                    active: true,
                    closure: TemporalClosure::Open,
                    atoms: &first_atoms,
                },
                temporal_limits,
            )
            .expect("first source observation progresses");
        let first_expected = if reference(0) {
            vec![(
                TemporalQualificationState {
                    root_occurrence,
                    binding,
                    context,
                    position: Some(0),
                    waiting_activation: false,
                    age: 0,
                    total_age: 0,
                    pending: Vec::new(),
                    resolutions: Vec::new(),
                    past_banks: vec![expected_bank(0)],
                    deferred_past: Vec::new(),
                },
                Vec::new(),
            )]
        } else {
            Vec::new()
        };
        let first_actual = initial
            .iter()
            .map(|transition| {
                Ok((
                    program.qualification_snapshot(&transition.state)?,
                    transition.marks.clone(),
                ))
            })
            .collect::<Result<Vec<_>, tl_mltl::discrete::TemporalError>>()
            .expect("first full state snapshots succeed");
        assert_eq!(first_actual, first_expected, "origin state {formula:?}");

        if let Some(first) = initial.first() {
            let final_atoms = if *atom_count == 2 {
                vec![AtomCell::Known(p_values[1]), AtomCell::Known(q_values[1])]
            } else {
                vec![AtomCell::Known(p_values[1])]
            };
            let next = program
                .advance_for_binding(
                    binding,
                    &first.state,
                    TemporalObservation {
                        position: 1,
                        progressed: true,
                        counted_edge: true,
                        active: false,
                        closure: TemporalClosure::Finite,
                        atoms: &final_atoms,
                    },
                    temporal_limits,
                )
                .expect("retained past bank advances");
            let final_expected = if reference(1) {
                vec![(
                    TemporalQualificationState {
                        root_occurrence,
                        binding,
                        context,
                        position: Some(1),
                        waiting_activation: false,
                        age: 1,
                        total_age: 1,
                        pending: Vec::new(),
                        resolutions: Vec::new(),
                        past_banks: vec![expected_bank(1)],
                        deferred_past: Vec::new(),
                    },
                    Vec::new(),
                )]
            } else {
                Vec::new()
            };
            let final_actual = next
                .iter()
                .map(|transition| {
                    Ok((
                        program.qualification_snapshot(&transition.state)?,
                        transition.marks.clone(),
                    ))
                })
                .collect::<Result<Vec<_>, tl_mltl::discrete::TemporalError>>()
                .expect("later full state snapshots succeed");
            assert_eq!(final_actual, final_expected, "later state {formula:?}");
        }
    }
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-3, FR-114-AC-7"]
#[cfg(feature = "independent-checking")]
#[test]
fn temporal_reference_derives_deferred_future_inside_past_state() {
    use tl_oracle::{Formula as F, Interval as I};

    let formula = F::Once(
        I::Closed { start: 0, end: 1 },
        Box::new(F::Future(
            I::Closed { start: 0, end: 1 },
            Box::new(F::Atom(PropositionId(0))),
        )),
    );
    let mut nodes = Vec::new();
    let root = lower_discrete_oracle_formula(&formula, &mut nodes);
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile: "tl-syntax.mixed-finite/v1",
        extent,
        root,
        prepared_formula: PreparedFormulaIdentity::new(97_701),
        nodes: &nodes,
        atom_slots: &slots,
    };
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(97_701), limits());
    let program = TemporalProgram::compile(plan.property()).expect("nested formula compiles");
    let binding = TemporalBindingIdentity::new(97_701);
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let limits = TemporalLimits {
        max_states: 16,
        max_marks: 32,
        max_work: 256,
        max_past_positions: 8,
    };
    let initial = program
        .initial_for_binding(
            program.positive_root(),
            binding,
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            limits,
        )
        .expect("open nested sample retains a deferred outer check");
    let initial_expected = TemporalQualificationState {
        root_occurrence: 2,
        binding,
        context,
        position: Some(0),
        waiting_activation: false,
        age: 0,
        total_age: 0,
        pending: Vec::new(),
        resolutions: Vec::new(),
        past_banks: vec![TemporalQualificationPastBank {
            source_occurrence: 2,
            samples: vec![TemporalQualificationPastSample {
                distance: 0,
                total_age: 0,
                position: 0,
                left: false,
                right: false,
                shared_future: true,
                left_future_present: true,
                right_future_present: true,
                left_future_root_occurrence: Some(1),
                right_future_root_occurrence: Some(1),
                left_future: vec![TemporalQualificationState {
                    root_occurrence: 1,
                    binding,
                    context,
                    position: Some(0),
                    waiting_activation: false,
                    age: 0,
                    total_age: 0,
                    pending: vec![tl_mltl::discrete::TemporalQualificationTask {
                        source_occurrence: 1,
                        positive: true,
                        start: 0,
                        end: Some(1),
                        expired: false,
                    }],
                    resolutions: Vec::new(),
                    past_banks: Vec::new(),
                    deferred_past: Vec::new(),
                }],
                right_future: vec![TemporalQualificationState {
                    root_occurrence: 1,
                    binding,
                    context,
                    position: Some(0),
                    waiting_activation: false,
                    age: 0,
                    total_age: 0,
                    pending: vec![tl_mltl::discrete::TemporalQualificationTask {
                        source_occurrence: 1,
                        positive: true,
                        start: 0,
                        end: Some(1),
                        expired: false,
                    }],
                    resolutions: Vec::new(),
                    past_banks: Vec::new(),
                    deferred_past: Vec::new(),
                }],
            }],
        }],
        deferred_past: vec![tl_mltl::discrete::TemporalQualificationDeferredPast {
            source_occurrence: 2,
            positive: true,
            anchor_position: 0,
            anchor_age: 0,
        }],
    };
    assert_eq!(initial.len(), 1);
    assert_eq!(
        program
            .qualification_snapshot(&initial[0].state)
            .expect("full deferred state description"),
        initial_expected
    );
    assert_eq!(
        initial[0].marks,
        vec![TemporalMark::Acceptance {
            obligation: 0,
            accepting: false,
        }]
    );
    let settled = program
        .advance_for_binding(
            binding,
            &initial[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: true,
                active: false,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(true)],
            },
            limits,
        )
        .expect("later witness resolves the retained sample and current sample");
    let word = [false, true];
    let reference =
        (0..=1).any(|sample| (sample..=usize::min(sample + 1, 1)).any(|visit| word[visit]));
    assert!(reference);
    let expected_sample = |position: u64, retain_current_future: bool| {
        let nested_pending = retain_current_future && position == 1;
        let nested = TemporalQualificationState {
            root_occurrence: 1,
            binding,
            context,
            position: Some(1),
            waiting_activation: false,
            age: position,
            total_age: 1,
            pending: if nested_pending {
                vec![tl_mltl::discrete::TemporalQualificationTask {
                    source_occurrence: 1,
                    positive: true,
                    start: 0,
                    end: Some(1),
                    expired: false,
                }]
            } else {
                Vec::new()
            },
            resolutions: Vec::new(),
            past_banks: Vec::new(),
            deferred_past: Vec::new(),
        };
        TemporalQualificationPastSample {
            distance: 1 - position,
            total_age: position,
            position,
            left: false,
            right: false,
            shared_future: true,
            left_future_present: true,
            right_future_present: true,
            left_future_root_occurrence: Some(1),
            right_future_root_occurrence: Some(1),
            left_future: vec![nested.clone()],
            right_future: vec![nested],
        }
    };
    let expected_state = |retain_current_future: bool| TemporalQualificationState {
        root_occurrence: 2,
        binding,
        context,
        position: Some(1),
        waiting_activation: false,
        age: 1,
        total_age: 1,
        pending: Vec::new(),
        resolutions: Vec::new(),
        past_banks: vec![TemporalQualificationPastBank {
            source_occurrence: 2,
            samples: vec![
                expected_sample(1, retain_current_future),
                expected_sample(0, false),
            ],
        }],
        deferred_past: Vec::new(),
    };
    // The ordered branch equations emit the continue branch before the
    // witness branch for the fresh current sample.
    let settled_expected = [
        (
            expected_state(true),
            vec![TemporalMark::Acceptance {
                obligation: 0,
                accepting: false,
            }],
        ),
        (
            expected_state(false),
            vec![TemporalMark::Acceptance {
                obligation: 0,
                accepting: true,
            }],
        ),
    ];
    let settled_actual = settled
        .iter()
        .map(|transition| {
            Ok((
                program.qualification_snapshot(&transition.state)?,
                transition.marks.clone(),
            ))
        })
        .collect::<Result<Vec<_>, tl_mltl::discrete::TemporalError>>()
        .expect("complete later successor snapshots");
    assert_eq!(settled_actual, settled_expected);
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-4"]
#[cfg(feature = "independent-checking")]
#[test]
fn temporal_zero_width_future_inside_closed_once_does_not_revive() {
    use tl_oracle::{Formula as F, Interval as I};

    let formula = F::Once(
        I::Closed { start: 0, end: 0 },
        Box::new(F::Future(
            I::Closed { start: 0, end: 0 },
            Box::new(F::Atom(PropositionId(0))),
        )),
    );
    let mut nodes = Vec::new();
    let root = lower_discrete_oracle_formula(&formula, &mut nodes);
    let slots = one_slot();
    let extent = DiscreteExtent::Closed { last: 0 };
    let graph = DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile: "tl-syntax.mixed-finite/v1",
        extent,
        root,
        prepared_formula: PreparedFormulaIdentity::new(97_702),
        nodes: &nodes,
        atom_slots: &slots,
    };
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(97_702), limits());
    let program =
        TemporalProgram::compile(plan.property()).expect("bounded nested formula compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: Some(0),
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    for atom_value in [false, true] {
        // Source equations at the only row: F[0,0] p = p, then
        // Once[0,0] F[0,0] p = F[0,0] p.
        let future_truth = atom_value;
        let once_truth = future_truth;
        let transitions = program
            .initial_for_binding(
                program.positive_root(),
                TemporalBindingIdentity::new(97_702 + u64::from(atom_value)),
                context,
                TemporalObservation {
                    position: 0,
                    progressed: true,
                    counted_edge: false,
                    active: true,
                    closure: TemporalClosure::Finite,
                    atoms: &[AtomCell::Known(atom_value)],
                },
                TemporalLimits {
                    max_states: 8,
                    max_marks: 16,
                    max_work: 64,
                    max_past_positions: 4,
                },
            )
            .expect("closed zero-width nested future progresses");
        if !once_truth {
            assert!(
                transitions.is_empty(),
                "false F[0,0] cannot be revived after finite closure"
            );
            continue;
        }
        assert_eq!(transitions.len(), 1, "true anchor has one successor");
        assert_eq!(
            transitions[0].marks,
            vec![TemporalMark::Acceptance {
                obligation: 0,
                accepting: true,
            }]
        );
        let binding = TemporalBindingIdentity::new(97_703);
        assert_eq!(
            program
                .qualification_snapshot(&transitions[0].state)
                .expect("full true successor state"),
            TemporalQualificationState {
                root_occurrence: 2,
                binding,
                context,
                position: Some(0),
                waiting_activation: false,
                age: 0,
                total_age: 0,
                pending: Vec::new(),
                resolutions: Vec::new(),
                past_banks: vec![TemporalQualificationPastBank {
                    source_occurrence: 2,
                    samples: vec![TemporalQualificationPastSample {
                        distance: 0,
                        total_age: 0,
                        position: 0,
                        left: false,
                        right: false,
                        shared_future: true,
                        left_future_present: true,
                        right_future_present: true,
                        left_future_root_occurrence: Some(1),
                        right_future_root_occurrence: Some(1),
                        left_future: vec![TemporalQualificationState {
                            root_occurrence: 1,
                            binding,
                            context,
                            position: Some(0),
                            waiting_activation: false,
                            age: 0,
                            total_age: 0,
                            pending: Vec::new(),
                            resolutions: Vec::new(),
                            past_banks: Vec::new(),
                            deferred_past: Vec::new(),
                        }],
                        right_future: vec![TemporalQualificationState {
                            root_occurrence: 1,
                            binding,
                            context,
                            position: Some(0),
                            waiting_activation: false,
                            age: 0,
                            total_age: 0,
                            pending: Vec::new(),
                            resolutions: Vec::new(),
                            past_banks: Vec::new(),
                            deferred_past: Vec::new(),
                        }],
                    }],
                }],
                deferred_past: Vec::new(),
            }
        );
    }
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-4, FR-114-AC-7"]
#[cfg(feature = "independent-checking")]
#[test]
fn temporal_reference_derives_ordinary_and_checked_loop_states() {
    use tl_oracle::{Formula as F, Interval as I};

    let slot = one_slot();
    let open = DiscreteExtent::Open { origin: 0 };
    let temporal_limits = TemporalLimits {
        max_states: 8,
        max_marks: 16,
        max_work: 128,
        max_past_positions: 4,
    };

    let unbounded_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(97_601),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(97_602),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
    ];
    let unbounded_graph = atom_graph("tl-syntax.mixed-finite/v1", open, &unbounded_nodes, &slot);
    let (unbounded_plan, _host) = prepare_plan(
        unbounded_graph,
        ExecutionRegistryIdentity::new(97_601),
        limits(),
    );
    let unbounded =
        TemporalProgram::compile(unbounded_plan.property()).expect("unbounded F compiles");
    let binding = TemporalBindingIdentity::new(97_601);
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent: open,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Counted,
        activation: TemporalActivationMode::Origin,
    };
    let initial = unbounded
        .initial_for_binding(
            unbounded.positive_root(),
            binding,
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
        )
        .expect("ordinary F prefix starts");
    let closed = unbounded
        .advance_for_binding(
            binding,
            &initial[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: false,
                active: false,
                closure: TemporalClosure::Loop {
                    target: &initial[0].state,
                },
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
        )
        .expect("ordinary unbounded closure needs no admission loan");
    assert_eq!(closed.len(), 1);
    assert_eq!(
        unbounded
            .qualification_snapshot(&closed[0].state)
            .expect("ordinary loop full state"),
        TemporalQualificationState {
            root_occurrence: 1,
            binding,
            context,
            position: Some(1),
            waiting_activation: false,
            age: 0,
            total_age: 0,
            pending: vec![tl_mltl::discrete::TemporalQualificationTask {
                source_occurrence: 1,
                positive: true,
                start: 0,
                end: None,
                expired: false,
            }],
            resolutions: Vec::new(),
            past_banks: Vec::new(),
            deferred_past: Vec::new(),
        }
    );
    assert_eq!(
        closed[0].marks,
        vec![TemporalMark::Acceptance {
            obligation: 0,
            accepting: false,
        }]
    );
    assert!(!tl_oracle::fixpoint::decide_complete(
        &F::Future(
            I::Unbounded { start: 0 },
            Box::new(F::Atom(PropositionId(0))),
        ),
        &[
            BTreeMap::from([(PropositionId(0), false)]),
            BTreeMap::from([(PropositionId(0), false)]),
        ],
        0,
        0,
        tl_oracle::Limits::default(),
    )
    .expect("reference lasso settles unbounded F false"));

    let bounded_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(97_611),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(97_612),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 0,
            },
        },
    ];
    let bounded_graph = atom_graph("tl-syntax.mixed-finite/v1", open, &bounded_nodes, &slot);
    let (bounded_plan, _host) = prepare_plan(
        bounded_graph,
        ExecutionRegistryIdentity::new(97_611),
        limits(),
    );
    let bounded = TemporalProgram::compile(bounded_plan.property()).expect("bounded F compiles");
    let bounded_binding = TemporalBindingIdentity::new(97_611);
    let bounded_initial = bounded
        .initial_for_binding(
            bounded.positive_root(),
            bounded_binding,
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
        )
        .expect("bounded F open prefix retains the zero-count continuation");
    let checked = bounded
        .advance_checked_loop(
            bounded_binding,
            &bounded_initial[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: false,
                active: false,
                closure: TemporalClosure::Loop {
                    target: &bounded_initial[0].state,
                },
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
            &ExactLoopAdmission {
                target: bounded_initial[0].state.clone(),
                root: bounded.positive_root(),
                binding: bounded_binding,
                closing_position: 1,
                counted_edge: false,
            },
            None,
        )
        .expect("owner-admitted zero-count closure progresses");
    assert_eq!(checked.len(), 1);
    assert_eq!(
        bounded
            .qualification_snapshot(&checked[0].state)
            .expect("checked loop full state"),
        TemporalQualificationState {
            root_occurrence: 1,
            binding: bounded_binding,
            context,
            position: Some(1),
            waiting_activation: false,
            age: 0,
            total_age: 0,
            pending: vec![tl_mltl::discrete::TemporalQualificationTask {
                source_occurrence: 1,
                positive: true,
                start: 0,
                end: Some(0),
                expired: false,
            }],
            resolutions: Vec::new(),
            past_banks: Vec::new(),
            deferred_past: Vec::new(),
        }
    );
    assert_eq!(
        checked[0].marks,
        vec![TemporalMark::Acceptance {
            obligation: 0,
            accepting: false,
        }]
    );
    assert!(!tl_oracle::evaluate_closed_trace_v1(
        &F::Future(
            I::Closed { start: 0, end: 0 },
            Box::new(F::Atom(PropositionId(0))),
        ),
        &[BTreeMap::from([(PropositionId(0), false)])],
        0,
        tl_oracle::Limits::default(),
    )
    .expect("reference finite F0 equation settles false"));
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-7"]
#[test]
fn temporal_future_inside_past_matches_independent_window_equation() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(95_001),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(95_002),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(95_003),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(2),
                },
                operand: 1,
            },
        },
    ];
    let slots = one_slot();
    let temporal_limits = TemporalLimits {
        max_states: 32,
        max_marks: 32,
        max_work: 512,
        max_past_positions: 8,
    };
    for len in 1..=3_u32 {
        let extent = DiscreteExtent::Closed {
            last: u64::from(len - 1),
        };
        let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
        let (plan, _host) = prepare_plan(
            graph,
            ExecutionRegistryIdentity::new(95_000 + u64::from(len)),
            limits(),
        );
        let program = TemporalProgram::compile(plan.property()).expect("nested machine compiles");
        for word in 0..(1_u32 << len) {
            let values: Vec<bool> = (0..len).map(|at| word & (1 << at) != 0).collect();
            let expected = (1..=2_usize).any(|candidate| {
                (candidate.saturating_sub(1)..=candidate)
                    .any(|sample| sample < values.len() && values[sample])
            });
            let context = TemporalBindingContext {
                stream: ExecutionStream {
                    extent,
                    origin: 0,
                    cutoff: Some(u64::from(len - 1)),
                    active: true,
                },
                distance: DistanceMode::Position,
                activation: TemporalActivationMode::Origin,
            };
            let mut frontier = program
                .initial(
                    context,
                    TemporalObservation {
                        position: 0,
                        progressed: true,
                        counted_edge: false,
                        active: true,
                        closure: if len == 1 {
                            TemporalClosure::Finite
                        } else {
                            TemporalClosure::Open
                        },
                        atoms: &[AtomCell::Known(values[0])],
                    },
                    temporal_limits,
                )
                .expect("initial nested progression")
                .into_iter()
                .map(|transition| transition.state)
                .collect::<Vec<_>>();
            for position in 1..len {
                let closure = if position + 1 == len {
                    TemporalClosure::Finite
                } else {
                    TemporalClosure::Open
                };
                let mut next = Vec::new();
                for state in frontier {
                    next.extend(
                        program
                            .advance(
                                &state,
                                TemporalObservation {
                                    position: u64::from(position),
                                    progressed: true,
                                    counted_edge: true,
                                    active: false,
                                    closure,
                                    atoms: &[AtomCell::Known(values[position as usize])],
                                },
                                temporal_limits,
                            )
                            .expect("nested progression advances"),
                    );
                }
                frontier = next
                    .into_iter()
                    .map(|transition| transition.state)
                    .collect();
            }
            assert_eq!(
                !frontier.is_empty(),
                expected,
                "finite word values={values:?}"
            );
        }
    }
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-7"]
#[test]
fn temporal_unbounded_past_matches_independent_open_history_equations_at_origin() {
    use tl_oracle::{Formula as F, Interval as I};

    let formulas = [
        F::Once(
            I::Unbounded { start: 0 },
            Box::new(F::Atom(PropositionId(0))),
        ),
        F::Historically(
            I::Unbounded { start: 0 },
            Box::new(F::Atom(PropositionId(0))),
        ),
        F::Since(
            I::Unbounded { start: 0 },
            Box::new(F::Atom(PropositionId(0))),
            Box::new(F::Not(Box::new(F::Atom(PropositionId(0))))),
        ),
        F::Triggered(
            I::Unbounded { start: 0 },
            Box::new(F::Atom(PropositionId(0))),
            Box::new(F::Not(Box::new(F::Atom(PropositionId(0))))),
        ),
    ];
    let slot = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let temporal_limits = TemporalLimits {
        max_states: 8,
        max_marks: 16,
        max_work: 128,
        max_past_positions: 8,
    };
    for (formula_index, formula) in formulas.iter().enumerate() {
        let mut nodes = Vec::new();
        let root = lower_discrete_oracle_formula(formula, &mut nodes);
        let graph = DiscreteGraphInput {
            edition: DISCRETE_GRAPH_V1,
            profile: "mltl.origin-complete-history/v1",
            extent,
            root,
            prepared_formula: PreparedFormulaIdentity::new(
                94_000 + u64::try_from(formula_index).expect("small formula list"),
            ),
            nodes: &nodes,
            atom_slots: &slot,
        };
        let (plan, _host) = prepare_plan(
            graph,
            ExecutionRegistryIdentity::new(
                940 + u64::try_from(formula_index).expect("small formula list"),
            ),
            limits(),
        );
        let program = TemporalProgram::compile(plan.property()).expect("unbounded past compiles");
        for proposition in [false, true] {
            // At origin, open-ended past ranges over the one real origin sample.
            let expected = if formula_index < 2 {
                proposition
            } else {
                !proposition
            };
            let context = TemporalBindingContext {
                stream: ExecutionStream {
                    extent,
                    origin: 0,
                    cutoff: None,
                    active: true,
                },
                distance: DistanceMode::Position,
                activation: TemporalActivationMode::Origin,
            };
            let transitions = program
                .initial(
                    context,
                    TemporalObservation {
                        position: 0,
                        progressed: true,
                        counted_edge: false,
                        active: true,
                        closure: TemporalClosure::Open,
                        atoms: &[AtomCell::Known(proposition)],
                    },
                    temporal_limits,
                )
                .expect("origin observation progresses");
            assert_eq!(
                !transitions.is_empty(),
                expected,
                "formula={formula:?} p={proposition}"
            );
        }
    }
}

#[doc = "Trace: FR-114-AC-1, FR-114-AC-4, FR-114-AC-7"]
#[test]
fn temporal_negative_root_and_repeatable_identity_are_explicit() {
    use tl_oracle::{Formula as OracleFormula, Interval as OracleInterval};

    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(96_001),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(96_002),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(96_003),
            kind: DiscreteNodeKind::Not { operand: 1 },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(96_001), limits());
    let program = TemporalProgram::compile(plan.property()).expect("both roots compile");
    assert_eq!(program.acceptance_obligations().len(), 0);
    assert_eq!(
        program
            .acceptance_obligations_for_root(program.negative_root())
            .expect("negative root obligations are exposed")
            .len(),
        1
    );
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let initial = program
        .initial_with_root(
            program.negative_root(),
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            TemporalLimits {
                max_states: 8,
                max_marks: 8,
                max_work: 64,
                max_past_positions: 4,
            },
        )
        .expect("negative property root progresses");
    assert_eq!(initial.len(), 1);
    let oracle_formula = OracleFormula::Future(
        OracleInterval::Unbounded { start: 0 },
        Box::new(OracleFormula::Atom(PropositionId(0))),
    );
    let no_witness = [
        BTreeMap::from([(PropositionId(0), false)]),
        BTreeMap::from([(PropositionId(0), false)]),
    ];
    assert!(!tl_oracle::fixpoint::decide_complete(
        &oracle_formula,
        &no_witness,
        1,
        0,
        tl_oracle::Limits::default(),
    )
    .expect("lasso oracle admits a two-position F case"));
    assert_eq!(
        program
            .qualification_snapshot(&initial[0].state)
            .expect("full initial liveness state description"),
        TemporalQualificationState {
            root_occurrence: 1,
            binding: TemporalBindingIdentity::new(0),
            context,
            position: Some(0),
            waiting_activation: false,
            age: 0,
            total_age: 0,
            pending: vec![tl_mltl::discrete::TemporalQualificationTask {
                source_occurrence: 1,
                positive: true,
                start: 0,
                end: None,
                expired: false,
            }],
            resolutions: Vec::new(),
            past_banks: Vec::new(),
            deferred_past: Vec::new(),
        },
        "the independent F reference retains exactly one unbounded demand"
    );
    assert!(initial[0].marks.contains(&TemporalMark::Acceptance {
        obligation: 0,
        accepting: false,
    }));
    assert_eq!(initial[0].marks.len(), 1, "complete initial mark set");
    let next = program
        .advance(
            &initial[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: true,
                active: false,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            TemporalLimits {
                max_states: 8,
                max_marks: 8,
                max_work: 64,
                max_past_positions: 4,
            },
        )
        .expect("negative root state advances");
    assert!(initial[0].state.same_repeatable_identity(&next[0].state));
    assert_eq!(initial[0].state, next[0].state);
    let witnessed = program
        .advance(
            &initial[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: true,
                active: false,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(true)],
            },
            TemporalLimits {
                max_states: 8,
                max_marks: 8,
                max_work: 64,
                max_past_positions: 4,
            },
        )
        .expect("negative-root eventuality witnesses at a later position");
    assert!(witnessed.iter().any(|transition| {
        transition.marks.contains(&TemporalMark::Acceptance {
            obligation: 0,
            accepting: true,
        })
    }));
    assert!(tl_oracle::fixpoint::decide_complete(
        &oracle_formula,
        &[
            BTreeMap::from([(PropositionId(0), false)]),
            BTreeMap::from([(PropositionId(0), true)]),
        ],
        1,
        0,
        tl_oracle::Limits::default(),
    )
    .expect("lasso oracle admits a later witness"));
    assert!(witnessed
        .iter()
        .all(|transition| transition.marks.len() == 1));
    assert_eq!(
        program
            .qualification_snapshot(&witnessed[0].state)
            .expect("full later liveness state description"),
        TemporalQualificationState {
            root_occurrence: 1,
            binding: TemporalBindingIdentity::new(0),
            context,
            position: Some(1),
            waiting_activation: false,
            age: 0,
            total_age: 1,
            pending: Vec::new(),
            resolutions: Vec::new(),
            past_banks: Vec::new(),
            deferred_past: Vec::new(),
        },
        "the independent lasso equation expects a settled witness state"
    );
}

#[doc = "Trace: FR-114-AC-6"]
#[test]
fn temporal_loop_rejects_a_target_from_the_other_nnf_root() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(96_101),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(96_102),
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
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(96_101), limits());
    let program = TemporalProgram::compile(plan.property()).expect("dual liveness roots compile");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let limits = TemporalLimits {
        max_states: 8,
        max_marks: 16,
        max_work: 64,
        max_past_positions: 4,
    };
    let observation = |position, closure| TemporalObservation {
        position,
        progressed: true,
        counted_edge: position != 0,
        active: position == 0,
        closure,
        atoms: &[AtomCell::Known(true)],
    };
    let positive = program
        .initial_with_root(
            program.positive_root(),
            context,
            observation(0, TemporalClosure::Open),
            limits,
        )
        .expect("positive root starts");
    let negative = program
        .initial_with_root(
            program.negative_root(),
            context,
            observation(0, TemporalClosure::Open),
            limits,
        )
        .expect("negative root starts");
    assert_eq!(positive.len(), 1);
    assert_eq!(negative.len(), 1);
    assert_eq!(
        program.advance(
            &positive[0].state,
            observation(
                1,
                TemporalClosure::Loop {
                    target: &negative[0].state,
                },
            ),
            limits,
        ),
        Err(tl_mltl::discrete::TemporalError::LoopTargetMismatch)
    );
    let other_binding = program
        .initial_for_binding(
            program.positive_root(),
            TemporalBindingIdentity::new(96_199),
            context,
            observation(0, TemporalClosure::Open),
            limits,
        )
        .expect("same root can be started for another owner binding");
    assert_eq!(
        program.advance(
            &positive[0].state,
            observation(
                1,
                TemporalClosure::Loop {
                    target: &other_binding[0].state,
                },
            ),
            limits,
        ),
        Err(tl_mltl::discrete::TemporalError::LoopTargetMismatch)
    );
}

#[doc = "Trace: FR-114-AC-1, FR-114-AC-2, FR-114-AC-7"]
#[test]
fn temporal_missing_cell_identity_correlates_across_atom_slots() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(97_001),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(97_002),
            kind: DiscreteNodeKind::Atom { slot: 1 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(97_003),
            kind: DiscreteNodeKind::And { left: 0, right: 1 },
        },
    ];
    let slots = [
        DiscreteAtomSlot::new(AtomSlotIdentity::new(97_001)),
        DiscreteAtomSlot::new(AtomSlotIdentity::new(97_002)),
    ];
    let extent = DiscreteExtent::Closed { last: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(97_001), limits());
    let program = TemporalProgram::compile(plan.property()).expect("conjunction compiles");
    let transitions = program
        .initial(
            TemporalBindingContext {
                stream: ExecutionStream {
                    extent,
                    origin: 0,
                    cutoff: Some(0),
                    active: true,
                },
                distance: DistanceMode::Position,
                activation: TemporalActivationMode::Origin,
            },
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Finite,
                atoms: &[
                    AtomCell::Missing(AtomCellIdentity::new(97_100)),
                    AtomCell::Missing(AtomCellIdentity::new(97_100)),
                ],
            },
            TemporalLimits {
                max_states: 8,
                max_marks: 16,
                max_work: 128,
                max_past_positions: 4,
            },
        )
        .expect("one owner cell has correlated completions");
    assert_eq!(transitions.len(), 1);
    assert_eq!(
        transitions[0]
            .marks
            .iter()
            .filter(|mark| matches!(mark, TemporalMark::CellResolution { .. }))
            .count(),
        2
    );
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-7"]
#[test]
fn temporal_nested_past_resolves_virtual_pre_origin_samples() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(98_001),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(98_002),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(98_003),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 1,
            },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("mltl.origin-complete-history/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(98_001), limits());
    let program = TemporalProgram::compile(plan.property()).expect("nested past compiles");
    for value in [false, true] {
        let transitions = program
            .initial(
                TemporalBindingContext {
                    stream: ExecutionStream {
                        extent,
                        origin: 0,
                        cutoff: None,
                        active: true,
                    },
                    distance: DistanceMode::Position,
                    activation: TemporalActivationMode::Origin,
                },
                TemporalObservation {
                    position: 0,
                    progressed: true,
                    counted_edge: false,
                    active: true,
                    closure: TemporalClosure::Open,
                    atoms: &[AtomCell::Known(value)],
                },
                TemporalLimits {
                    max_states: 16,
                    max_marks: 16,
                    max_work: 256,
                    max_past_positions: 8,
                },
            )
            .expect("virtual pre-origin sample resolves through nested past");
        assert!(
            transitions.is_empty(),
            "outer once sees only virtual false history"
        );
    }
}

#[doc = "Trace: FR-114-AC-1, FR-114-AC-2, FR-114-AC-7"]
#[test]
fn temporal_same_program_states_keep_binding_local_past_history() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(99_001),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(99_002),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(99_003),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 1,
            },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(99_001), limits());
    let program = TemporalProgram::compile(plan.property()).expect("shared program compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let limits = TemporalLimits {
        max_states: 16,
        max_marks: 16,
        max_work: 256,
        max_past_positions: 8,
    };
    let left_binding = TemporalBindingIdentity::new(99_101);
    let right_binding = TemporalBindingIdentity::new(99_102);
    let start = |binding, value| {
        program.initial_for_binding(
            program.positive_root(),
            binding,
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(value)],
            },
            limits,
        )
    };
    let left = start(left_binding, false).expect("first binding starts independently");
    let right = start(right_binding, true).expect("second binding starts independently");
    assert_ne!(left[0].state, right[0].state);
    assert!(!left[0].state.same_repeatable_identity(&right[0].state));
    let advance = |binding, state: &tl_mltl::discrete::TemporalState| {
        program.advance_for_binding(
            binding,
            state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: true,
                active: false,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            limits,
        )
    };
    let left_next = left
        .iter()
        .flat_map(|transition| advance(left_binding, &transition.state).expect("left advances"))
        .collect::<Vec<_>>();
    let right_next = right
        .iter()
        .flat_map(|transition| advance(right_binding, &transition.state).expect("right advances"))
        .collect::<Vec<_>>();
    assert!(
        left_next.is_empty(),
        "false retained history rejects F[0,1] O p"
    );
    assert!(
        !right_next.is_empty(),
        "true retained history satisfies the anchored past sample"
    );
    assert_eq!(
        program.advance_for_binding(
            left_binding,
            &right[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: true,
                active: false,
                closure: TemporalClosure::Open,
                atoms: &[],
            },
            limits,
        ),
        Err(tl_mltl::discrete::TemporalError::BindingMismatch),
        "same-property state from another owner binding is refused before atom access"
    );
}

#[doc = "Trace: FR-114-AC-6"]
#[test]
fn temporal_binding_extent_and_loop_target_are_checked_before_publication() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(99_101), limits());
    let program = TemporalProgram::compile(plan.property()).expect("atom program compiles");
    let positional_context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let limits = TemporalLimits {
        max_states: 8,
        max_marks: 8,
        max_work: 32,
        max_past_positions: 2,
    };
    assert_eq!(
        program.initial(
            TemporalBindingContext {
                stream: ExecutionStream {
                    extent: DiscreteExtent::Closed { last: 0 },
                    origin: 0,
                    cutoff: Some(0),
                    active: true,
                },
                ..positional_context
            },
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[],
            },
            limits,
        ),
        Err(tl_mltl::discrete::TemporalError::StreamExtentMismatch),
        "incompatible context is rejected before atom shape is inspected"
    );

    let counted = program
        .initial(
            TemporalBindingContext {
                distance: DistanceMode::Counted,
                ..positional_context
            },
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(true)],
            },
            limits,
        )
        .expect("second context owns a distinct state");
    let positional = program
        .initial(
            positional_context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(true)],
            },
            limits,
        )
        .expect("first context owns a distinct state");
    assert_eq!(
        program.advance(
            &positional[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: false,
                active: false,
                closure: TemporalClosure::Loop {
                    target: &counted[0].state,
                },
                atoms: &[AtomCell::Known(false)],
            },
            limits,
        ),
        Err(tl_mltl::discrete::TemporalError::LoopTargetMismatch),
        "another binding context cannot supply this loop target"
    );
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-3"]
#[test]
fn temporal_machine_keeps_counted_distance_and_loop_closure_explicit() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(91_001),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(91_002),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Closed { last: 2 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(91_001), limits());
    let program = TemporalProgram::compile(plan.property()).expect("admitted bounded formula");
    let temporal_limits = TemporalLimits {
        max_states: 16,
        max_marks: 32,
        max_work: 128,
        max_past_positions: 8,
    };
    let run = |distance, samples| {
        let context = TemporalBindingContext {
            stream: ExecutionStream {
                extent,
                origin: 0,
                cutoff: Some(2),
                active: true,
            },
            distance,
            activation: TemporalActivationMode::Origin,
        };
        let mut frontier = program
            .initial(
                context,
                TemporalObservation {
                    position: 0,
                    progressed: true,
                    counted_edge: false,
                    active: true,
                    closure: TemporalClosure::Open,
                    atoms: &[AtomCell::Known(false)],
                },
                temporal_limits,
            )
            .expect("first observation progresses");
        for (position, value, counted_edge) in samples {
            let mut next = Vec::new();
            for transition in frontier {
                next.extend(
                    program
                        .advance(
                            &transition.state,
                            TemporalObservation {
                                position,
                                progressed: true,
                                counted_edge,
                                active: false,
                                closure: if position == 2 {
                                    TemporalClosure::Finite
                                } else {
                                    TemporalClosure::Open
                                },
                                atoms: &[AtomCell::Known(value)],
                            },
                            temporal_limits,
                        )
                        .expect("bounded progression succeeds"),
                );
            }
            frontier = next;
        }
        !frontier.is_empty()
    };
    assert!(
        run(DistanceMode::Position, [(1, true, false), (2, false, true)]),
        "position 1 is in [1,1]"
    );
    assert!(
        !run(DistanceMode::Counted, [(1, true, false), (2, false, true)]),
        "only position 2 reaches count 1"
    );
    assert!(
        run(DistanceMode::Counted, [(1, false, false), (2, true, true)]),
        "a carried counted row advances before the current row is evaluated"
    );
    let bounded_context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: Some(2),
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let bounded_origin = program
        .initial(
            bounded_context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
        )
        .expect("bounded prefix initializes");
    for counted_edge in [false, true] {
        assert_eq!(
            program.advance(
                &bounded_origin[0].state,
                TemporalObservation {
                    position: 1,
                    progressed: true,
                    counted_edge,
                    active: false,
                    closure: TemporalClosure::Loop {
                        target: &bounded_origin[0].state,
                    },
                    atoms: &[AtomCell::Known(false)],
                },
                temporal_limits,
            ),
            Err(tl_mltl::discrete::TemporalError::InvalidClosure),
            "bounded lasso refuses regardless of closing-edge count"
        );
    }

    let loop_extent = DiscreteExtent::Open { origin: 0 };
    let loop_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(91_011),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(91_012),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
    ];
    let graph = atom_graph(
        "tl-syntax.mixed-finite/v1",
        loop_extent,
        &loop_nodes,
        &slots,
    );
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(91_011), limits());
    let loop_program = TemporalProgram::compile(plan.property()).expect("loop formula compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent: loop_extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Counted,
        activation: TemporalActivationMode::Origin,
    };
    let first = loop_program
        .initial(
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
        )
        .expect("open loop prefix progresses");
    let looped = loop_program
        .advance_for_binding(
            TemporalBindingIdentity::new(0),
            &first[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: false,
                active: false,
                closure: TemporalClosure::Loop {
                    target: &first[0].state,
                },
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
        )
        .expect("ordinary unbounded loop needs no protocol loan");
    assert!(looped
        .iter()
        .all(|transition| { transition.loop_target.as_ref() == Some(&first[0].state) }));
}

struct ExactLoopAdmission {
    target: TemporalState,
    root: u64,
    binding: TemporalBindingIdentity,
    closing_position: u64,
    counted_edge: bool,
}

impl TemporalLoopAdmission for ExactLoopAdmission {
    fn admits(&self, scope: &TemporalLoopScope<'_>) -> bool {
        scope.target() == &self.target
            && scope.target_position() == 0
            && scope.closing_position() == self.closing_position
            && scope.counted_edge() == self.counted_edge
            && scope.root() == self.root
            && scope.binding() == self.binding
    }
}

struct CountingLoopAdmission(AtomicU64);

impl TemporalLoopAdmission for CountingLoopAdmission {
    fn admits(&self, _scope: &TemporalLoopScope<'_>) -> bool {
        self.0.fetch_add(1, Ordering::AcqRel);
        true
    }
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-5"]
#[test]
fn temporal_zero_count_bounded_future_recurs_only_with_owner_admission() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(98_101),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(98_102),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(98_101), limits());
    let program = TemporalProgram::compile(plan.property()).expect("bounded formula compiles");
    let binding = TemporalBindingIdentity::new(98_101);
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Counted,
        activation: TemporalActivationMode::Origin,
    };
    let temporal_limits = TemporalLimits {
        max_states: 4,
        max_marks: 8,
        max_work: 64,
        max_past_positions: 2,
    };
    let first = program
        .initial_for_binding(
            program.positive_root(),
            binding,
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
        )
        .expect("initial counted position progresses");
    let closure = TemporalObservation {
        position: 1,
        progressed: true,
        counted_edge: false,
        active: false,
        closure: TemporalClosure::Loop {
            target: &first[0].state,
        },
        atoms: &[AtomCell::Known(false)],
    };
    let counted_edge_admission = CountingLoopAdmission(AtomicU64::new(0));
    assert_eq!(
        program.advance_checked_loop(
            binding,
            &first[0].state,
            TemporalObservation {
                counted_edge: true,
                ..closure
            },
            temporal_limits,
            &counted_edge_admission,
            None,
        ),
        Err(tl_mltl::discrete::TemporalError::InvalidClosure),
        "the TL boundary rejects a positive-count closing edge before admission"
    );
    assert_eq!(counted_edge_admission.0.load(Ordering::Acquire), 0);
    assert_eq!(
        program.advance_for_binding(binding, &first[0].state, closure, temporal_limits),
        Err(tl_mltl::discrete::TemporalError::InvalidClosure),
        "ordinary loop closure has no owner-issued admission"
    );
    let looped = program
        .advance_checked_loop(
            binding,
            &first[0].state,
            closure,
            temporal_limits,
            &ExactLoopAdmission {
                target: first[0].state.clone(),
                root: program.positive_root(),
                binding,
                closing_position: 1,
                counted_edge: false,
            },
            None,
        )
        .expect("owner-admitted zero-count loop keeps the bounded obligation recurrent");
    assert!(!looped.is_empty());
    assert!(
        looped
            .iter()
            .any(|transition| transition.marks.iter().any(|mark| matches!(
                mark,
                TemporalMark::Acceptance {
                    accepting: false,
                    ..
                }
            ))),
        "an unmet bounded F obligation rejects a zero-count recurrent cycle"
    );
    assert_eq!(
        program.advance_checked_loop(
            binding,
            &first[0].state,
            closure,
            temporal_limits,
            &ExactLoopAdmission {
                target: first[0].state.clone(),
                root: program.positive_root(),
                binding,
                closing_position: 2,
                counted_edge: false,
            },
            None,
        ),
        Err(tl_mltl::discrete::TemporalError::InvalidClosure),
        "a loan scoped to another closing visit is refused"
    );
    let middle = program
        .advance_for_binding(
            binding,
            &first[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: false,
                active: false,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
        )
        .expect("interior zero-count visit progresses");
    assert_eq!(middle.len(), 1);
    assert_eq!(
        program.advance_checked_loop(
            binding,
            &middle[0].state,
            TemporalObservation {
                position: 2,
                progressed: true,
                counted_edge: false,
                active: false,
                closure: TemporalClosure::Loop {
                    target: &middle[0].state,
                },
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
            &ExactLoopAdmission {
                target: first[0].state.clone(),
                root: program.positive_root(),
                binding,
                closing_position: 2,
                counted_edge: false,
            },
            None,
        ),
        Err(tl_mltl::discrete::TemporalError::InvalidClosure),
        "loan for another exact target visit cannot authorize this loop"
    );

    let fulfilled = program
        .initial_for_binding(
            program.positive_root(),
            binding,
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(true)],
            },
            temporal_limits,
        )
        .expect("the bounded obligation is fulfilled at its eligible row");
    let fulfilled_loop = program
        .advance_checked_loop(
            binding,
            &fulfilled[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: false,
                active: false,
                closure: TemporalClosure::Loop {
                    target: &fulfilled[0].state,
                },
                atoms: &[AtomCell::Known(true)],
            },
            temporal_limits,
            &ExactLoopAdmission {
                target: fulfilled[0].state.clone(),
                root: program.positive_root(),
                binding,
                closing_position: 1,
                counted_edge: false,
            },
            None,
        )
        .expect("fulfilled zero-count loop passes the owner protocol");
    assert!(
        fulfilled_loop
            .iter()
            .any(|transition| transition.marks.iter().any(|mark| matches!(
                mark,
                TemporalMark::Acceptance {
                    accepting: true,
                    ..
                }
            ))),
        "a fulfilled bounded F obligation accepts the cycle"
    );

    let closed_extent = DiscreteExtent::Closed { last: 0 };
    let closed_graph = atom_graph("mltl.closed-trace/v1", closed_extent, &nodes, &slots);
    let (closed_plan, _host) = prepare_plan(
        closed_graph,
        ExecutionRegistryIdentity::new(98_102),
        limits(),
    );
    let closed_program =
        TemporalProgram::compile(closed_plan.property()).expect("closed bounded formula compiles");
    let closed = closed_program
        .initial(
            TemporalBindingContext {
                stream: ExecutionStream {
                    extent: closed_extent,
                    origin: 0,
                    cutoff: Some(0),
                    active: true,
                },
                distance: DistanceMode::Counted,
                activation: TemporalActivationMode::Origin,
            },
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Finite,
                atoms: &[AtomCell::Known(false)],
            },
            temporal_limits,
        )
        .expect("counted finite endpoint settles");
    assert!(
        closed.is_empty(),
        "no successor can extend past finite closure"
    );

    let until_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(98_111),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(98_112),
            kind: DiscreteNodeKind::Atom { slot: 1 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(98_113),
            kind: DiscreteNodeKind::Until {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                left: 0,
                right: 1,
            },
        },
    ];
    let until_slots = [
        DiscreteAtomSlot::new(AtomSlotIdentity::new(98_111)),
        DiscreteAtomSlot::new(AtomSlotIdentity::new(98_112)),
    ];
    let until_graph = atom_graph(
        "tl-syntax.mixed-finite/v1",
        extent,
        &until_nodes,
        &until_slots,
    );
    let (until_plan, _host) = prepare_plan(
        until_graph,
        ExecutionRegistryIdentity::new(98_111),
        limits(),
    );
    let until_program =
        TemporalProgram::compile(until_plan.property()).expect("bounded until compiles");
    let until_first = until_program
        .initial_for_binding(
            until_program.positive_root(),
            binding,
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(true), AtomCell::Known(false)],
            },
            temporal_limits,
        )
        .expect("until retains its zero-count continuation");
    assert_eq!(until_first.len(), 1);
    let until_loop = until_program
        .advance_checked_loop(
            binding,
            &until_first[0].state,
            TemporalObservation {
                position: 1,
                progressed: true,
                counted_edge: false,
                active: false,
                closure: TemporalClosure::Loop {
                    target: &until_first[0].state,
                },
                atoms: &[AtomCell::Known(true), AtomCell::Known(false)],
            },
            temporal_limits,
            &ExactLoopAdmission {
                target: until_first[0].state.clone(),
                root: until_program.positive_root(),
                binding,
                closing_position: 1,
                counted_edge: false,
            },
            None,
        )
        .expect("authorized zero-count U recurrence advances");
    assert!(!until_loop.is_empty());
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-4, FR-114-AC-7"]
#[test]
fn temporal_mixed_bounded_unbounded_loop_keeps_declared_obligation_ids() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(98_301),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(98_302),
            kind: DiscreteNodeKind::Atom { slot: 1 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(98_303),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 3,
            subformula: PreparedSubformulaIdentity::new(98_304),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 1,
            },
        },
        DiscreteNode {
            occurrence_index: 4,
            subformula: PreparedSubformulaIdentity::new(98_305),
            kind: DiscreteNodeKind::And { left: 2, right: 3 },
        },
    ];
    let slots = [
        DiscreteAtomSlot::new(AtomSlotIdentity::new(98_301)),
        DiscreteAtomSlot::new(AtomSlotIdentity::new(98_302)),
    ];
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(98_301), limits());
    let program = TemporalProgram::compile(plan.property()).expect("mixed formula compiles");
    let obligations = program
        .acceptance_obligations_for_root(program.positive_root())
        .expect("stable mixed recurrence mapping");
    let bounded = obligations
        .iter()
        .find(|obligation| obligation.source_occurrence == 2)
        .expect("bounded F has a declared recurrence identity");
    let unbounded = obligations
        .iter()
        .find(|obligation| obligation.source_occurrence == 3)
        .expect("unbounded F has a declared recurrence identity");
    assert_ne!(bounded.id, unbounded.id);
    let binding = TemporalBindingIdentity::new(98_301);
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Counted,
        activation: TemporalActivationMode::Origin,
    };
    let limits = TemporalLimits {
        max_states: 8,
        max_marks: 16,
        max_work: 128,
        max_past_positions: 4,
    };
    let initial = program
        .initial_for_binding(
            program.positive_root(),
            binding,
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(true), AtomCell::Known(false)],
            },
            limits,
        )
        .expect("open prefix progresses");
    assert!(initial.iter().any(|transition| transition.marks.contains(
        &TemporalMark::Acceptance {
            obligation: unbounded.id,
            accepting: false,
        }
    )));
    let closure = TemporalObservation {
        position: 1,
        progressed: true,
        counted_edge: false,
        active: false,
        closure: TemporalClosure::Loop {
            target: &initial[0].state,
        },
        atoms: &[AtomCell::Known(true), AtomCell::Known(false)],
    };
    let closed = program
        .advance_checked_loop(
            binding,
            &initial[0].state,
            closure,
            limits,
            &ExactLoopAdmission {
                target: initial[0].state.clone(),
                root: program.positive_root(),
                binding,
                closing_position: 1,
                counted_edge: false,
            },
            None,
        )
        .expect("owner-admitted mixed closure progresses");
    assert!(
        closed.iter().any(|transition| {
            transition.marks.contains(&TemporalMark::Acceptance {
            obligation: unbounded.id,
            accepting: false,
        }) && transition.marks.iter().any(|mark| {
            matches!(mark, TemporalMark::Acceptance { obligation, .. } if *obligation == bounded.id)
        })
        }),
        "bounded and unbounded marks use the same public IDs on closure"
    );
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-7"]
#[test]
fn temporal_fresh_future_inside_past_uses_nested_open_closure() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(98_401),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(98_402),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(98_403),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 1,
            },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(98_401), limits());
    let program = TemporalProgram::compile(plan.property()).expect("nested formula compiles");
    let binding = TemporalBindingIdentity::new(98_401);
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Counted,
        activation: TemporalActivationMode::Origin,
    };
    let limits = TemporalLimits {
        max_states: 16,
        max_marks: 32,
        max_work: 256,
        max_past_positions: 8,
    };
    let initial = program
        .initial_for_binding(
            program.positive_root(),
            binding,
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            limits,
        )
        .expect("first anchored sample progresses");
    let closure = TemporalObservation {
        position: 1,
        progressed: true,
        counted_edge: false,
        active: false,
        closure: TemporalClosure::Loop {
            target: &initial[0].state,
        },
        atoms: &[AtomCell::Known(false)],
    };
    let transitions = program
        .advance_checked_loop(
            binding,
            &initial[0].state,
            closure,
            limits,
            &ExactLoopAdmission {
                target: initial[0].state.clone(),
                root: program.positive_root(),
                binding,
                closing_position: 1,
                counted_edge: false,
            },
            None,
        )
        .expect("outer closure is translated for a fresh anchored future root");
    assert!(!transitions.is_empty());
}

#[doc = "Trace: FR-114-AC-2"]
#[test]
fn temporal_counted_future_checks_inclusive_lower_and_upper_distances() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(91_101),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(91_102),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 2,
                    end: Some(3),
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Closed { last: 4 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(91_101), limits());
    let program = TemporalProgram::compile(plan.property()).expect("bounded formula compiles");
    let temporal_limits = TemporalLimits {
        max_states: 16,
        max_marks: 32,
        max_work: 256,
        max_past_positions: 8,
    };

    let run = |distance, samples: &[(bool, bool)]| {
        let context = TemporalBindingContext {
            stream: ExecutionStream {
                extent,
                origin: 0,
                cutoff: Some(4),
                active: true,
            },
            distance,
            activation: TemporalActivationMode::Origin,
        };
        let mut frontier = program
            .initial(
                context,
                TemporalObservation {
                    position: 0,
                    progressed: true,
                    counted_edge: false,
                    active: true,
                    closure: TemporalClosure::Open,
                    atoms: &[AtomCell::Known(false)],
                },
                temporal_limits,
            )
            .expect("origin starts the bounded obligation");
        for (offset, (value, counted_edge)) in samples.iter().copied().enumerate() {
            let position = u64::try_from(offset + 1).expect("short word position");
            let closure = if position == 4 {
                TemporalClosure::Finite
            } else {
                TemporalClosure::Open
            };
            let mut next = Vec::new();
            for transition in frontier {
                next.extend(
                    program
                        .advance(
                            &transition.state,
                            TemporalObservation {
                                position,
                                progressed: true,
                                counted_edge,
                                active: false,
                                closure,
                                atoms: &[AtomCell::Known(value)],
                            },
                            temporal_limits,
                        )
                        .expect("bounded step stays within limits"),
                );
            }
            frontier = next;
        }
        !frontier.is_empty()
    };

    assert!(
        run(
            DistanceMode::Counted,
            &[(false, true), (true, true), (false, true), (false, true)]
        ),
        "the lower endpoint at counted distance two is included"
    );
    assert!(
        run(
            DistanceMode::Counted,
            &[(false, true), (false, true), (true, true), (false, true)]
        ),
        "the upper endpoint at counted distance three is included"
    );
    assert!(
        !run(
            DistanceMode::Counted,
            &[(true, true), (false, true), (false, true), (false, true)]
        ),
        "a witness before the lower endpoint does not satisfy the interval"
    );
    assert!(
        !run(
            DistanceMode::Counted,
            &[(false, true), (false, true), (false, true), (true, true)]
        ),
        "a witness beyond the upper endpoint does not satisfy the interval"
    );
    assert!(run(
        DistanceMode::Position,
        &[
            (false, false),
            (true, false),
            (false, false),
            (false, false)
        ]
    ));
    assert!(run(
        DistanceMode::Position,
        &[
            (false, false),
            (false, false),
            (true, false),
            (false, false)
        ]
    ));
    assert!(!run(
        DistanceMode::Position,
        &[
            (true, false),
            (false, false),
            (false, false),
            (false, false)
        ]
    ));
    assert!(!run(
        DistanceMode::Position,
        &[
            (false, false),
            (false, false),
            (false, false),
            (true, false)
        ]
    ));
}

#[doc = "Trace: FR-114-AC-5"]
#[test]
fn temporal_progression_work_limit_covers_all_anchored_samples() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(91_111),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(91_112),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(91_113),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 1,
            },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(91_111), limits());
    let program = TemporalProgram::compile(plan.property()).expect("nested formula compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let origin_observation = TemporalObservation {
        position: 0,
        progressed: true,
        counted_edge: false,
        active: true,
        closure: TemporalClosure::Open,
        atoms: &[AtomCell::Known(false)],
    };
    let broad_limits = TemporalLimits {
        max_states: 64,
        max_marks: 64,
        max_work: 512,
        max_past_positions: 8,
    };
    let initial = program
        .initial(context, origin_observation, broad_limits)
        .expect("origin creates the first anchored residual");
    assert!(!initial.is_empty());
    let advance_observation = TemporalObservation {
        position: 1,
        progressed: true,
        counted_edge: true,
        active: false,
        closure: TemporalClosure::Open,
        atoms: &[AtomCell::Known(false)],
    };
    // Independent short-product count: 15 visits across the parent, past-plan,
    // anchored-sample and future-branch transitions.
    const NESTED_WORK_VISITS: u64 = 15;
    assert_eq!(
        program.advance(
            &initial[0].state,
            advance_observation,
            TemporalLimits {
                max_work: NESTED_WORK_VISITS - 1,
                ..broad_limits
            }
        ),
        Err(tl_mltl::discrete::TemporalError::WorkLimit),
        "all anchored sample work shares one operation limit"
    );
    assert!(program
        .advance(
            &initial[0].state,
            advance_observation,
            TemporalLimits {
                max_work: NESTED_WORK_VISITS,
                ..broad_limits
            }
        )
        .is_ok());
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-3"]
#[test]
fn temporal_zero_width_future_rejects_exhausted_position_endpoints() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(91_121),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(91_122),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Closed { last: 0 };
    let graph = atom_graph("mltl.closed-trace/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(91_121), limits());
    let program = TemporalProgram::compile(plan.property()).expect("zero-width formula compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: Some(0),
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let transitions = program
        .initial(
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Finite,
                atoms: &[AtomCell::Known(false)],
            },
            TemporalLimits {
                max_states: 1,
                max_marks: 4,
                max_work: 16,
                max_past_positions: 2,
            },
        )
        .expect("finite zero-width formula settles");
    assert!(transitions.is_empty());

    let open_extent = DiscreteExtent::Open { origin: 0 };
    let open_graph = atom_graph("tl-syntax.mixed-finite/v1", open_extent, &nodes, &slots);
    let (open_plan, _host) =
        prepare_plan(open_graph, ExecutionRegistryIdentity::new(91_122), limits());
    let open_program =
        TemporalProgram::compile(open_plan.property()).expect("open formula compiles");
    let open = open_program
        .initial(
            TemporalBindingContext {
                stream: ExecutionStream {
                    extent: open_extent,
                    origin: 0,
                    cutoff: None,
                    active: true,
                },
                distance: DistanceMode::Position,
                activation: TemporalActivationMode::Origin,
            },
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Open,
                atoms: &[AtomCell::Known(false)],
            },
            TemporalLimits {
                max_states: 1,
                max_marks: 4,
                max_work: 16,
                max_past_positions: 2,
            },
        )
        .expect("open zero-width formula reaches its only position");
    assert!(
        open.is_empty(),
        "position mode cannot continue beyond [0,0]"
    );
}

#[doc = "Trace: FR-114-AC-3"]
#[test]
fn temporal_equivalent_boolean_branches_dedupe_before_state_limit() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(91_131),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(91_132),
            kind: DiscreteNodeKind::Or { left: 0, right: 0 },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Closed { last: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(91_131), limits());
    let program = TemporalProgram::compile(plan.property()).expect("overlap formula compiles");
    let transitions = program
        .initial(
            TemporalBindingContext {
                stream: ExecutionStream {
                    extent,
                    origin: 0,
                    cutoff: Some(0),
                    active: true,
                },
                distance: DistanceMode::Position,
                activation: TemporalActivationMode::Origin,
            },
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Finite,
                atoms: &[AtomCell::Known(true)],
            },
            TemporalLimits {
                max_states: 1,
                max_marks: 4,
                max_work: 16,
                max_past_positions: 2,
            },
        )
        .expect("duplicate branches collapse before state limit");
    assert_eq!(transitions.len(), 1);

    let nested_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(91_141),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(91_142),
            kind: DiscreteNodeKind::Not { operand: 0 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(91_143),
            kind: DiscreteNodeKind::Or { left: 0, right: 1 },
        },
        DiscreteNode {
            occurrence_index: 3,
            subformula: PreparedSubformulaIdentity::new(91_144),
            kind: DiscreteNodeKind::Or { left: 2, right: 0 },
        },
    ];
    let nested_graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nested_nodes, &slots);
    let (nested_plan, _host) = prepare_plan(
        nested_graph,
        ExecutionRegistryIdentity::new(91_141),
        limits(),
    );
    let nested_program =
        TemporalProgram::compile(nested_plan.property()).expect("nested overlap compiles");
    let nested = nested_program
        .initial(
            TemporalBindingContext {
                stream: ExecutionStream {
                    extent,
                    origin: 0,
                    cutoff: Some(0),
                    active: true,
                },
                distance: DistanceMode::Position,
                activation: TemporalActivationMode::Origin,
            },
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Finite,
                atoms: &[AtomCell::Conflicting(AtomCellIdentity::new(91_141))],
            },
            TemporalLimits {
                max_states: 4,
                max_marks: 8,
                max_work: 64,
                max_past_positions: 2,
            },
        )
        .expect("nested unknown-cell branches fit");
    assert_eq!(
        nested
            .iter()
            .map(|transition| {
                transition
                    .marks
                    .iter()
                    .find_map(|mark| match mark {
                        TemporalMark::CellResolution { value, .. } => Some(*value),
                        TemporalMark::Acceptance { .. } => None,
                    })
                    .expect("branch keeps its cell choice")
            })
            .collect::<Vec<_>>(),
        vec![true, false],
        "later duplicate is promoted to its first NNF traversal priority"
    );
}

#[doc = "Trace: FR-114-AC-5, FR-114-AC-6"]
#[test]
fn temporal_machine_refusals_are_typed_and_leave_states_reusable() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(92_001),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(92_002),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(92_001), limits());
    let program = TemporalProgram::compile(plan.property()).expect("general formula compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let base_limits = TemporalLimits {
        max_states: 8,
        max_marks: 8,
        max_work: 64,
        max_past_positions: 8,
    };
    let initial_observation = TemporalObservation {
        position: 0,
        progressed: true,
        counted_edge: false,
        active: true,
        closure: TemporalClosure::Open,
        atoms: &[AtomCell::Known(false)],
    };
    assert_eq!(
        program.initial(
            context,
            initial_observation,
            TemporalLimits {
                max_states: 0,
                ..base_limits
            }
        ),
        Err(tl_mltl::discrete::TemporalError::StateLimit)
    );
    let cancelled = AtomicBool::new(true);
    assert_eq!(
        program.initial_with_root_cancellable(
            program.positive_root(),
            context,
            initial_observation,
            base_limits,
            &cancelled,
        ),
        Err(tl_mltl::discrete::TemporalError::Cancelled)
    );
    assert_eq!(
        program.initial(
            context,
            initial_observation,
            TemporalLimits {
                max_work: 0,
                ..base_limits
            }
        ),
        Err(tl_mltl::discrete::TemporalError::WorkLimit)
    );
    let exact_work = (1..=128)
        .find(|max_work| {
            program
                .initial(
                    context,
                    initial_observation,
                    TemporalLimits {
                        max_work: *max_work,
                        ..base_limits
                    },
                )
                .is_ok()
        })
        .expect("small formula has a finite exact work bound");
    assert_eq!(
        program.initial(
            context,
            initial_observation,
            TemporalLimits {
                max_work: exact_work - 1,
                ..base_limits
            }
        ),
        Err(tl_mltl::discrete::TemporalError::WorkLimit),
        "one unit below exact work refuses atomically"
    );
    assert!(program
        .initial(
            context,
            initial_observation,
            TemporalLimits {
                max_work: exact_work,
                ..base_limits
            }
        )
        .is_ok());
    assert_eq!(
        program.initial(
            context,
            initial_observation,
            TemporalLimits {
                max_marks: 0,
                ..base_limits
            }
        ),
        Err(tl_mltl::discrete::TemporalError::MarkLimit)
    );
    let frontier = program
        .initial(context, initial_observation, base_limits)
        .expect("valid initial state publishes");
    let next_observation = TemporalObservation {
        position: 1,
        progressed: true,
        counted_edge: true,
        active: false,
        closure: TemporalClosure::Open,
        atoms: &[AtomCell::Known(true)],
    };
    assert_eq!(
        program.advance(
            &frontier[0].state,
            next_observation,
            TemporalLimits {
                max_states: 1,
                ..base_limits
            }
        ),
        Err(tl_mltl::discrete::TemporalError::StateLimit)
    );
    assert_eq!(
        program.advance(
            &frontier[0].state,
            next_observation,
            TemporalLimits {
                max_marks: 1,
                ..base_limits
            }
        ),
        Err(tl_mltl::discrete::TemporalError::MarkLimit)
    );
    assert_eq!(
        program
            .advance(
                &frontier[0].state,
                next_observation,
                TemporalLimits {
                    max_states: 2,
                    max_marks: 2,
                    ..base_limits
                }
            )
            .expect("exact state and mark limits admit all transitions")
            .len(),
        2
    );
    let retry = program
        .advance(&frontier[0].state, next_observation, base_limits)
        .expect("refused transition leaves its input state reusable");
    assert_eq!(
        retry.len(),
        2,
        "witness and continue branches remain ordered"
    );
    let active = AtomicBool::new(false);
    assert_eq!(
        program
            .advance_for_binding_cancellable(
                TemporalBindingIdentity::new(0),
                &frontier[0].state,
                next_observation,
                base_limits,
                &active,
            )
            .expect("owner validation composes with cancellation polling")
            .len(),
        2
    );
    assert_eq!(
        program.advance_cancellable(
            &frontier[0].state,
            next_observation,
            base_limits,
            &cancelled,
        ),
        Err(tl_mltl::discrete::TemporalError::Cancelled)
    );
    assert!(
        program
            .advance(&frontier[0].state, next_observation, base_limits)
            .is_ok(),
        "cancelled operation leaves its input state usable"
    );
    assert_eq!(
        program.advance(
            &frontier[0].state,
            TemporalObservation {
                position: 0,
                progressed: false,
                counted_edge: false,
                active: false,
                closure: TemporalClosure::Open,
                atoms: &[],
            },
            TemporalLimits {
                max_states: 0,
                ..base_limits
            }
        ),
        Err(tl_mltl::discrete::TemporalError::StateLimit)
    );

    let other_nodes = [DiscreteNode {
        occurrence_index: 0,
        subformula: PreparedSubformulaIdentity::new(92_011),
        kind: DiscreteNodeKind::Atom { slot: 0 },
    }];
    let other_graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &other_nodes, &slots);
    let (other_plan, _host) = prepare_plan(
        other_graph,
        ExecutionRegistryIdentity::new(92_011),
        limits(),
    );
    let other_program =
        TemporalProgram::compile(other_plan.property()).expect("foreign program compiles");
    assert_eq!(
        other_program.advance(
            &frontier[0].state,
            TemporalObservation {
                atoms: &[],
                ..next_observation
            },
            base_limits,
        ),
        Err(tl_mltl::discrete::TemporalError::PropertyMismatch)
    );

    let past_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(92_021),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(92_022),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 0,
            },
        },
    ];
    let past_graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &past_nodes, &slots);
    let (past_plan, _host) =
        prepare_plan(past_graph, ExecutionRegistryIdentity::new(92_021), limits());
    let past_program =
        TemporalProgram::compile(past_plan.property()).expect("past formula compiles");
    assert!(past_program
        .initial(
            context,
            initial_observation,
            TemporalLimits {
                max_past_positions: 1,
                ..base_limits
            }
        )
        .is_ok());
    assert_eq!(
        past_program.initial(
            context,
            initial_observation,
            TemporalLimits {
                max_past_positions: 0,
                ..base_limits
            }
        ),
        Err(tl_mltl::discrete::TemporalError::PastMemoryLimit)
    );
}

#[doc = "Trace: FR-114-AC-1, SR-027-FND-002"]
#[test]
fn malformed_prepared_graph_refuses_before_host_observation() {
    let nodes = [DiscreteNode {
        occurrence_index: 0,
        subformula: PreparedSubformulaIdentity::new(98_021),
        kind: DiscreteNodeKind::Atom { slot: 1 },
    }];
    let slots = one_slot();
    let extent = DiscreteExtent::Closed { last: 0 };
    let graph = atom_graph("mltl.closed-trace/v1", extent, &nodes, &slots);
    let mut host = TestHost::default();
    assert!(PreparedPlan::prepare(
        graph,
        ExecutionRegistryIdentity::new(98_021),
        limits(),
        &mut host,
    )
    .is_err());
    assert_eq!(host.reads, 0);
    assert_eq!(host.availability_reads, 0);
}

#[doc = "Trace: FR-114-AC-5"]
#[test]
fn temporal_progression_observes_cancellation_during_tableau_work() {
    struct CancelOnFirstWorkVisit(AtomicU64);
    impl TemporalCancellation for CancelOnFirstWorkVisit {
        fn cancelled_at(&self, work_visit: u64) -> bool {
            if work_visit > 0 {
                self.0.store(work_visit, Ordering::Release);
                true
            } else {
                false
            }
        }
    }

    let nodes = one_atom_nodes();
    let slots = one_slot();
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(98_001), limits());
    let program = TemporalProgram::compile(plan.property()).expect("atom formula compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let cancelled = CancelOnFirstWorkVisit(AtomicU64::new(0));
    let binding = TemporalBindingIdentity::new(98_001);
    let result = program.initial_for_binding_cancellable(
        program.positive_root(),
        binding,
        context,
        TemporalObservation {
            position: 0,
            progressed: true,
            counted_edge: false,
            active: true,
            closure: TemporalClosure::Open,
            atoms: &[AtomCell::Known(true)],
        },
        TemporalLimits {
            max_states: 1,
            max_marks: 1,
            max_work: 16,
            max_past_positions: 1,
        },
        &cancelled,
    );
    assert_eq!(result, Err(tl_mltl::discrete::TemporalError::Cancelled));
    assert_eq!(cancelled.0.load(Ordering::Acquire), 1);
}

#[doc = "Trace: FR-114-AC-2, FR-114-AC-3, FR-114-AC-7"]
#[test]
fn temporal_machine_keeps_conflicting_atom_completions_distinct_and_ordered() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(93_001),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(93_002),
            kind: DiscreteNodeKind::Not { operand: 0 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(93_003),
            kind: DiscreteNodeKind::Or { left: 0, right: 1 },
        },
    ];
    let slots = one_slot();
    let extent = DiscreteExtent::Closed { last: 0 };
    let graph = atom_graph("tl-syntax.mixed-finite/v1", extent, &nodes, &slots);
    let (plan, _host) = prepare_plan(graph, ExecutionRegistryIdentity::new(93_001), limits());
    let program = TemporalProgram::compile(plan.property()).expect("tautology compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: Some(0),
            active: true,
        },
        distance: DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let transitions = program
        .initial(
            context,
            TemporalObservation {
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closure: TemporalClosure::Finite,
                atoms: &[AtomCell::Conflicting(AtomCellIdentity::new(93_001))],
            },
            TemporalLimits {
                max_states: 4,
                max_marks: 8,
                max_work: 64,
                max_past_positions: 2,
            },
        )
        .expect("unknown cell completions remain possible");
    assert_eq!(transitions.len(), 2);
    assert_ne!(transitions[0].state, transitions[1].state);
    let transition_marks: Vec<_> = transitions
        .iter()
        .map(|transition| transition.marks.clone())
        .collect();
    let oracle_marks = vec![
        vec![tl_mltl::discrete::TemporalMark::CellResolution {
            slot: 0,
            identity: 93_001,
            missing: false,
            value: true,
        }],
        vec![tl_mltl::discrete::TemporalMark::CellResolution {
            slot: 0,
            identity: 93_001,
            missing: false,
            value: false,
        }],
    ];
    assert_eq!(transition_marks, oracle_marks);

    let mut omitted = transition_marks.clone();
    omitted.pop();
    assert_ne!(omitted, oracle_marks, "oracle detects an omitted successor");
    let mut substituted = transition_marks.clone();
    substituted[0][0] = tl_mltl::discrete::TemporalMark::CellResolution {
        slot: 0,
        identity: 93_001,
        missing: false,
        value: false,
    };
    assert_ne!(
        substituted, oracle_marks,
        "oracle detects a substituted semantic mark"
    );
    let mut added = transition_marks.clone();
    added.push(transition_marks[0].clone());
    assert_ne!(added, oracle_marks, "oracle detects an added successor");
    let mut reordered = transition_marks;
    reordered.reverse();
    assert_ne!(
        reordered, oracle_marks,
        "oracle detects successor reordering"
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-5"]
#[test]
fn fairness_filters_common_completions_and_never_settles_vacuously() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1201),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1202),
            kind: DiscreteNodeKind::Not { operand: 0 },
        },
    ];
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(120), limits());
    host.cell = Some(AtomCell::Missing(AtomCellIdentity::new(1201)));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(120),
        execution_stream(property),
        execution_limits(4),
        &mut host,
    )
    .expect("lasso word allocates");
    for (cursor, closes_loop, loop_start) in [(0, false, None), (1, true, Some(0))] {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position: 0,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    closes_loop,
                    loop_start,
                },
                &mut host,
            )
            .expect("lasso row advances");
    }
    let limits = DiscreteEvaluationLimits {
        max_diagnostic_polls: 1,
        max_work: 10_000,
        max_completions: 8,
        max_scratch_bytes: 100_000,
    };
    assert!(matches!(
        tl_mltl::evaluate_at_with_fairness(
            property,
            &state,
            0,
            &[u64::MAX],
            DistanceMode::Position,
            limits,
            &mut host,
        ),
        Err(tl_mltl::DiscreteEvaluationError::FairnessRootNotPrepared { root: u64::MAX })
    ));
    let fair = tl_mltl::evaluate_at_with_fairness(
        property,
        &state,
        0,
        &[0],
        DistanceMode::Position,
        limits,
        &mut host,
    )
    .expect("fairness root is admitted");
    assert_eq!(
        fair.completed[0].possibilities,
        DiscreteEvaluationPossibilities::False
    );

    host.cell = Some(AtomCell::Known(false));
    let mut unfair_state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(121),
        execution_stream(property),
        execution_limits(4),
        &mut host,
    )
    .expect("unfair lasso state allocates");
    for (cursor, closes_loop, loop_start) in [(0, false, None), (1, true, Some(0))] {
        unfair_state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position: 0,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    closes_loop,
                    loop_start,
                },
                &mut host,
            )
            .expect("unfair lasso row advances");
    }
    let unfair = tl_mltl::evaluate_at_with_fairness(
        property,
        &unfair_state,
        0,
        &[0],
        DistanceMode::Position,
        limits,
        &mut host,
    )
    .expect("unfair completion is represented explicitly");
    assert_eq!(
        unfair.completed[0].possibilities,
        DiscreteEvaluationPossibilities::NoFairCompletion
    );
    assert_eq!(
        unfair.completed[0].reason,
        Some(DiscreteEvaluationReason::NoFairCompletion)
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-043-AC-1, FR-044-AC-5"]
#[test]
fn prepared_fairness_roots_read_atoms_outside_the_property_root() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1291),
            kind: DiscreteNodeKind::True,
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1292),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
    ];
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let mut host = TestHost {
        cell: Some(AtomCell::Known(true)),
        ..TestHost::default()
    };
    let plan = PreparedPlan::prepare_with_roots(
        graph,
        ExecutionRegistryIdentity::new(129),
        &[1],
        limits(),
        &mut host,
    )
    .expect("auxiliary fairness root is prepared");
    assert_eq!(plan.atom_read_order(), &[0]);
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(129),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .expect("open word allocates");
    for (cursor, closes_loop, loop_start) in [(0, false, None), (1, true, Some(0))] {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position: 0,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    closes_loop,
                    loop_start,
                },
                &mut host,
            )
            .expect("the fairness atom is read");
    }
    let result = tl_mltl::evaluate_at_with_fairness(
        property,
        &state,
        0,
        &[1],
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 100,
            max_completions: 8,
            max_scratch_bytes: 10_000,
        },
        &mut host,
    )
    .expect("prepared fairness root has evidence");
    assert_eq!(
        result.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-5, TC-205"]
#[test]
fn fairness_uses_settled_past_values_on_a_self_loop() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1221),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1222),
            kind: DiscreteNodeKind::StrongPrevious { operand: 0 },
        },
    ];
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(122), limits());
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(122),
        execution_stream(property),
        execution_limits(4),
        &mut host,
    )
    .expect("lasso word allocates");
    for (cursor, closes_loop, loop_start) in [(0, false, None), (1, true, Some(0))] {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position: 0,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    closes_loop,
                    loop_start,
                },
                &mut host,
            )
            .expect("self-loop row advances");
    }
    let outcome = tl_mltl::evaluate_at_with_fairness(
        property,
        &state,
        0,
        &[1],
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 10_000,
            max_completions: 8,
            max_scratch_bytes: 100_000,
        },
        &mut host,
    )
    .expect("settled past fairness is evaluated");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::False
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-5, TC-205"]
#[test]
fn fairness_includes_nested_previous_reach_before_loop_settlement() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1231),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1232),
            kind: DiscreteNodeKind::StrongPrevious { operand: 0 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1233),
            kind: DiscreteNodeKind::StrongPrevious { operand: 1 },
        },
        DiscreteNode {
            occurrence_index: 3,
            subformula: PreparedSubformulaIdentity::new(1234),
            kind: DiscreteNodeKind::StrongPrevious { operand: 2 },
        },
    ];
    let slots = one_slot();
    let mut graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    graph.root = 0;
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(123), limits());
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(123),
        execution_stream(property),
        execution_limits(16),
        &mut host,
    )
    .expect("lasso word allocates");
    for position in 0..10 {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor: position,
                    position,
                    progressed: true,
                    counted_edge: false,
                    active: true,
                    closes_loop: false,
                    loop_start: None,
                },
                &mut host,
            )
            .expect("loop row advances");
    }
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 10,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: true,
                loop_start: Some(0),
            },
            &mut host,
        )
        .expect("counted loop edge advances");
    let outcome = tl_mltl::evaluate_at_with_fairness(
        property,
        &state,
        0,
        &[3],
        DistanceMode::Counted,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 100_000,
            max_completions: 8,
            max_scratch_bytes: 1_000_000,
        },
        &mut host,
    )
    .expect("nested previous premise has its full reach");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-5, TC-205"]
#[test]
fn evicted_unbounded_fairness_history_stops_at_reach() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1241),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1242),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let mut graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    graph.root = 0;
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(124), limits());
    host.position_cells = vec![
        (0, slots[0].identity(), AtomCell::Known(true)),
        (1, slots[0].identity(), AtomCell::Known(false)),
        (2, slots[0].identity(), AtomCell::Known(false)),
    ];
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(124),
        execution_stream(property),
        execution_limits(3),
        &mut host,
    )
    .expect("bounded carry allocates");
    for (cursor, position, closes_loop, loop_start) in [
        (0, 0, false, None),
        (1, 1, false, None),
        (2, 2, false, None),
        (3, 2, true, Some(2)),
    ] {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    closes_loop,
                    loop_start,
                },
                &mut host,
            )
            .expect("loop row advances");
    }
    let outcome = tl_mltl::evaluate_at_with_fairness(
        property,
        &state,
        3,
        &[1],
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 10_000,
            max_completions: 8,
            max_scratch_bytes: 100_000,
        },
        &mut host,
    )
    .expect("missing fair history is a typed stop");
    assert!(matches!(
        outcome.stopped_at,
        Some((
            0,
            3,
            tl_mltl::DiscreteEvaluationStop::Limit(tl_mltl::DiscreteEvaluationStopLimit::Reach)
        ))
    ));
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-5, TC-205"]
#[test]
fn unbounded_fairness_preserves_its_lower_bound_before_settling() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1251),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1252),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 100,
                    end: None,
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let mut graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    graph.root = 0;
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(125), limits());
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(125),
        execution_stream(property),
        execution_limits(4),
        &mut host,
    )
    .expect("lasso word allocates");
    for (cursor, closes_loop, loop_start) in [(0, false, None), (1, true, Some(0))] {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position: 0,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    closes_loop,
                    loop_start,
                },
                &mut host,
            )
            .expect("self-loop row advances");
    }
    let outcome = tl_mltl::evaluate_at_with_fairness(
        property,
        &state,
        0,
        &[1],
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 100_000,
            max_completions: 8,
            max_scratch_bytes: 1_000_000,
        },
        &mut host,
    )
    .expect("unbounded fairness reach is materialized");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-5, TC-205"]
#[test]
fn fairness_future_lookahead_does_not_accept_vacuous_tail_truth() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1261),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1262),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 100,
                    end: None,
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1263),
            kind: DiscreteNodeKind::False,
        },
        DiscreteNode {
            occurrence_index: 3,
            subformula: PreparedSubformulaIdentity::new(1264),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 2,
            },
        },
        DiscreteNode {
            occurrence_index: 4,
            subformula: PreparedSubformulaIdentity::new(1265),
            kind: DiscreteNodeKind::And { left: 1, right: 3 },
        },
        DiscreteNode {
            occurrence_index: 5,
            subformula: PreparedSubformulaIdentity::new(1266),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 4,
            },
        },
    ];
    let slots = one_slot();
    let mut graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    graph.root = 0;
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(126), limits());
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(126),
        execution_stream(property),
        execution_limits(4),
        &mut host,
    )
    .expect("lasso word allocates");
    for (cursor, closes_loop, loop_start) in [(0, false, None), (1, true, Some(0))] {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position: 0,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    closes_loop,
                    loop_start,
                },
                &mut host,
            )
            .expect("self-loop row advances");
    }
    let outcome = tl_mltl::evaluate_at_with_fairness(
        property,
        &state,
        0,
        &[5],
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 200_000,
            max_completions: 8,
            max_scratch_bytes: 2_000_000,
        },
        &mut host,
    )
    .expect("fairness completion is checked on the lasso");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::NoFairCompletion
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-5, TC-205"]
#[test]
fn nested_unbounded_future_does_not_reach_a_vacuous_tail() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1271),
            kind: DiscreteNodeKind::False,
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1272),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1273),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 1,
            },
        },
        DiscreteNode {
            occurrence_index: 3,
            subformula: PreparedSubformulaIdentity::new(1274),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 2,
            },
        },
        DiscreteNode {
            occurrence_index: 4,
            subformula: PreparedSubformulaIdentity::new(1275),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 3,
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
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(127), limits());
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(127),
        execution_stream(property),
        execution_limits(16),
        &mut host,
    )
    .expect("lasso word allocates");
    for (cursor, position, closes_loop, loop_start) in [
        (0, 0, false, None),
        (1, 1, false, None),
        (2, 2, false, None),
        (3, 3, false, None),
        (4, 4, false, None),
        (5, 5, false, None),
        (6, 6, false, None),
        (7, 7, false, None),
        (8, 8, false, None),
        (9, 9, false, None),
        (10, 0, true, Some(0)),
    ] {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    closes_loop,
                    loop_start,
                },
                &mut host,
            )
            .expect("lasso row advances");
    }
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 200_000,
            max_completions: 8,
            max_scratch_bytes: 2_000_000,
        },
        &mut host,
    )
    .expect("nested lasso formula evaluates");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::False
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-5"]
#[test]
fn boolean_only_lasso_does_not_pay_for_unbounded_future_windows() {
    let mut nodes = Vec::new();
    for index in 0..101_u64 {
        nodes.push(DiscreteNode {
            occurrence_index: index,
            subformula: PreparedSubformulaIdentity::new(1300 + index),
            kind: if index == 0 {
                DiscreteNodeKind::Atom { slot: 0 }
            } else {
                DiscreteNodeKind::Not { operand: index - 1 }
            },
        });
    }
    let slots = one_slot();
    let graph = DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile: "mltl.infinite-trace/v1",
        extent: DiscreteExtent::Open { origin: 0 },
        root: 100,
        prepared_formula: PreparedFormulaIdentity::new(1300),
        nodes: &nodes,
        atom_slots: &slots,
    };
    let mut preparation = limits();
    preparation.graph.max_nodes = 128;
    preparation.graph.max_work = 10_000;
    preparation.max_work = 10_000;
    preparation.max_plan_bytes = 100_000;
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(130), preparation);
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(130),
        execution_stream(property),
        ExecutionLimits {
            max_carried_positions: 4,
            max_storage_bytes: 2_000_000,
        },
        &mut host,
    )
    .expect("boolean lasso state allocates");
    for (cursor, closes_loop, loop_start) in [(0, false, None), (1, true, Some(0))] {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position: 0,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    closes_loop,
                    loop_start,
                },
                &mut host,
            )
            .expect("boolean lasso row advances");
    }
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 100_000,
            max_completions: 8,
            max_scratch_bytes: 8 * 1024 * 1024,
        },
        &mut host,
    )
    .expect("boolean-only query fits its scratch bound");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-4, TC-191"]
#[test]
fn zero_count_bounded_future_scans_the_recurrent_tied_positions() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1311),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1312),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1313),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 1,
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
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(131), limits());
    host.position_cells = vec![(3, slots[0].identity(), AtomCell::Known(true))];
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(131),
        execution_stream(property),
        execution_limits(8),
        &mut host,
    )
    .expect("zero-count lasso allocates");
    for position in 0..5 {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor: position,
                    position,
                    progressed: true,
                    counted_edge: false,
                    active: true,
                    closes_loop: false,
                    loop_start: None,
                },
                &mut host,
            )
            .expect("loop row advances");
    }
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 5,
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closes_loop: true,
                loop_start: Some(0),
            },
            &mut host,
        )
        .expect("zero-count loop closes");
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Counted,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 100_000,
            max_completions: 8,
            max_scratch_bytes: 1_000_000,
        },
        &mut host,
    )
    .expect("all tied loop positions are considered");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::False
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-4, FR-044-AC-5, TC-191"]
#[test]
fn zero_count_past_keeps_the_stem_witness_across_loop_visits() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1321),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1322),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1323),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 1,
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
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(132), limits());
    host.position_cells = vec![
        (0, slots[0].identity(), AtomCell::Known(true)),
        (1, slots[0].identity(), AtomCell::Known(false)),
    ];
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(132),
        execution_stream(property),
        execution_limits(4),
        &mut host,
    )
    .expect("stem and loop allocate");
    for (cursor, position, closes_loop, loop_start) in [
        (0, 0, false, None),
        (1, 1, false, None),
        (2, 1, true, Some(1)),
    ] {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position,
                    progressed: true,
                    counted_edge: false,
                    active: true,
                    closes_loop,
                    loop_start,
                },
                &mut host,
            )
            .expect("stem and loop rows advance");
    }
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Counted,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 100_000,
            max_completions: 8,
            max_scratch_bytes: 1_000_000,
        },
        &mut host,
    )
    .expect("stem witness remains in recurrent history");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
}

fn prepare_plan<'a>(
    graph: DiscreteGraphInput<'a>,
    registry: ExecutionRegistryIdentity,
    limits: PreparationLimits,
) -> (PreparedPlan<'a>, TestHost) {
    let mut host = TestHost::default();
    let plan = PreparedPlan::prepare(graph, registry, limits, &mut host)
        .expect("graph prepares within host limits");
    (plan, host)
}

fn atom_graph<'a>(
    profile: &'a str,
    extent: DiscreteExtent,
    nodes: &'a [DiscreteNode],
    slots: &'a [DiscreteAtomSlot],
) -> DiscreteGraphInput<'a> {
    DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile,
        extent,
        root: u64::try_from(nodes.len() - 1).expect("small graph"),
        prepared_formula: PreparedFormulaIdentity::new(9),
        nodes,
        atom_slots: slots,
    }
}

fn one_atom_nodes() -> [DiscreteNode; 1] {
    [DiscreteNode {
        occurrence_index: 0,
        subformula: PreparedSubformulaIdentity::new(101),
        kind: DiscreteNodeKind::Atom { slot: 0 },
    }]
}

fn one_slot() -> [DiscreteAtomSlot; 1] {
    [DiscreteAtomSlot::new(AtomSlotIdentity::new(501))]
}

#[cfg(feature = "independent-checking")]
fn lower_discrete_oracle_formula(
    formula: &tl_oracle::Formula,
    nodes: &mut Vec<DiscreteNode>,
) -> u64 {
    use tl_oracle::Formula as F;

    let interval = |interval: tl_oracle::Interval| match interval {
        tl_oracle::Interval::Closed { start, end } => DiscreteInterval {
            start: u64::try_from(start).expect("small interval start"),
            end: Some(u64::try_from(end).expect("small interval end")),
        },
        tl_oracle::Interval::Unbounded { start } => DiscreteInterval {
            start: u64::try_from(start).expect("small interval start"),
            end: None,
        },
    };
    let child =
        |formula: &F, nodes: &mut Vec<DiscreteNode>| lower_discrete_oracle_formula(formula, nodes);
    let kind = match formula {
        F::False => DiscreteNodeKind::False,
        F::True => DiscreteNodeKind::True,
        F::Atom(PropositionId(0)) => DiscreteNodeKind::Atom { slot: 0 },
        F::Atom(PropositionId(1)) => DiscreteNodeKind::Atom { slot: 1 },
        F::Atom(_) => panic!("the short corpus has only two proposition slots"),
        F::Not(operand) => DiscreteNodeKind::Not {
            operand: child(operand, nodes),
        },
        F::And(left, right) => DiscreteNodeKind::And {
            left: child(left, nodes),
            right: child(right, nodes),
        },
        F::Or(left, right) => DiscreteNodeKind::Or {
            left: child(left, nodes),
            right: child(right, nodes),
        },
        F::Implies(left, right) => DiscreteNodeKind::Implies {
            left: child(left, nodes),
            right: child(right, nodes),
        },
        F::Equivalent(left, right) => DiscreteNodeKind::Equivalent {
            left: child(left, nodes),
            right: child(right, nodes),
        },
        F::Future(range, operand) => DiscreteNodeKind::Future {
            interval: interval(*range),
            operand: child(operand, nodes),
        },
        F::Globally(range, operand) => DiscreteNodeKind::Globally {
            interval: interval(*range),
            operand: child(operand, nodes),
        },
        F::Until(range, left, right) => DiscreteNodeKind::Until {
            interval: interval(*range),
            left: child(left, nodes),
            right: child(right, nodes),
        },
        F::Release(range, left, right) => DiscreteNodeKind::Release {
            interval: interval(*range),
            left: child(left, nodes),
            right: child(right, nodes),
        },
        F::Once(range, operand) => DiscreteNodeKind::Once {
            interval: interval(*range),
            operand: child(operand, nodes),
        },
        F::Historically(range, operand) => DiscreteNodeKind::Historically {
            interval: interval(*range),
            operand: child(operand, nodes),
        },
        F::Since(range, left, right) => DiscreteNodeKind::Since {
            interval: interval(*range),
            left: child(left, nodes),
            right: child(right, nodes),
        },
        F::Triggered(range, left, right) => DiscreteNodeKind::Triggered {
            interval: interval(*range),
            left: child(left, nodes),
            right: child(right, nodes),
        },
        F::StrongPrevious(operand) => DiscreteNodeKind::StrongPrevious {
            operand: child(operand, nodes),
        },
    };
    let id = u64::try_from(nodes.len()).expect("small discrete formula");
    nodes.push(DiscreteNode {
        occurrence_index: id,
        subformula: PreparedSubformulaIdentity::new(20_000 + id),
        kind,
    });
    id
}

struct TestHost {
    value: bool,
    cell: Option<AtomCell>,
    cells: Vec<(AtomSlotIdentity, AtomCell)>,
    position_cells: Vec<(u64, AtomSlotIdentity, AtomCell)>,
    available: bool,
    availability_reads: u64,
    reads: u64,
    polls: u64,
    charged: u64,
    charge_events: Vec<u64>,
    reserve_requests: Vec<u64>,
    reserved: Arc<AtomicU64>,
    fail_read: Option<HostStop<u32>>,
    stop_cancel: Option<HostStop<u32>>,
    stop_charge: Option<HostStop<u32>>,
    stop_reserve: Option<HostStop<u32>>,
    reserve_short: Option<u64>,
    restore_binding: Option<(PreparedPropertyKey, ExecutionBindingIdentity)>,
    saved_carry: Option<FixtureCarry>,
    authentications: usize,
}

impl Default for TestHost {
    fn default() -> Self {
        Self {
            value: false,
            cell: None,
            cells: Vec::new(),
            position_cells: Vec::new(),
            available: true,
            availability_reads: 0,
            reads: 0,
            polls: 0,
            charged: 0,
            charge_events: Vec::new(),
            reserve_requests: Vec::new(),
            reserved: Arc::new(AtomicU64::new(0)),
            fail_read: None,
            stop_cancel: None,
            stop_charge: None,
            stop_reserve: None,
            reserve_short: None,
            restore_binding: None,
            saved_carry: None,
            authentications: 0,
        }
    }
}

impl ExecutionHost for TestHost {
    type Payload = u32;

    fn poll_cancel(&mut self) -> Result<(), HostStop<Self::Payload>> {
        self.polls += 1;
        self.stop_cancel.take().map_or(Ok(()), Err)
    }

    fn charge_work(&mut self, units: u64) -> Result<(), HostStop<Self::Payload>> {
        self.charged += units;
        self.charge_events.push(units);
        self.stop_charge.take().map_or(Ok(()), Err)
    }

    fn reserve_storage(
        &mut self,
        bytes: u64,
    ) -> Result<StorageReservation, HostStop<Self::Payload>> {
        self.reserve_requests.push(bytes);
        if let Some(stop) = self.stop_reserve.take() {
            return Err(stop);
        }
        let granted = bytes.saturating_sub(self.reserve_short.take().unwrap_or(0));
        self.reserved.fetch_add(granted, Ordering::Relaxed);
        let ledger = Arc::clone(&self.reserved);
        Ok(StorageReservation::new(granted, move |released| {
            ledger.fetch_sub(released, Ordering::Relaxed);
        }))
    }

    fn position_available(&mut self, _position: u64) -> Result<bool, HostStop<Self::Payload>> {
        self.availability_reads += 1;
        Ok(self.available)
    }

    fn read_atom(
        &mut self,
        _position: u64,
        slot: AtomSlotIdentity,
    ) -> Result<AtomCell, HostStop<Self::Payload>> {
        self.reads += 1;
        if let Some(stop) = self.fail_read.take() {
            return Err(stop);
        }
        Ok(self
            .position_cells
            .iter()
            .find_map(|(position, cell_slot, cell)| {
                (*position == _position && *cell_slot == slot).then_some(*cell)
            })
            .or_else(|| {
                self.cells
                    .iter()
                    .find_map(|(cell_slot, cell)| (*cell_slot == slot).then_some(*cell))
            })
            .or(self.cell)
            .unwrap_or(AtomCell::Known(self.value)))
    }
}

impl ExecutionRestoreHost for TestHost {
    fn authenticate_carry(
        &mut self,
        property: tl_mltl::PreparedProperty<'_, '_>,
        binding: ExecutionBindingIdentity,
        carry: &ExecutionCarryInput<'_>,
    ) -> Result<(), HostStop<Self::Payload>> {
        self.authentications += 1;
        if self.restore_binding != Some((property.key(), binding)) {
            return Err(HostStop::HostSpecific(91));
        }
        let Some((header, rows, cells)) = &self.saved_carry else {
            return Err(HostStop::HostSpecific(92));
        };
        if *header != carry.header || rows != carry.rows || cells != carry.cells {
            return Err(HostStop::HostSpecific(92));
        }
        Ok(())
    }
}

impl TestHost {
    fn expect_carry(&mut self, carry: ExecutionCarryInput<'_>) {
        self.saved_carry = Some((carry.header, carry.rows.to_vec(), carry.cells.to_vec()));
    }
}

fn execution_limits(max_carried_positions: u64) -> ExecutionLimits {
    ExecutionLimits {
        max_carried_positions,
        max_storage_bytes: 16_384,
    }
}

fn execution_stream(property: tl_mltl::PreparedProperty<'_, '_>) -> ExecutionStream {
    let extent = property.plan().graph().extent();
    let origin = match extent {
        DiscreteExtent::Closed { .. } => 0,
        DiscreteExtent::Open { origin } => origin,
    };
    ExecutionStream {
        extent,
        origin,
        cutoff: None,
        active: true,
    }
}

type FixtureCarry = (
    ExecutionCarryHeader,
    Vec<tl_mltl::CarriedPosition>,
    Vec<Option<AtomCell>>,
);

fn carry_data(state: &ExecutionState<'_, '_>) -> FixtureCarry {
    let mut rows = Vec::new();
    let mut cells = Vec::new();
    for offset in 0..state.carried_len() {
        let (row, row_cells) = state.carry_row(offset).expect("carried row");
        rows.push(row);
        cells.extend_from_slice(row_cells);
    }
    (state.carry_header(), rows, cells)
}

fn transition_input(position: u64) -> AdvanceInput {
    AdvanceInput {
        cursor: position * 2,
        position,
        progressed: position.is_multiple_of(2),
        counted_edge: position.is_multiple_of(2),
        active: position != 2,
        #[cfg(feature = "infinite-trace")]
        closes_loop: false,
        #[cfg(feature = "infinite-trace")]
        loop_start: None,
    }
}

#[doc = "Trace: TC-211, FR-043-AC-13"]
#[cfg(any())]
#[test]
fn bounded_future_checkpoint_restores_evicted_facts_without_observation_reads() {
    let nodes = [
        one_atom_nodes()[0],
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1002),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(3),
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
    let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(17), limits());
    let property = plan.property();
    let program = property.residual_program().unwrap();
    let binding = ExecutionBindingIdentity::new(5);
    let stream = execution_stream(property);
    let execution_limits = execution_limits(1);
    let retention = ResidualLimits {
        detail: ResidualDetail::OrderedSupport,
        max_evidence_keys: 3,
        max_undo_bytes: 4096,
    };
    let evaluation = DiscreteEvaluationLimits {
        max_diagnostic_polls: 10,
        max_work: 1_000,
        max_completions: 4,
        max_scratch_bytes: 100_000,
    };
    let observations = [
        AtomCell::Known(false),
        AtomCell::Known(false),
        AtomCell::Conflicting(AtomCellIdentity::new(77)),
        AtomCell::Known(true),
        AtomCell::Known(false),
    ];
    // These prefixes exercise empty state, an empty window at a live origin,
    // an observed false window, an unknown window, and an evicted true witness.
    for (prefix, expected) in [
        (0, None),
        (1, Some(DiscreteEvaluationPossibilities::False)),
        (2, Some(DiscreteEvaluationPossibilities::False)),
        (3, Some(DiscreteEvaluationPossibilities::Both)),
        (4, Some(DiscreteEvaluationPossibilities::True)),
        (5, Some(DiscreteEvaluationPossibilities::True)),
    ] {
        let mut original_host = TestHost::default();
        let mut original = program
            .start(
                binding,
                stream,
                execution_limits,
                "original",
                retention,
                &mut original_host,
            )
            .unwrap();
        let mut previous_undo = None;
        for (ordinal, cell) in observations[..prefix].iter().copied().enumerate() {
            original_host.cell = Some(cell);
            previous_undo = original
                .advance(transition_input(ordinal as u64), &mut original_host)
                .unwrap()
                .1;
        }
        let fixture = residual_data(&original);
        let request = ResidualRestoreRequest {
            binding,
            stream,
            execution_limits,
            activation: "original",
            limits: retention,
            checkpoint: residual_input(&fixture),
        };
        let make_host = || TestHost {
            residual_context: Some((property.key(), binding, stream, "original")),
            saved_residual: Some(fixture.clone()),
            ..TestHost::default()
        };
        let mut host = make_host();
        let mut restored = program.restore(request.clone(), &mut host).unwrap();
        assert_eq!(
            (host.authentications, host.availability_reads, host.reads),
            (1, 0, 0)
        );
        assert_eq!(residual_data(&restored), fixture);
        if matches!(prefix, 1 | 4) {
            let mut malformed = request.clone();
            let header = &mut malformed.checkpoint.header;
            if prefix == 1 {
                header.unknowns = 1;
            } else {
                header.first_reason = None;
                header.lower_decisive = None;
                header.upper_decisive = None;
            }
            let mut malformed_host = make_host();
            malformed_host.saved_residual.as_mut().unwrap().0 = *header;
            assert_eq!(
                program.restore(malformed, &mut malformed_host).unwrap_err(),
                ResidualRestoreError::InvalidContinuation
            );
            assert_eq!(malformed_host.authentications, 1);
            assert_eq!(malformed_host.reads, 0);
        }
        if let Some(undo) = &mut previous_undo {
            assert_eq!(
                restored.rollback(undo),
                Err(ExecutionRollbackError::ForeignState)
            );
        }
        if let Some(expected) = expected {
            let closure = closure_at((prefix - 1) as u64);
            let (before, undo) = original
                .close(closure, evaluation, &mut original_host)
                .unwrap();
            let (after, resumed_undo) = restored.close(closure, evaluation, &mut host).unwrap();
            assert_eq!(before.completed, after.completed);
            assert_eq!(after.detail, ResidualDetail::OrderedSupport);
            assert_eq!(after.completed[0].possibilities, expected);
            assert_eq!(
                after.completed[0].support.len(),
                prefix.saturating_sub(1).min(3)
            );
            assert_eq!(host.reads, 0);
            if prefix == 5 {
                let record = &after.completed[0];
                assert_eq!(record.position, 0);
                assert_eq!(
                    record.reason,
                    Some(DiscreteEvaluationReason::ConflictingCell)
                );
                assert_eq!(record.decisive_position, Some(3));
                assert_eq!(
                    restored.execution().carried_position(0).unwrap().position,
                    4
                );
            }
            original.rollback(&mut undo.unwrap()).unwrap();
            restored.rollback(&mut resumed_undo.unwrap()).unwrap();
        }
        for (ordinal, cell) in observations.iter().copied().enumerate().skip(prefix) {
            original_host.cell = Some(cell);
            host.cell = Some(cell);
            assert_eq!(
                original
                    .advance(transition_input(ordinal as u64), &mut original_host)
                    .unwrap()
                    .0,
                restored
                    .advance(transition_input(ordinal as u64), &mut host)
                    .unwrap()
                    .0,
            );
        }
        assert_eq!(residual_data(&original), residual_data(&restored));
        assert_eq!(host.reads, (observations.len() - prefix) as u64);
        if prefix == observations.len() {
            check_checkpoint_refusals(program, request, make_host);
        }
    }
}

#[doc = "Trace: TC-212, FR-043-AC-13"]
#[cfg(any())]
#[test]
fn bounded_future_checkpoint_refuses_impossible_evicted_history() {
    #[derive(Clone, Copy)]
    enum Corruption {
        UnknownWitness,
        UnknownCount,
        WitnessPosition(u64),
        AnchorCursor,
        #[cfg(feature = "infinite-trace")]
        LoopStart,
    }

    struct Case {
        window: (u64, u64),
        positions: [u64; 4],
        retained: AtomCell,
        corrupt: Corruption,
    }
    let cases = [
        Case {
            window: (1, 2),
            positions: [0, 1, 2, 3],
            retained: AtomCell::Missing(AtomCellIdentity::new(90)),
            corrupt: Corruption::UnknownWitness,
        },
        Case {
            window: (1, 2),
            positions: [0, 1, 2, 3],
            retained: AtomCell::Known(false),
            corrupt: Corruption::UnknownCount,
        },
        Case {
            window: (2, 2),
            positions: [0, 1, 2, 3],
            retained: AtomCell::Known(false),
            corrupt: Corruption::WitnessPosition(1),
        },
        Case {
            window: (1, 1),
            positions: [0, 2, 4, 6],
            retained: AtomCell::Known(false),
            corrupt: Corruption::WitnessPosition(5),
        },
        Case {
            window: (2, 2),
            positions: [0, 2, 4, 6],
            retained: AtomCell::Known(false),
            corrupt: Corruption::AnchorCursor,
        },
        #[cfg(feature = "infinite-trace")]
        Case {
            window: (2, 2),
            positions: [0, 2, 4, 6],
            retained: AtomCell::Known(false),
            corrupt: Corruption::LoopStart,
        },
    ];
    for Case {
        window: (start, end),
        positions,
        retained,
        corrupt,
    } in cases
    {
        let nodes = [
            one_atom_nodes()[0],
            DiscreteNode {
                occurrence_index: 1,
                subformula: PreparedSubformulaIdentity::new(1002),
                kind: DiscreteNodeKind::Future {
                    interval: DiscreteInterval {
                        start,
                        end: Some(end),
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
        let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(17), limits());
        let property = plan.property();
        let program = property.residual_program().unwrap();
        let binding = ExecutionBindingIdentity::new(5);
        let stream = execution_stream(property);
        let execution_limits = execution_limits(1);
        for detail in [ResidualDetail::OrderedSupport, ResidualDetail::OutcomeOnly] {
            let limits = ResidualLimits {
                detail,
                max_evidence_keys: 2,
                max_undo_bytes: 4096,
            };
            let mut host = TestHost::default();
            let mut original = program
                .start(
                    binding,
                    stream,
                    execution_limits,
                    "original",
                    temporal_limits,
                    &mut host,
                )
                .unwrap();
            for (position, cell) in positions
                .into_iter()
                .zip([AtomCell::Known(false); 3].into_iter().chain([retained]))
            {
                host.cell = Some(cell);
                assert_eq!(
                    original
                        .advance(transition_input(position), &mut host)
                        .unwrap()
                        .0,
                    AdvanceResult::Observed
                );
            }
            let fixture = residual_data(&original);
            let restore = |fixture: &FixtureResidual| {
                let mut host = TestHost {
                    residual_context: Some((property.key(), binding, stream, "original")),
                    saved_residual: Some(fixture.clone()),
                    ..TestHost::default()
                };
                let result = program.restore(
                    ResidualRestoreRequest {
                        binding,
                        stream,
                        execution_limits,
                        activation: "original",
                        limits,
                        checkpoint: residual_input(fixture),
                    },
                    &mut host,
                );
                assert_eq!(
                    (host.authentications, host.availability_reads, host.reads),
                    (1, 0, 0)
                );
                (result, host)
            };
            let (restored, mut host) = restore(&fixture);
            let mut restored = restored.unwrap();
            assert_eq!(residual_data(&restored), fixture);
            let evaluation = DiscreteEvaluationLimits {
                max_diagnostic_polls: 10,
                max_work: 1_000,
                max_completions: 4,
                max_scratch_bytes: 100_000,
            };
            let (batch, _undo) = restored
                .close(closure_at(positions[3]), evaluation, &mut host)
                .unwrap();
            assert_eq!(
                batch.completed[0].possibilities,
                DiscreteEvaluationPossibilities::False
            );
            assert_eq!(host.reads, 0);

            let mut malformed = fixture;
            let key = |position| tl_mltl::AtomCellKey {
                position,
                slot: slots[0].identity(),
            };
            match corrupt {
                Corruption::UnknownWitness => {
                    // All reported unknowns already belong to the retained row outside
                    // the window. The evicted upper witness requires another one.
                    malformed.0.first_reason = Some(DiscreteEvaluationReason::MissingCell);
                    malformed.0.upper_decisive = Some(key(positions[start as usize]));
                    malformed.0.upper_ordinal = Some(start);
                }
                Corruption::UnknownCount => malformed.0.unknowns = 2,
                Corruption::WitnessPosition(position) => {
                    if detail == ResidualDetail::OrderedSupport {
                        malformed.2[0].position = position;
                    } else {
                        // Supply a consistent witness pair to reach the coordinate
                        // feasibility check without supplying a support sequence.
                        malformed.0.lower_decisive = Some(key(position));
                        malformed.0.upper_decisive = Some(key(position));
                        malformed.0.lower_ordinal = Some(start);
                        malformed.0.upper_ordinal = Some(start);
                    }
                }
                Corruption::AnchorCursor => malformed.0.anchor.as_mut().unwrap().cursor = 10,
                #[cfg(feature = "infinite-trace")]
                Corruption::LoopStart => malformed.0.anchor.as_mut().unwrap().loop_start = Some(0),
            }
            let (refusal, _) = restore(&malformed);
            assert_eq!(
                refusal.unwrap_err(),
                ResidualRestoreError::InvalidContinuation
            );
        }
    }
}

#[cfg(any())]
fn check_checkpoint_refusals(
    program: ResidualProgram<'_, '_>,
    request: ResidualRestoreRequest<'_, &'static str>,
    make_host: impl Fn() -> TestHost,
) {
    let check = |request, mut host: TestHost, error| {
        assert_eq!(program.restore(request, &mut host).unwrap_err(), error);
        assert_eq!((host.availability_reads, host.reads), (0, 0));
    };
    let mut legacy = request.clone();
    legacy.checkpoint.header.version = 0;
    check(
        legacy,
        make_host(),
        ResidualRestoreError::UnsupportedVersion { version: 0 },
    );
    let mut wrong_program = request.clone();
    wrong_program.checkpoint.header.program_version += 1;
    check(
        wrong_program,
        make_host(),
        ResidualRestoreError::ProgramMismatch,
    );
    let mut wrong_detail = request.clone();
    wrong_detail.limits.detail = ResidualDetail::OutcomeOnly;
    check(
        wrong_detail,
        make_host(),
        ResidualRestoreError::DetailMismatch,
    );
    let mut forged_detail = request.clone();
    forged_detail.limits.detail = ResidualDetail::OutcomeOnly;
    forged_detail.checkpoint.header.detail = ResidualDetail::OutcomeOnly;
    forged_detail.checkpoint.evidence = &[];
    check(
        forged_detail,
        make_host(),
        ResidualRestoreError::Host(HostStop::HostSpecific(92)),
    );
    let mut missing_support = request.clone();
    missing_support.checkpoint.evidence = &[];
    let mut missing_host = make_host();
    missing_host.saved_residual.as_mut().unwrap().2.clear();
    check(
        missing_support,
        missing_host,
        ResidualRestoreError::InvalidContinuation,
    );
    let mut wrong_activation = request.clone();
    wrong_activation.activation = "another activation";
    check(
        wrong_activation,
        make_host(),
        ResidualRestoreError::Host(HostStop::HostSpecific(91)),
    );
    let mut wrong_binding = request.clone();
    wrong_binding.binding = ExecutionBindingIdentity::new(99);
    check(
        wrong_binding,
        make_host(),
        ResidualRestoreError::Host(HostStop::HostSpecific(91)),
    );
    let mut wrong_reason = request.clone();
    wrong_reason.checkpoint.header.first_reason = Some(DiscreteEvaluationReason::MissingCell);
    check(
        wrong_reason,
        make_host(),
        ResidualRestoreError::Host(HostStop::HostSpecific(92)),
    );
    let mut malformed = request.clone();
    malformed.checkpoint.header.lower_decisive = None;
    malformed.checkpoint.header.upper_decisive = None;
    let mut malformed_host = make_host();
    malformed_host.saved_residual.as_mut().unwrap().0 = malformed.checkpoint.header;
    check(
        malformed,
        malformed_host,
        ResidualRestoreError::InvalidContinuation,
    );
    let mut cancelled = make_host();
    cancelled.stop_cancel = Some(HostStop::Cancelled(19));
    check(
        request.clone(),
        cancelled,
        ResidualRestoreError::Host(HostStop::Cancelled(19)),
    );

    let mut ring_short = request.clone();
    ring_short.execution_limits.max_storage_bytes = 1;
    let mut host = make_host();
    assert!(matches!(
        program.restore(ring_short, &mut host),
        Err(ResidualRestoreError::Execution(
            ExecutionRestoreError::Execution(ExecutionError::StorageLimitTooSmall { limit: 1, .. })
        ))
    ));
    assert_eq!((host.availability_reads, host.reads), (0, 0));

    let mut short = request;
    short.limits.max_evidence_keys = 1;
    check(
        short,
        make_host(),
        ResidualRestoreError::Retention(ResidualError::EvidenceLimit),
    );
}

#[doc = "Trace: TC-207, FR-043-AC-10"]
#[test]
fn handoff_restores_wrapped_carry_and_checks_owner_limits_before_replay() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.online-prefix/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(1), limits());
    let property = plan.property();
    let binding = ExecutionBindingIdentity::new(2);
    let stream = execution_stream(property);
    let limits = execution_limits(3);
    let mut original = ExecutionState::new(property, binding, stream, limits, &mut host).unwrap();
    for (position, cell) in [
        AtomCell::Known(false),
        AtomCell::Known(false),
        AtomCell::Known(true),
        AtomCell::Missing(AtomCellIdentity::new(80)),
        AtomCell::Conflicting(AtomCellIdentity::new(81)),
    ]
    .into_iter()
    .enumerate()
    {
        host.cell = Some(cell);
        original
            .advance(property, transition_input(position as u64), &mut host)
            .unwrap();
    }
    original
        .record_usage(tl_mltl::ExecutionUsageDelta {
            captures: 2,
            evaluation_steps: 7,
            visited_states: 9,
            lineage_entries: 5,
            result_bytes: 100,
            ..Default::default()
        })
        .unwrap();
    let (header, rows, cells) = carry_data(&original);
    assert_eq!(
        rows.iter().map(|row| row.position).collect::<Vec<_>>(),
        [2, 3, 4]
    );
    let input = ExecutionCarryInput {
        header,
        rows: &rows,
        cells: &cells,
    };
    let mut restored_host = TestHost {
        restore_binding: Some((property.key(), binding)),
        ..TestHost::default()
    };
    restored_host.expect_carry(input);
    let (foreign_plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(3), self::limits());
    let foreign = foreign_plan.property();
    for (property, binding) in [
        (foreign, binding),
        (property, ExecutionBindingIdentity::new(4)),
    ] {
        assert_eq!(
            ExecutionState::restore(property, binding, stream, limits, input, &mut restored_host)
                .unwrap_err(),
            ExecutionRestoreError::Execution(ExecutionError::Host(HostStop::HostSpecific(91)))
        );
    }
    let bad_version = ExecutionCarryInput {
        header: ExecutionCarryHeader {
            version: u16::MAX,
            ..header
        },
        ..input
    };
    assert_eq!(
        ExecutionState::restore(
            property,
            binding,
            stream,
            limits,
            bad_version,
            &mut restored_host
        )
        .unwrap_err(),
        ExecutionRestoreError::UnsupportedVersion { version: u16::MAX }
    );
    restored_host.stop_cancel = Some(HostStop::Cancelled(11));
    assert_eq!(
        ExecutionState::restore(property, binding, stream, limits, input, &mut restored_host)
            .unwrap_err(),
        ExecutionRestoreError::Execution(ExecutionError::Host(HostStop::Cancelled(11)))
    );
    let mut different_cells = cells.clone();
    different_cells[0] = Some(AtomCell::Known(false));
    let mut different_header = header;
    different_header.usage.captures += 1;
    for mutated in [
        ExecutionCarryInput {
            cells: &different_cells,
            ..input
        },
        ExecutionCarryInput {
            header: different_header,
            ..input
        },
    ] {
        assert_eq!(
            ExecutionState::restore(
                property,
                binding,
                stream,
                limits,
                mutated,
                &mut restored_host
            )
            .unwrap_err(),
            ExecutionRestoreError::Execution(ExecutionError::Host(HostStop::HostSpecific(92)))
        );
    }
    let mut malformed = rows.clone();
    malformed[1].cursor = malformed[0].cursor;
    let malformed = ExecutionCarryInput {
        rows: &malformed,
        ..input
    };
    restored_host.expect_carry(malformed);
    assert_eq!(
        ExecutionState::restore(
            property,
            binding,
            stream,
            limits,
            malformed,
            &mut restored_host
        )
        .unwrap_err(),
        ExecutionRestoreError::InvalidRow { index: 1 }
    );
    let mut impossible_usage = header;
    impossible_usage.usage.valuations = 3;
    let impossible = ExecutionCarryInput {
        header: impossible_usage,
        ..input
    };
    restored_host.expect_carry(impossible);
    assert_eq!(
        ExecutionState::restore(
            property,
            binding,
            stream,
            limits,
            impossible,
            &mut restored_host
        )
        .unwrap_err(),
        ExecutionRestoreError::InvalidUsage
    );
    restored_host.expect_carry(input);
    assert!(matches!(
        ExecutionState::restore(
            property,
            binding,
            stream,
            ExecutionLimits {
                max_storage_bytes: 1,
                ..limits
            },
            input,
            &mut restored_host
        ),
        Err(ExecutionRestoreError::Execution(
            ExecutionError::StorageLimitTooSmall { limit: 1, .. }
        ))
    ));
    assert_eq!(restored_host.availability_reads, 0);
    let mut restored =
        ExecutionState::restore(property, binding, stream, limits, input, &mut restored_host)
            .unwrap();
    assert_eq!(restored_host.reads, 0, "restoring never reruns atom reads");
    assert_eq!(carry_data(&restored), (header, rows, cells));
    assert_eq!(
        restored.advance(property, transition_input(4), &mut restored_host),
        Err(ExecutionError::PositionOrder)
    );
    host.cell = None;
    for position in [5, 6] {
        assert_eq!(
            original.advance(property, transition_input(position), &mut host),
            restored.advance(property, transition_input(position), &mut restored_host)
        );
        assert_eq!(carry_data(&original), carry_data(&restored));
    }
    assert_eq!(restored_host.reads, 2);
}

#[doc = "Trace: TC-208, FR-043-AC-11"]
#[test]
fn handoff_undo_restores_overwritten_rows_and_requires_original_lifo_state() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.online-prefix/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(1), limits());
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(1),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .unwrap();
    let mut foreign = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(1),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .unwrap();
    for position in [0, 1] {
        host.value = position == 0;
        state
            .advance(property, transition_input(position), &mut host)
            .unwrap();
    }
    let prior = carry_data(&state);
    host.fail_read = Some(HostStop::ReadFailure(21));
    assert_eq!(
        state
            .advance_reversible(property, transition_input(2), &mut host)
            .unwrap_err(),
        ExecutionError::Host(HostStop::ReadFailure(21))
    );
    assert_eq!(carry_data(&state), prior);
    let (_, Some(mut first)) = state
        .advance_reversible(property, transition_input(2), &mut host)
        .unwrap()
    else {
        panic!("first mutation requires undo")
    };
    let (_, Some(mut second)) = state
        .advance_reversible(property, transition_input(3), &mut host)
        .unwrap()
    else {
        panic!("second mutation requires undo")
    };
    let mut usage = state
        .record_usage_reversible(tl_mltl::ExecutionUsageDelta {
            captures: 1,
            evaluation_steps: 4,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        foreign.rollback(&mut first),
        Err(ExecutionRollbackError::ForeignState)
    );
    assert_eq!(
        state.rollback(&mut first),
        Err(ExecutionRollbackError::OutOfOrder)
    );
    assert_eq!(
        state.rollback(&mut second),
        Err(ExecutionRollbackError::OutOfOrder)
    );
    let reads = host.reads;
    state.rollback(&mut usage).unwrap();
    state.rollback(&mut second).unwrap();
    state.rollback(&mut first).unwrap();
    assert_eq!(host.reads, reads);
    assert_eq!(carry_data(&state), prior);
    state
        .advance(property, transition_input(2), &mut host)
        .unwrap();
    assert_eq!(
        state.rollback(&mut first),
        Err(ExecutionRollbackError::Consumed)
    );
}

#[doc = "Trace: TC-207, TC-208, FR-043-AC-10, FR-043-AC-11"]
#[test]
fn handoff_closed_synthetic_overwrite_restores_carry_without_observing() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 0 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(1), limits());
    let property = plan.property();
    let binding = ExecutionBindingIdentity::new(1);
    let stream = execution_stream(property);
    let limits = execution_limits(1);
    let mut state = ExecutionState::new(property, binding, stream, limits, &mut host).unwrap();
    state
        .advance(property, transition_input(0), &mut host)
        .unwrap();
    let prior = carry_data(&state);
    let prior_callbacks = (host.availability_reads, host.reads);
    let (result, undo) = state
        .advance_reversible(property, transition_input(1), &mut host)
        .unwrap();
    assert_eq!(result, AdvanceResult::SyntheticFalse);
    assert_eq!((host.availability_reads, host.reads), prior_callbacks);
    let (header, rows, cells) = carry_data(&state);
    assert_eq!(cells, [None]);
    assert_eq!((header.usage.positions, header.usage.valuations), (2, 1));
    let input = ExecutionCarryInput {
        header,
        rows: &rows,
        cells: &cells,
    };
    let mut restored_host = TestHost {
        restore_binding: Some((property.key(), binding)),
        ..TestHost::default()
    };
    restored_host.expect_carry(input);
    let restored =
        ExecutionState::restore(property, binding, stream, limits, input, &mut restored_host)
            .unwrap();
    let impossible = ExecutionCarryInput {
        header: ExecutionCarryHeader {
            usage: tl_mltl::ExecutionUsage {
                valuations: 2,
                ..header.usage
            },
            ..header
        },
        ..input
    };
    // Authenticated shape alone cannot account for a second observation.
    restored_host.expect_carry(impossible);
    assert_eq!(
        ExecutionState::restore(
            property,
            binding,
            stream,
            limits,
            impossible,
            &mut restored_host
        )
        .unwrap_err(),
        ExecutionRestoreError::InvalidUsage
    );
    assert_eq!(carry_data(&restored), (header, rows, cells));
    assert_eq!(restored_host.reads, 0);
    state.rollback(&mut undo.unwrap()).unwrap();
    assert_eq!(carry_data(&state), prior);
}

#[doc = "Trace: TC-207, FR-043-AC-10"]
#[test]
fn handoff_closed_wrapped_usage_respects_cutoff_and_sparse_positions() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 10 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(1), limits());
    let property = plan.property();
    let binding = ExecutionBindingIdentity::new(1);
    let stream = ExecutionStream {
        origin: 2,
        cutoff: Some(3),
        ..execution_stream(property)
    };
    let limits = execution_limits(1);
    let mut state = ExecutionState::new(property, binding, stream, limits, &mut host).unwrap();
    for position in [3, 6, 7, 9] {
        state
            .advance(property, transition_input(position), &mut host)
            .unwrap();
    }
    let (header, rows, cells) = carry_data(&state);
    assert_eq!((header.usage.positions, header.usage.valuations), (4, 1));
    let input = ExecutionCarryInput {
        header,
        rows: &rows,
        cells: &cells,
    };
    let mut restore_host = TestHost {
        restore_binding: Some((property.key(), binding)),
        ..TestHost::default()
    };
    // Three visits could be real by the row count alone, but there are only
    // two possible observations between origin and cutoff.
    let impossible = ExecutionCarryInput {
        header: ExecutionCarryHeader {
            usage: tl_mltl::ExecutionUsage {
                valuations: 3,
                ..header.usage
            },
            ..header
        },
        ..input
    };
    restore_host.expect_carry(impossible);
    assert_eq!(
        ExecutionState::restore(
            property,
            binding,
            stream,
            limits,
            impossible,
            &mut restore_host
        )
        .unwrap_err(),
        ExecutionRestoreError::InvalidUsage
    );
    assert_eq!(restore_host.reads, 0);
    restore_host.expect_carry(input);
    let restored =
        ExecutionState::restore(property, binding, stream, limits, input, &mut restore_host)
            .unwrap();
    assert_eq!(carry_data(&restored), (header, rows, cells));
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: TC-207, FR-043-AC-10"]
#[test]
fn handoff_restores_lasso_closing_row_without_observing() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(1), limits());
    let property = plan.property();
    let binding = ExecutionBindingIdentity::new(1);
    let stream = execution_stream(property);
    let limits = execution_limits(3);
    let mut state = ExecutionState::new(property, binding, stream, limits, &mut host).unwrap();
    state
        .advance(property, transition_input(0), &mut host)
        .unwrap();
    host.value = true;
    state
        .advance(property, transition_input(1), &mut host)
        .unwrap();
    let closing = AdvanceInput {
        cursor: 4,
        closes_loop: true,
        loop_start: Some(0),
        ..transition_input(0)
    };
    state.advance(property, closing, &mut host).unwrap();
    let (header, rows, cells) = carry_data(&state);
    assert_eq!((header.usage.positions, header.usage.valuations), (3, 2));
    assert_eq!(
        cells,
        [
            Some(AtomCell::Known(false)),
            Some(AtomCell::Known(true)),
            Some(AtomCell::Known(false))
        ]
    );
    let input = ExecutionCarryInput {
        header,
        rows: &rows,
        cells: &cells,
    };
    let mut restored_host = TestHost {
        restore_binding: Some((property.key(), binding)),
        ..TestHost::default()
    };
    restored_host.expect_carry(input);
    let restored =
        ExecutionState::restore(property, binding, stream, limits, input, &mut restored_host)
            .unwrap();
    assert_eq!(restored_host.reads, 0);
    assert_eq!(carry_data(&restored), (header, rows, cells));
}

#[doc = "Trace: TC-210, FR-044-AC-13, FR-114-AC-5"]
#[cfg(any())]
#[test]
fn bounded_future_residual_checks_finite_tail_position() {
    let nodes = [
        one_atom_nodes()[0],
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1002),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let evaluation = DiscreteEvaluationLimits {
        max_diagnostic_polls: 10,
        max_work: 100,
        max_completions: 1,
        max_scratch_bytes: 16_384,
    };
    for origin in [u64::MAX - 1, u64::MAX] {
        let graph = atom_graph(
            "mltl.online-prefix/v1",
            DiscreteExtent::Open { origin },
            &nodes,
            &slots,
        );
        let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(1), limits());
        let property = plan.property();
        let stream = execution_stream(property);
        let binding = ExecutionBindingIdentity::new(1);
        let mut host = TestHost {
            value: true,
            ..TestHost::default()
        };
        let mut retained =
            ExecutionState::new(property, binding, stream, execution_limits(1), &mut host).unwrap();
        let mut residual = property
            .residual_program()
            .unwrap()
            .start(
                binding,
                stream,
                execution_limits(1),
                "origin",
                ResidualLimits {
                    detail: ResidualDetail::OutcomeOnly,
                    max_evidence_keys: 1,
                    max_undo_bytes: 4096,
                },
                &mut host,
            )
            .unwrap();
        let input = AdvanceInput {
            position: origin,
            ..transition_input(0)
        };
        retained.advance(property, input, &mut host).unwrap();
        drop(residual.advance(input, &mut host).unwrap().1);
        let closure = ExecutionClosure {
            last: Some(ExecutionEnd {
                cursor: input.cursor,
                position: origin,
            }),
        };
        drop(retained.close(property, closure, &mut host).unwrap());
        let open = residual_data(&residual);
        let callbacks = (host.availability_reads, host.reads);
        let expected = tl_mltl::evaluate_at(
            property,
            &retained,
            input.cursor,
            DistanceMode::Position,
            evaluation,
            &mut host,
        );
        if origin == u64::MAX {
            assert_eq!(
                expected,
                Err(tl_mltl::DiscreteEvaluationError::CountOverflow)
            );
            assert_eq!(
                residual.close(closure, evaluation, &mut host).unwrap_err(),
                ResidualError::Evaluation(tl_mltl::DiscreteEvaluationError::CountOverflow)
            );
        } else {
            let (batch, undo) = residual.close(closure, evaluation, &mut host).unwrap();
            assert_eq!(batch.evaluation, expected.unwrap());
            assert_eq!(
                batch.completed[0].possibilities,
                DiscreteEvaluationPossibilities::False
            );
            assert!(batch.completed[0].support.is_empty());
            residual.rollback(&mut undo.unwrap()).unwrap();
        }
        assert_eq!(residual.execution().closure(), None);
        assert_eq!(residual_data(&residual), open);
        assert_eq!((host.availability_reads, host.reads), callbacks);
    }
}

#[doc = "Trace: TC-210, FR-044-AC-13"]
#[cfg(any())]
#[test]
fn bounded_future_residual_preserves_evicted_origin_and_ordered_evidence() {
    let nodes = [
        one_atom_nodes()[0],
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1002),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(2),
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
    let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(1), limits());
    let property = plan.property();
    let program = property.residual_program().unwrap();
    assert_eq!(program.version(), RESIDUAL_PROGRAM_V1);
    assert_eq!(program.property_key(), property.key());
    assert_eq!(
        program.instruction(),
        ResidualInstruction::ExistsOverPositions {
            atom: slots[0].identity(),
            start: 1,
            end: 2,
        }
    );
    let unsupported_nodes = one_atom_nodes();
    let unsupported_graph = atom_graph(
        "mltl.online-prefix/v1",
        DiscreteExtent::Open { origin: 0 },
        &unsupported_nodes,
        &slots,
    );
    let (unsupported, _) = prepare_plan(
        unsupported_graph,
        ExecutionRegistryIdentity::new(2),
        limits(),
    );
    assert!(unsupported.property().residual_program().is_none());
    let binding = ExecutionBindingIdentity::new(1);
    let stream = execution_stream(property);
    let residual_limits = ResidualLimits {
        detail: ResidualDetail::OrderedSupport,
        max_evidence_keys: 2,
        max_undo_bytes: 4096,
    };
    let eval_limits = DiscreteEvaluationLimits {
        max_diagnostic_polls: 1,
        max_work: 1_000,
        max_completions: 4,
        max_scratch_bytes: 100_000,
    };
    let closure = ExecutionClosure {
        last: Some(ExecutionEnd {
            cursor: transition_input(3).cursor,
            position: 3,
        }),
    };
    let inputs = [
        AtomCell::Missing(AtomCellIdentity::new(83)),
        AtomCell::Conflicting(AtomCellIdentity::new(84)),
        AtomCell::Known(true),
        AtomCell::Known(false),
    ];
    let mut retained_host = TestHost::default();
    let mut residual_host = TestHost::default();
    let mut retained = ExecutionState::new(
        property,
        binding,
        stream,
        execution_limits(4),
        &mut retained_host,
    )
    .unwrap();
    let mut residual = program
        .start(
            binding,
            stream,
            execution_limits(1),
            "origin",
            residual_limits,
            &mut residual_host,
        )
        .unwrap();
    assert_eq!(residual.activation(), &"origin");
    let mut last = None;
    for (position, cell) in inputs.into_iter().enumerate() {
        let input = transition_input(position as u64);
        retained_host.cell = Some(cell);
        residual_host.cell = Some(cell);
        assert_eq!(
            retained
                .advance(property, input, &mut retained_host)
                .unwrap(),
            AdvanceResult::Observed
        );
        if position == 2 {
            let before = carry_data(residual.execution());
            residual_host.cell = Some(AtomCell::Missing(AtomCellIdentity::new(85)));
            let mut undo = residual
                .advance(input, &mut residual_host)
                .unwrap()
                .1
                .unwrap();
            residual.rollback(&mut undo).unwrap();
            assert_eq!(carry_data(residual.execution()), before);
            residual_host.cell = Some(cell);
        }
        let (result, undo) = residual.advance(input, &mut residual_host).unwrap();
        assert_eq!(result, AdvanceResult::Observed);
        last = undo;
    }
    let prior = carry_data(residual.execution());
    assert_eq!(
        prior.1.iter().map(|row| row.position).collect::<Vec<_>>(),
        [3]
    );
    residual.rollback(last.as_mut().unwrap()).unwrap();
    assert_eq!(residual.execution().usage().positions, 3);
    drop(
        residual
            .advance(transition_input(3), &mut residual_host)
            .unwrap()
            .1,
    );
    assert_eq!(carry_data(residual.execution()), prior);

    let retained_reads = (retained_host.reads, retained_host.availability_reads);
    let residual_reads = (residual_host.reads, residual_host.availability_reads);
    let mut retained_close = retained
        .close(property, closure, &mut retained_host)
        .unwrap();
    let expected = tl_mltl::evaluate_at(
        property,
        &retained,
        0,
        DistanceMode::Position,
        eval_limits,
        &mut retained_host,
    )
    .unwrap();
    let (actual, undo) = residual
        .close(closure, eval_limits, &mut residual_host)
        .unwrap();
    assert_eq!(actual.completed, expected.completed);
    let result = &actual.completed[0];
    assert_eq!(result.position, 0);
    assert_eq!(
        result.reason,
        Some(DiscreteEvaluationReason::ConflictingCell)
    );
    assert_eq!(result.possibilities, DiscreteEvaluationPossibilities::True);
    assert_eq!(result.decisive_position, Some(2));
    assert_eq!(
        result
            .support
            .iter()
            .map(|key| key.position)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    let mut undo = undo.unwrap();
    residual.rollback(&mut undo).unwrap();
    assert_eq!(
        residual.rollback(&mut undo),
        Err(ExecutionRollbackError::Consumed)
    );
    retained.rollback(&mut retained_close).unwrap();
    assert_eq!(carry_data(residual.execution()), prior);
    assert_eq!(
        retained_reads,
        (retained_host.reads, retained_host.availability_reads)
    );
    assert_eq!(
        residual_reads,
        (residual_host.reads, residual_host.availability_reads)
    );

    // The second candidate is a false extension after explicit closure.
    // It must not contribute an evidence key or require an observation.
    let mut host = TestHost::default();
    let mut prefix =
        ExecutionState::new(property, binding, stream, execution_limits(2), &mut host).unwrap();
    let mut short_word = ResidualExecution::new(
        property,
        binding,
        stream,
        execution_limits(1),
        (),
        residual_limits,
        &mut host,
    )
    .unwrap();
    for (position, cell) in inputs[..2].iter().copied().enumerate() {
        let input = transition_input(position as u64);
        host.cell = Some(cell);
        prefix.advance(property, input, &mut host).unwrap();
        drop(short_word.advance(input, &mut host).unwrap().1);
    }
    let reads = host.reads;
    let end = transition_input(1);
    let early_closure = ExecutionClosure {
        last: Some(ExecutionEnd {
            cursor: end.cursor,
            position: end.position,
        }),
    };
    drop(prefix.close(property, early_closure, &mut host).unwrap());
    let early_expected = tl_mltl::evaluate_at(
        property,
        &prefix,
        0,
        DistanceMode::Position,
        eval_limits,
        &mut host,
    )
    .unwrap();
    let (early_actual, undo) = short_word
        .close(early_closure, eval_limits, &mut host)
        .unwrap();
    assert!(undo.is_some());
    assert_eq!(early_actual.completed, early_expected.completed);
    let result = &early_actual.completed[0];
    assert_eq!(result.possibilities, DiscreteEvaluationPossibilities::Both);
    assert_eq!(
        result
            .support
            .iter()
            .map(|key| key.position)
            .collect::<Vec<_>>(),
        [1]
    );
    assert_eq!(result.decisive_atom, None);
    assert_eq!(host.reads, reads);

    assert_residual_retention_refusals(property, stream, residual_limits, eval_limits);
}

#[cfg(any())]
fn assert_residual_retention_refusals(
    property: PreparedProperty<'_, '_>,
    stream: ExecutionStream,
    residual_limits: ResidualLimits,
    eval_limits: DiscreteEvaluationLimits,
) {
    let binding = ExecutionBindingIdentity::new(1);
    let mut host = TestHost::default();
    let mut short = ResidualExecution::new(
        property,
        binding,
        stream,
        execution_limits(1),
        (),
        ResidualLimits {
            max_evidence_keys: 1,
            ..residual_limits
        },
        &mut host,
    )
    .unwrap();
    drop(short.advance(transition_input(0), &mut host).unwrap().1);
    let initial = carry_data(short.execution());
    let initial_reads = host.reads;
    host.stop_cancel = Some(HostStop::Cancelled(41));
    assert!(matches!(
        short.advance(transition_input(1), &mut host),
        Err(ResidualError::Execution(ExecutionError::Host(
            HostStop::Cancelled(41)
        )))
    ));
    assert_eq!(carry_data(short.execution()), initial);
    assert_eq!(host.reads, initial_reads);
    drop(short.advance(transition_input(1), &mut host).unwrap().1);
    let before = carry_data(short.execution());
    let reads = host.reads;
    assert!(matches!(
        short.advance(transition_input(1), &mut host),
        Err(ResidualError::Execution(ExecutionError::PositionOrder))
    ));
    host.available = false;
    let (boundary, undo) = short.advance(transition_input(2), &mut host).unwrap();
    assert_eq!(boundary, AdvanceResult::OpenBoundary);
    assert!(undo.is_none());
    host.available = true;
    assert!(matches!(
        short.advance(transition_input(2), &mut host),
        Err(ResidualError::EvidenceLimit)
    ));
    assert_eq!(host.reads, reads);
    assert_eq!(carry_data(short.execution()), before);

    let end = transition_input(1);
    let closure = ExecutionClosure {
        last: Some(ExecutionEnd {
            cursor: end.cursor,
            position: end.position,
        }),
    };
    let (batch, undo) = short.close(closure, eval_limits, &mut host).unwrap();
    assert_eq!(batch.completed.len(), 1);
    short.rollback(&mut undo.unwrap()).unwrap();
    assert_eq!(short.execution().closure(), None);
    assert_eq!(carry_data(short.execution()), before);
    assert_eq!(host.reads, reads);

    let mut short = ResidualExecution::new(
        property,
        binding,
        stream,
        execution_limits(1),
        (),
        ResidualLimits {
            max_undo_bytes: 1,
            ..residual_limits
        },
        &mut host,
    )
    .unwrap();
    let before = carry_data(short.execution());
    assert!(matches!(
        short.advance(transition_input(0), &mut host),
        Err(ResidualError::UndoLimit)
    ));
    assert_eq!(carry_data(short.execution()), before);
    assert_eq!(host.reads, reads);
}

#[doc = "Trace: TC-209, FR-043-AC-12, FR-044-AC-12"]
#[test]
fn handoff_explicit_close_uses_same_evaluator_without_fabricating_a_sample() {
    let nodes = [
        one_atom_nodes()[0],
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1002),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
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
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(1), limits());
    let property = plan.property();
    let binding = ExecutionBindingIdentity::new(1);
    let mut state = ExecutionState::new(
        property,
        binding,
        execution_stream(property),
        execution_limits(4),
        &mut host,
    )
    .unwrap();
    state
        .advance(property, transition_input(0), &mut host)
        .unwrap();
    let eval_limits = DiscreteEvaluationLimits {
        max_diagnostic_polls: 2,
        max_work: 1_000,
        max_completions: 16,
        max_scratch_bytes: 100_000,
    };
    let evaluate = |state: &ExecutionState<'_, '_>, host: &mut TestHost| {
        tl_mltl::evaluate_at(
            property,
            state,
            0,
            DistanceMode::Position,
            eval_limits,
            host,
        )
        .unwrap()
        .completed[0]
            .possibilities
    };
    let reads = host.reads;
    assert_eq!(
        evaluate(&state, &mut host),
        DiscreteEvaluationPossibilities::Both
    );
    assert_eq!(
        state
            .close(property, ExecutionClosure { last: None }, &mut host)
            .unwrap_err(),
        ExecutionCloseError::EndMismatch
    );
    let closure = ExecutionClosure {
        last: Some(ExecutionEnd {
            cursor: 0,
            position: 0,
        }),
    };
    let prior = carry_data(&state);
    host.stop_cancel = Some(HostStop::Cancelled(11));
    assert_eq!(
        state.close(property, closure, &mut host).unwrap_err(),
        ExecutionCloseError::Host(HostStop::Cancelled(11))
    );
    assert_eq!(carry_data(&state), prior);
    let mut undo = state.close(property, closure, &mut host).unwrap();
    assert_eq!(state.property_key(), property.key());
    assert_eq!(state.stream(), prior.0.stream);
    assert_eq!(state.usage(), prior.0.usage);
    assert_eq!(
        evaluate(&state, &mut host),
        DiscreteEvaluationPossibilities::False
    );
    let (header, rows, cells) = carry_data(&state);
    host.restore_binding = Some((property.key(), binding));
    let input = ExecutionCarryInput {
        header,
        rows: &rows,
        cells: &cells,
    };
    host.expect_carry(input);
    let restored = ExecutionState::restore(
        property,
        binding,
        execution_stream(property),
        execution_limits(4),
        input,
        &mut host,
    )
    .unwrap();
    assert_eq!(
        evaluate(&restored, &mut host),
        DiscreteEvaluationPossibilities::False
    );
    assert_eq!(
        state.close(property, closure, &mut host).unwrap_err(),
        ExecutionCloseError::AlreadyClosed
    );
    assert_eq!(
        state.advance(property, transition_input(1), &mut host),
        Err(ExecutionError::StreamFinished)
    );
    state.rollback(&mut undo).unwrap();
    assert_eq!(carry_data(&state), prior);
    assert_eq!(
        evaluate(&state, &mut host),
        DiscreteEvaluationPossibilities::Both
    );
    assert_eq!(host.reads, reads);
}

#[doc = "Trace: FR-043-AC-1, FR-043-AC-2, FR-043-AC-7"]
#[test]
fn prepared_property_is_registry_scoped_and_preserves_occurrence_identity() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 10 },
        &nodes,
        &slots,
    );
    let (first, _first_host) = prepare_plan(graph, ExecutionRegistryIdentity::new(1), limits());
    let (second, _second_host) = prepare_plan(graph, ExecutionRegistryIdentity::new(2), limits());

    assert_eq!(first.property().subformula(0), Some(nodes[0].subformula));
    assert_eq!(
        first.property().formula_identity(),
        PreparedFormulaIdentity::new(9)
    );
    assert_eq!(first.property().root(), 0);
    assert_ne!(first.property().key(), second.property().key());
    assert_eq!(first.summary().occurrence_count, 1);
    assert_eq!(first.summary().atom_read_count, 1);
    assert_eq!(first.atom_read_order(), &[0]);
    assert_eq!(
        first.summary().capabilities,
        tl_mltl::PreparedCapabilities {
            future: false,
            past: false,
            lasso: false,
        }
    );
}

#[doc = "Trace: FR-043-AC-2, FR-043-AC-4"]
#[test]
fn repeated_occurrences_keep_distinct_identities_while_reusing_one_slot_read() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(111),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(112),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
    ];
    let slots = one_slot();
    let graph = DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile: "mltl.closed-trace/v1",
        extent: DiscreteExtent::Closed { last: 10 },
        root: 1,
        prepared_formula: PreparedFormulaIdentity::new(12),
        nodes: &nodes,
        atom_slots: &slots,
    };
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(7), limits());
    let property = plan.property();
    assert_eq!(plan.summary().occurrence_count, 2);
    assert_eq!(plan.summary().atom_read_count, 1);
    assert_eq!(property.subformula(0), Some(nodes[0].subformula));
    assert_eq!(property.subformula(1), Some(nodes[1].subformula));

    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(40),
        execution_stream(property),
        execution_limits(1),
        &mut host,
    )
    .expect("binding state allocates");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                #[cfg(feature = "infinite-trace")]
                closes_loop: false,
                #[cfg(feature = "infinite-trace")]
                loop_start: None,
            },
            &mut host,
        )
        .expect("one slot read advances both occurrences");
    assert_eq!(host.reads, 1);
}

#[doc = "Trace: FR-043-AC-2, FR-043-AC-4"]
#[test]
fn unknown_cells_keep_their_binding_local_slot_keys() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(601),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(602),
            kind: DiscreteNodeKind::Atom { slot: 1 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(603),
            kind: DiscreteNodeKind::And { left: 0, right: 1 },
        },
    ];
    let slots = [
        DiscreteAtomSlot::new(AtomSlotIdentity::new(501)),
        DiscreteAtomSlot::new(AtomSlotIdentity::new(502)),
    ];
    let graph = DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile: "mltl.closed-trace/v1",
        extent: DiscreteExtent::Closed { last: 2 },
        root: 2,
        prepared_formula: PreparedFormulaIdentity::new(60),
        nodes: &nodes,
        atom_slots: &slots,
    };
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(60), limits());
    host.cells = vec![
        (
            slots[0].identity(),
            AtomCell::Missing(AtomCellIdentity::new(9001)),
        ),
        (
            slots[1].identity(),
            AtomCell::Conflicting(AtomCellIdentity::new(9002)),
        ),
    ];
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(601),
        execution_stream(property),
        execution_limits(1),
        &mut host,
    )
    .expect("first state allocates");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                #[cfg(feature = "infinite-trace")]
                closes_loop: false,
                #[cfg(feature = "infinite-trace")]
                loop_start: None,
            },
            &mut host,
        )
        .expect("unknown cells are retained");
    assert_eq!(
        state.cell_by_read_order(0, 0),
        Some(AtomCell::Missing(AtomCellIdentity::new(9001)))
    );
    assert_eq!(
        state.cell_key_by_read_order(0, 0),
        Some(tl_mltl::AtomCellKey {
            position: 0,
            slot: slots[0].identity(),
        })
    );
    assert_eq!(
        state.cell_by_read_order(0, 1),
        Some(AtomCell::Conflicting(AtomCellIdentity::new(9002)))
    );
    assert_eq!(
        state.cell_key_by_read_order(0, 1),
        Some(tl_mltl::AtomCellKey {
            position: 0,
            slot: slots[1].identity(),
        })
    );

    let mut second_host = TestHost {
        value: true,
        ..TestHost::default()
    };
    let mut second = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(602),
        execution_stream(property),
        execution_limits(1),
        &mut second_host,
    )
    .expect("second binding allocates independent state");
    second
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                #[cfg(feature = "infinite-trace")]
                closes_loop: false,
                #[cfg(feature = "infinite-trace")]
                loop_start: None,
            },
            &mut second_host,
        )
        .expect("second binding reads its own cells");
    assert_eq!(second.cell_by_read_order(0, 0), Some(AtomCell::Known(true)));
    assert_eq!(
        state.cell_by_read_order(0, 0),
        Some(AtomCell::Missing(AtomCellIdentity::new(9001)))
    );
}

#[doc = "Trace: FR-043-AC-7"]
#[test]
fn a_same_key_different_plan_cannot_advance_binding_state() {
    let first_nodes = one_atom_nodes();
    let second_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(101),
            kind: DiscreteNodeKind::True,
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(102),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
    ];
    let slots = one_slot();
    let (first, mut host) = prepare_plan(
        atom_graph(
            "mltl.closed-trace/v1",
            DiscreteExtent::Closed { last: 10 },
            &first_nodes,
            &slots,
        ),
        ExecutionRegistryIdentity::new(2),
        limits(),
    );
    let (second, _second_host) = prepare_plan(
        DiscreteGraphInput {
            edition: DISCRETE_GRAPH_V1,
            profile: "mltl.closed-trace/v1",
            extent: DiscreteExtent::Closed { last: 10 },
            root: 1,
            prepared_formula: PreparedFormulaIdentity::new(9),
            nodes: &second_nodes,
            atom_slots: &slots,
        },
        ExecutionRegistryIdentity::new(2),
        limits(),
    );
    assert_eq!(first.property().key(), second.property().key());
    let mut state = ExecutionState::new(
        first.property(),
        ExecutionBindingIdentity::new(8),
        execution_stream(first.property()),
        execution_limits(1),
        &mut host,
    )
    .expect("state allocates");
    assert_eq!(
        state.advance(
            second.property(),
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                #[cfg(feature = "infinite-trace")]
                closes_loop: false,
                #[cfg(feature = "infinite-trace")]
                loop_start: None,
            },
            &mut host,
        ),
        Err(ExecutionError::PropertyMismatch)
    );
    assert_eq!(state.carried_len(), 0);
}

#[doc = "Trace: FR-043-AC-3, FR-043-AC-4, FR-043-AC-7, FR-043-AC-8"]
#[test]
fn binding_states_advance_independently_with_bounded_long_prefixes() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 10 },
        &nodes,
        &slots,
    );
    let (plan, mut host_a) = prepare_plan(graph, ExecutionRegistryIdentity::new(3), limits());
    let property = plan.property();
    host_a.value = true;
    let mut host_b = TestHost {
        value: false,
        ..TestHost::default()
    };
    let stream_a = execution_stream(property);
    let stream_b = ExecutionStream {
        cutoff: Some(4),
        active: false,
        ..stream_a
    };
    assert_eq!(
        ExecutionState::new(
            property,
            ExecutionBindingIdentity::new(13),
            ExecutionStream {
                extent: DiscreteExtent::Closed { last: 10 },
                origin: 11,
                cutoff: None,
                active: true,
            },
            execution_limits(2),
            &mut host_b,
        )
        .err(),
        Some(ExecutionError::InvalidStreamWindow)
    );
    let mut state_a = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(11),
        stream_a,
        execution_limits(2),
        &mut host_a,
    )
    .expect("first state allocates bounded carry");
    let mut state_b = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(12),
        stream_b,
        execution_limits(2),
        &mut host_b,
    )
    .expect("second state allocates separate carry");

    for position in 0..5 {
        let input = AdvanceInput {
            cursor: position,
            position,
            progressed: position != 2,
            counted_edge: position != 0,
            active: true,
            #[cfg(feature = "infinite-trace")]
            closes_loop: false,
            #[cfg(feature = "infinite-trace")]
            loop_start: None,
        };
        assert_eq!(
            state_a
                .advance(property, input, &mut host_a)
                .expect("first stream advances"),
            AdvanceResult::Observed
        );
        assert_eq!(
            state_b
                .advance(
                    property,
                    AdvanceInput {
                        active: false,
                        ..input
                    },
                    &mut host_b
                )
                .expect("second stream advances"),
            AdvanceResult::Observed
        );
    }

    assert_eq!(state_a.carried_len(), 2);
    assert_eq!(state_a.carried_position(0).map(|row| row.position), Some(3));
    assert_eq!(state_a.carried_position(1).map(|row| row.position), Some(4));
    assert_eq!(
        state_a.cell_by_read_order(4, 0),
        Some(AtomCell::Known(true))
    );
    assert_eq!(
        state_b.cell_by_read_order(4, 0),
        Some(AtomCell::Known(false))
    );
    assert_eq!(state_a.usage().positions, 5);
    assert_eq!(state_b.usage().positions, 5);
    assert_eq!(state_a.usage().peak_history, 2);
    state_a
        .record_usage(tl_mltl::ExecutionUsageDelta {
            captures: 2,
            evaluation_steps: 7,
            visited_states: 3,
            lineage_entries: 11,
            request_bytes: 64,
            result_bytes: 32,
            member_bytes: 16,
        })
        .expect("host-reported usage accumulates exactly");
    assert_eq!(state_a.usage().captures, 2);
    assert_eq!(state_a.usage().evaluation_steps, 7);
    assert_eq!(state_a.usage().visited_states, 8);
    assert_eq!(state_a.usage().peak_lineage, 11);
    assert_eq!(state_a.usage().peak_request_bytes, 64);
    assert_eq!(state_a.usage().peak_result_bytes, 32);
    assert_eq!(state_a.usage().peak_member_bytes, 16);
    assert!(
        !state_b
            .carried_position(0)
            .expect("first carry exists")
            .active
    );
    assert_eq!(host_a.reads, 5);
    assert_eq!(host_b.reads, 5);
}

#[doc = "Trace: FR-043-AC-5, FR-043-AC-6"]
#[test]
fn closed_post_end_is_synthetic_false_and_host_stops_do_not_commit() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 0 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(4), limits());
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(20),
        execution_stream(property),
        execution_limits(1),
        &mut host,
    )
    .expect("state allocates");
    assert_eq!(
        state
            .advance(
                property,
                AdvanceInput {
                    cursor: 1,
                    position: 1,
                    progressed: false,
                    counted_edge: false,
                    active: true,
                    #[cfg(feature = "infinite-trace")]
                    closes_loop: false,
                    #[cfg(feature = "infinite-trace")]
                    loop_start: None,
                },
                &mut host,
            )
            .expect("post-end extension advances"),
        AdvanceResult::SyntheticFalse
    );
    assert_eq!(host.reads, 0);
    assert_eq!(state.cell_by_read_order(1, 0), Some(AtomCell::Known(false)));

    let mut stopped = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(21),
        execution_stream(property),
        execution_limits(1),
        &mut host,
    )
    .expect("second state allocates");
    host.fail_read = Some(HostStop::Unavailable(73));
    let result = stopped.advance(
        property,
        AdvanceInput {
            cursor: 0,
            position: 0,
            progressed: true,
            counted_edge: true,
            active: true,
            #[cfg(feature = "infinite-trace")]
            closes_loop: false,
            #[cfg(feature = "infinite-trace")]
            loop_start: None,
        },
        &mut host,
    );
    assert_eq!(result, Err(ExecutionError::Host(HostStop::Unavailable(73))));
    assert_eq!(stopped.usage().positions, 0);
    assert_eq!(stopped.carried_len(), 0);
}

#[doc = "Trace: FR-043-AC-5, FR-043-AC-8"]
#[test]
fn finite_carry_bound_covers_the_plan_past_reach() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(201),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(202),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(2),
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let graph = DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile: "mltl.origin-complete-history/v1",
        extent: DiscreteExtent::Closed { last: 10 },
        root: 1,
        prepared_formula: PreparedFormulaIdentity::new(10),
        nodes: &nodes,
        atom_slots: &slots,
    };
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(5), limits());
    assert_eq!(plan.summary().past_reach, tl_mltl::TemporalReach::Finite(2));
    assert!(plan.summary().capabilities.past);
    assert_eq!(
        ExecutionState::new(
            plan.property(),
            ExecutionBindingIdentity::new(30),
            execution_stream(plan.property()),
            execution_limits(2),
            &mut host,
        )
        .err(),
        Some(ExecutionError::CarryBoundTooSmall {
            required: 3,
            limit: 2,
        })
    );
}

#[doc = "Trace: FR-043-AC-5, FR-043-AC-8"]
#[test]
fn unbounded_past_profile_refuses_a_finite_carry_state() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(301),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(302),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let graph = DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile: "mltl.origin-complete-history/v1",
        extent: DiscreteExtent::Closed { last: 10 },
        root: 1,
        prepared_formula: PreparedFormulaIdentity::new(11),
        nodes: &nodes,
        atom_slots: &slots,
    };
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(6), limits());
    assert_eq!(
        ExecutionState::new(
            plan.property(),
            ExecutionBindingIdentity::new(31),
            execution_stream(plan.property()),
            execution_limits(8),
            &mut host,
        )
        .err(),
        Some(ExecutionError::UnboundedPastReach)
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-043-AC-9"]
#[test]
fn lasso_closure_requires_an_earlier_retained_position() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(61), limits());
    host.cell = Some(AtomCell::Missing(AtomCellIdentity::new(61)));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(62),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .expect("enabled lasso profile allocates");
    for position in 0..2 {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor: position,
                    position,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    closes_loop: false,
                    loop_start: None,
                },
                &mut host,
            )
            .expect("prefix advances");
    }
    let reads_before_closure = host.reads;
    assert_eq!(
        state.advance(
            property,
            AdvanceInput {
                cursor: 2,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: true,
                loop_start: Some(0),
            },
            &mut host,
        ),
        Ok(AdvanceResult::Observed)
    );
    assert_eq!(host.reads, reads_before_closure);
    assert!(state.carried_position(1).is_some_and(|row| row.closes_loop));
    assert_eq!(
        state.cell_by_read_order(0, 0),
        Some(AtomCell::Missing(AtomCellIdentity::new(61)))
    );
    assert_eq!(
        state.cell_key_by_read_order(0, 0),
        Some(tl_mltl::AtomCellKey {
            position: 0,
            slot: slots[0].identity(),
        })
    );
    assert_eq!(
        state.advance(
            property,
            AdvanceInput {
                cursor: 3,
                position: 3,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: true,
                loop_start: Some(9),
            },
            &mut host,
        ),
        Err(ExecutionError::InvalidLoopClosure)
    );
    assert_eq!(state.usage().positions, 3);

    let finite_graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 3 },
        &nodes,
        &slots,
    );
    let (finite_plan, mut finite_host) =
        prepare_plan(finite_graph, ExecutionRegistryIdentity::new(63), limits());
    let finite_property = finite_plan.property();
    let mut finite_state = ExecutionState::new(
        finite_property,
        ExecutionBindingIdentity::new(64),
        execution_stream(finite_property),
        execution_limits(2),
        &mut finite_host,
    )
    .expect("finite profile allocates");
    finite_state
        .advance(
            finite_property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: false,
                loop_start: None,
            },
            &mut finite_host,
        )
        .expect("finite prefix advances");
    assert_eq!(
        finite_state.advance(
            finite_property,
            AdvanceInput {
                cursor: 1,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: true,
                loop_start: Some(0),
            },
            &mut finite_host,
        ),
        Err(ExecutionError::InvalidLoopClosure)
    );
}

#[doc = "Trace: FR-043-AC-1, FR-043-AC-5"]
#[test]
fn preparation_refuses_summary_scratch_over_the_host_limit() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 10 },
        &nodes,
        &slots,
    );
    let mut small = limits();
    small.max_plan_bytes = 1;
    let mut host = TestHost::default();
    assert!(matches!(
        PreparedPlan::prepare(graph, ExecutionRegistryIdentity::new(8), small, &mut host),
        Err(PlanPreparationError::Invalid(PreparationError::ScratchLimitExceeded { bytes, limit: 1 })) if bytes > 1
    ));
}

#[doc = "Trace: FR-043-AC-1, FR-043-AC-2"]
#[test]
fn detached_atoms_do_not_enter_read_order_and_future_reach_does_not_add_history() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(701),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(702),
            kind: DiscreteNodeKind::True,
        },
    ];
    let slots = one_slot();
    let graph = DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile: "mltl.closed-trace/v1",
        extent: DiscreteExtent::Closed { last: 4 },
        root: 1,
        prepared_formula: PreparedFormulaIdentity::new(70),
        nodes: &nodes,
        atom_slots: &slots,
    };
    let (detached_plan, mut host) =
        prepare_plan(graph, ExecutionRegistryIdentity::new(70), limits());
    assert!(detached_plan.atom_read_order().is_empty());
    assert_eq!(detached_plan.summary().atom_read_count, 0);
    let property = detached_plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(701),
        execution_stream(property),
        execution_limits(1),
        &mut host,
    )
    .expect("constant root needs no atom support");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                #[cfg(feature = "infinite-trace")]
                closes_loop: false,
                #[cfg(feature = "infinite-trace")]
                loop_start: None,
            },
            &mut host,
        )
        .expect("constant root advances without detached read");
    assert_eq!(host.reads, 0);

    let future_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(711),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(712),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(5),
                },
                operand: 0,
            },
        },
    ];
    let future_graph = DiscreteGraphInput {
        nodes: &future_nodes,
        prepared_formula: PreparedFormulaIdentity::new(71),
        ..graph
    };
    let (future_plan, _host) =
        prepare_plan(future_graph, ExecutionRegistryIdentity::new(71), limits());
    assert_eq!(
        future_plan.summary().lookahead,
        tl_mltl::TemporalReach::Finite(5)
    );
    assert_eq!(
        future_plan.summary().past_reach,
        tl_mltl::TemporalReach::Finite(0)
    );
    let mut bounded_host = TestHost::default();
    let tight_limits = PreparationLimits {
        max_work: 10,
        ..limits()
    };
    assert!(matches!(
        PreparedPlan::prepare(
            future_graph,
            ExecutionRegistryIdentity::new(710),
            tight_limits,
            &mut bounded_host,
        ),
        Err(PlanPreparationError::Invalid(
            PreparationError::WorkLimitExceeded {
                work: 17,
                limit: 10,
            }
        ))
    ));

    let mixed_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(721),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(722),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(2),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(723),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(5),
                },
                operand: 1,
            },
        },
    ];
    let mixed_graph = DiscreteGraphInput {
        profile: "tl-syntax.mixed-finite/v1",
        nodes: &mixed_nodes,
        root: 2,
        prepared_formula: PreparedFormulaIdentity::new(72),
        ..graph
    };
    let (mixed_plan, _host) =
        prepare_plan(mixed_graph, ExecutionRegistryIdentity::new(72), limits());
    assert_eq!(
        mixed_plan.summary().lookahead,
        tl_mltl::TemporalReach::Finite(5)
    );
    assert_eq!(
        mixed_plan.summary().past_reach,
        tl_mltl::TemporalReach::Finite(2)
    );
    assert!(mixed_plan.summary().capabilities.future);
    assert!(mixed_plan.summary().capabilities.past);

    let reverse_mixed_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(731),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(732),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 2,
                    end: Some(2),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(733),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 5,
                    end: Some(5),
                },
                operand: 1,
            },
        },
    ];
    let reverse_mixed_graph = DiscreteGraphInput {
        profile: "tl-syntax.mixed-finite/v1",
        nodes: &reverse_mixed_nodes,
        root: 2,
        prepared_formula: PreparedFormulaIdentity::new(73),
        ..graph
    };
    let (reverse_mixed_plan, _host) = prepare_plan(
        reverse_mixed_graph,
        ExecutionRegistryIdentity::new(73),
        limits(),
    );
    assert_eq!(
        reverse_mixed_plan.summary().lookahead,
        tl_mltl::TemporalReach::Finite(0)
    );
    assert_eq!(
        reverse_mixed_plan.summary().past_reach,
        tl_mltl::TemporalReach::Finite(5)
    );

    let previous_future_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(741),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(742),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(743),
            kind: DiscreteNodeKind::StrongPrevious { operand: 1 },
        },
    ];
    let previous_future_graph = DiscreteGraphInput {
        profile: "tl-syntax.mixed-finite/v1",
        nodes: &previous_future_nodes,
        root: 2,
        prepared_formula: PreparedFormulaIdentity::new(74),
        ..graph
    };
    let (previous_future_plan, _host) = prepare_plan(
        previous_future_graph,
        ExecutionRegistryIdentity::new(74),
        limits(),
    );
    assert_eq!(
        previous_future_plan.summary().lookahead,
        tl_mltl::TemporalReach::Finite(0)
    );
    assert_eq!(
        previous_future_plan.summary().past_reach,
        tl_mltl::TemporalReach::Finite(1)
    );

    let until_once_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(751),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(752),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(753),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 2,
                    end: Some(2),
                },
                operand: 1,
            },
        },
        DiscreteNode {
            occurrence_index: 3,
            subformula: PreparedSubformulaIdentity::new(754),
            kind: DiscreteNodeKind::Until {
                interval: DiscreteInterval {
                    start: 5,
                    end: Some(5),
                },
                left: 0,
                right: 2,
            },
        },
    ];
    let until_once_graph = DiscreteGraphInput {
        profile: "tl-syntax.mixed-finite/v1",
        nodes: &until_once_nodes,
        root: 3,
        prepared_formula: PreparedFormulaIdentity::new(75),
        ..graph
    };
    let (until_once_plan, _host) = prepare_plan(
        until_once_graph,
        ExecutionRegistryIdentity::new(75),
        limits(),
    );
    assert_eq!(
        until_once_plan.summary().past_reach,
        tl_mltl::TemporalReach::Finite(0)
    );
}

#[doc = "Trace: FR-043-AC-1, FR-043-AC-5"]
#[test]
fn plan_scratch_reservation_is_host_charged_and_released() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 10 },
        &nodes,
        &slots,
    );
    let mut host = TestHost::default();
    let plan = PreparedPlan::prepare(
        graph,
        ExecutionRegistryIdentity::new(81),
        limits(),
        &mut host,
    )
    .expect("graph prepares");
    assert_eq!(
        host.reserved.load(Ordering::Relaxed),
        plan.summary().atom_read_count * 8
    );
    let property = plan.property();
    let state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(82),
        execution_stream(property),
        execution_limits(1),
        &mut host,
    )
    .expect("state storage is reserved");
    assert!(host.reserved.load(Ordering::Relaxed) > plan.summary().atom_read_count * 8);
    drop(state);
    assert_eq!(
        host.reserved.load(Ordering::Relaxed),
        plan.summary().atom_read_count * 8
    );
    drop(plan);
    assert_eq!(host.reserved.load(Ordering::Relaxed), 0);

    host.stop_reserve = Some(HostStop::Storage(82));
    assert_eq!(
        PreparedPlan::prepare(
            graph,
            ExecutionRegistryIdentity::new(81),
            limits(),
            &mut host
        )
        .err(),
        Some(PlanPreparationError::Host(HostStop::Storage(82)))
    );
    assert_eq!(host.reserved.load(Ordering::Relaxed), 0);

    host.reserve_short = Some(1);
    assert!(matches!(
        PreparedPlan::prepare(graph, ExecutionRegistryIdentity::new(81), limits(), &mut host),
        Err(PlanPreparationError::Invalid(
            PreparationError::StorageReservationTooSmall { requested, granted }
        )) if granted + 1 == requested
    ));
    assert_eq!(host.reserved.load(Ordering::Relaxed), 0);

    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(83), limits());
    host.reserve_short = Some(1);
    let property = plan.property();
    assert!(matches!(
        ExecutionState::new(
            property,
            ExecutionBindingIdentity::new(84),
            execution_stream(property),
            execution_limits(1),
            &mut host,
        ),
        Err(ExecutionError::StorageReservationTooSmall { requested, granted })
            if granted + 1 == requested
    ));
    assert_eq!(
        host.reserved.load(Ordering::Relaxed),
        plan.summary().atom_read_count * 8
    );
    drop(plan);
    assert_eq!(host.reserved.load(Ordering::Relaxed), 0);
}

#[doc = "Trace: FR-043-AC-5, FR-043-AC-6"]
#[test]
fn cancel_and_work_stops_preserve_payload_and_leave_binding_unadvanced() {
    let nodes = one_atom_nodes();
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.online-prefix/v1",
        DiscreteExtent::Open { origin: 4 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(9), limits());
    let property = plan.property();
    host.stop_cancel = Some(HostStop::Cancelled(81));
    assert_eq!(
        ExecutionState::new(
            property,
            ExecutionBindingIdentity::new(43),
            execution_stream(property),
            execution_limits(1),
            &mut host,
        )
        .err(),
        Some(ExecutionError::Host(HostStop::Cancelled(81)))
    );
    assert_eq!(
        host.reserved.load(Ordering::Relaxed),
        plan.summary().atom_read_count * 8
    );
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(44),
        execution_stream(property),
        execution_limits(1),
        &mut host,
    )
    .expect("state allocates");
    host.stop_cancel = Some(HostStop::Cancelled(81));
    let input = AdvanceInput {
        cursor: 4,
        position: 4,
        progressed: false,
        counted_edge: false,
        active: true,
        #[cfg(feature = "infinite-trace")]
        closes_loop: false,
        #[cfg(feature = "infinite-trace")]
        loop_start: None,
    };
    assert_eq!(
        state.advance(property, input, &mut host),
        Err(ExecutionError::Host(HostStop::Cancelled(81)))
    );
    assert_eq!(state.usage().positions, 0);
    assert_eq!(state.carried_len(), 0);

    host.stop_charge = Some(HostStop::Storage(82));
    assert_eq!(
        state.advance(property, input, &mut host),
        Err(ExecutionError::Host(HostStop::Storage(82)))
    );
    assert_eq!(state.usage().positions, 0);
    assert_eq!(state.carried_len(), 0);
    assert_eq!(host.reads, 0);

    assert_eq!(
        state.advance(property, input, &mut host),
        Ok(AdvanceResult::Observed)
    );
    let before_stop = state.usage();
    let next = AdvanceInput {
        cursor: 5,
        position: 5,
        ..input
    };
    host.fail_read = Some(HostStop::Unavailable(73));
    assert_eq!(
        state.advance(property, next, &mut host),
        Err(ExecutionError::Host(HostStop::Unavailable(73)))
    );
    assert_eq!(state.usage(), before_stop);
    assert_eq!(state.carried_len(), 1);
    assert_eq!(state.carried_position(0).map(|row| row.position), Some(4));
    assert_eq!(
        state.advance(property, next, &mut host),
        Ok(AdvanceResult::Observed)
    );
    assert_eq!(state.usage().positions, before_stop.positions + 1);
    assert_eq!(state.carried_position(0).map(|row| row.position), Some(5));

    assert_eq!(
        state.advance(
            property,
            AdvanceInput {
                cursor: 5,
                position: 3,
                ..input
            },
            &mut host
        ),
        Err(ExecutionError::PositionOrder)
    );
}

#[doc = "Trace: FR-043-AC-6"]
#[test]
fn open_boundary_is_not_committed_even_without_atom_slots() {
    let nodes = [DiscreteNode {
        occurrence_index: 0,
        subformula: PreparedSubformulaIdentity::new(401),
        kind: DiscreteNodeKind::True,
    }];
    let graph = atom_graph(
        "mltl.online-prefix/v1",
        DiscreteExtent::Open { origin: 5 },
        &nodes,
        &[],
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(10), limits());
    let property = plan.property();
    host.available = false;
    assert_eq!(
        ExecutionState::new(
            property,
            ExecutionBindingIdentity::new(46),
            ExecutionStream {
                extent: DiscreteExtent::Closed { last: 5 },
                origin: 0,
                cutoff: None,
                active: true,
            },
            execution_limits(1),
            &mut host,
        )
        .err(),
        Some(ExecutionError::StreamExtentMismatch)
    );
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(45),
        execution_stream(property),
        execution_limits(1),
        &mut host,
    )
    .expect("state allocates");
    assert_eq!(
        state.advance(
            property,
            AdvanceInput {
                cursor: 5,
                position: 5,
                progressed: false,
                counted_edge: false,
                active: true,
                #[cfg(feature = "infinite-trace")]
                closes_loop: false,
                #[cfg(feature = "infinite-trace")]
                loop_start: None,
            },
            &mut host,
        ),
        Ok(AdvanceResult::OpenBoundary)
    );
    assert_eq!(state.carried_len(), 0);
    assert_eq!(state.usage().positions, 0);
}
#[doc = "Trace: FR-044-AC-5"]
#[test]
fn shared_missing_cell_completions_preserve_correlated_boolean_results() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(901),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(902),
            kind: DiscreteNodeKind::Not { operand: 0 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(903),
            kind: DiscreteNodeKind::Or { left: 0, right: 1 },
        },
    ];
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 0 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(90), limits());
    host.cell = Some(AtomCell::Missing(AtomCellIdentity::new(901)));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(90),
        execution_stream(property),
        execution_limits(1),
        &mut host,
    )
    .expect("word state allocates");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                #[cfg(feature = "infinite-trace")]
                closes_loop: false,
                #[cfg(feature = "infinite-trace")]
                loop_start: None,
            },
            &mut host,
        )
        .expect("missing keyed cell is retained");
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 100,
            max_completions: 2,
            max_scratch_bytes: 10_000,
        },
        &mut host,
    )
    .expect("anchor is retained");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
    assert_eq!(
        outcome.completed[0].reason,
        Some(DiscreteEvaluationReason::MissingCell)
    );
    assert_eq!(outcome.completed[0].support.len(), 1);
}

#[doc = "Trace: FR-044-AC-9"]
#[test]
fn invalid_interior_anchor_refuses_before_reading_any_atom() {
    let nodes = [DiscreteNode {
        occurrence_index: 0,
        subformula: PreparedSubformulaIdentity::new(911),
        kind: DiscreteNodeKind::Atom { slot: 0 },
    }];
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 1 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(91), limits());
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(91),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .expect("word state allocates");
    for cursor in 0..=1 {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position: cursor,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    #[cfg(feature = "infinite-trace")]
                    closes_loop: false,
                    #[cfg(feature = "infinite-trace")]
                    loop_start: None,
                },
                &mut host,
            )
            .expect("valid row advances");
    }
    let reads_before_refusal = host.reads;
    assert_eq!(
        tl_mltl::evaluate_all(
            property,
            &state,
            &[0, 99],
            DistanceMode::Position,
            DiscreteEvaluationLimits {
                max_diagnostic_polls: 0,
                max_work: 0,
                max_completions: 8,
                max_scratch_bytes: 1_000_000,
            },
            &mut host,
        ),
        Err(tl_mltl::DiscreteEvaluationError::AnchorNotRetained {
            index: 1,
            cursor: 99,
        })
    );
    assert_eq!(host.reads, reads_before_refusal);
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-3"]
#[test]
fn next_position_distinguishes_closed_open_and_admitted_lasso_ends() {
    let atom = one_atom_nodes();
    let nodes = [
        atom[0],
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1002),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let eval_limits = DiscreteEvaluationLimits {
        max_diagnostic_polls: 2,
        max_work: 1_000,
        max_completions: 16,
        max_scratch_bytes: 100_000,
    };

    let closed_graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 0 },
        &nodes,
        &slots,
    );
    let (closed_plan, mut closed_host) =
        prepare_plan(closed_graph, ExecutionRegistryIdentity::new(100), limits());
    closed_host.cell = Some(AtomCell::Known(true));
    let closed_property = closed_plan.property();
    let mut closed_state = ExecutionState::new(
        closed_property,
        ExecutionBindingIdentity::new(100),
        execution_stream(closed_property),
        execution_limits(4),
        &mut closed_host,
    )
    .expect("closed word allocates");
    closed_state
        .advance(
            closed_property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: false,
                loop_start: None,
            },
            &mut closed_host,
        )
        .expect("closed row advances");
    let closed = tl_mltl::evaluate_at(
        closed_property,
        &closed_state,
        0,
        DistanceMode::Position,
        eval_limits,
        &mut closed_host,
    )
    .expect("closed anchor is retained");
    assert_eq!(
        closed.completed[0].possibilities,
        DiscreteEvaluationPossibilities::False
    );

    let open_graph = atom_graph(
        "mltl.online-prefix/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (open_plan, mut open_host) =
        prepare_plan(open_graph, ExecutionRegistryIdentity::new(101), limits());
    open_host.cell = Some(AtomCell::Known(true));
    let open_property = open_plan.property();
    let mut open_state = ExecutionState::new(
        open_property,
        ExecutionBindingIdentity::new(101),
        execution_stream(open_property),
        execution_limits(4),
        &mut open_host,
    )
    .expect("open word allocates");
    open_state
        .advance(
            open_property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: false,
                loop_start: None,
            },
            &mut open_host,
        )
        .expect("open row advances");
    let open = tl_mltl::evaluate_at(
        open_property,
        &open_state,
        0,
        DistanceMode::Position,
        eval_limits,
        &mut open_host,
    )
    .expect("open anchor is retained");
    assert_eq!(
        open.completed[0].possibilities,
        DiscreteEvaluationPossibilities::Both
    );
    assert_eq!(
        open.completed[0].reason,
        Some(DiscreteEvaluationReason::OpenBoundary)
    );

    let lasso_graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (lasso_plan, mut lasso_host) =
        prepare_plan(lasso_graph, ExecutionRegistryIdentity::new(102), limits());
    lasso_host.cell = Some(AtomCell::Known(true));
    let lasso_property = lasso_plan.property();
    let mut lasso_state = ExecutionState::new(
        lasso_property,
        ExecutionBindingIdentity::new(102),
        execution_stream(lasso_property),
        execution_limits(4),
        &mut lasso_host,
    )
    .expect("lasso word allocates");
    lasso_state
        .advance(
            lasso_property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: false,
                loop_start: None,
            },
            &mut lasso_host,
        )
        .expect("lasso stem advances");
    lasso_state
        .advance(
            lasso_property,
            AdvanceInput {
                cursor: 1,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: true,
                loop_start: Some(0),
            },
            &mut lasso_host,
        )
        .expect("lasso closes at its admitted row");
    let lasso = tl_mltl::evaluate_at(
        lasso_property,
        &lasso_state,
        0,
        DistanceMode::Position,
        eval_limits,
        &mut lasso_host,
    )
    .expect("lasso anchor is retained");
    assert_eq!(
        lasso.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-3, FR-044-AC-5"]
#[test]
fn unbounded_lasso_future_keeps_large_lower_bounds_in_the_cycle() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1051),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1052),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 100,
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
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(105), limits());
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(105),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .expect("lasso word allocates");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: false,
                loop_start: None,
            },
            &mut host,
        )
        .expect("lasso stem advances");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 1,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: true,
                loop_start: Some(0),
            },
            &mut host,
        )
        .expect("lasso closes at its admitted row");
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 10_000,
            max_completions: 8,
            max_scratch_bytes: 100_000,
        },
        &mut host,
    )
    .expect("anchor is retained");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-3, FR-044-AC-5"]
#[test]
fn unbounded_future_does_not_use_a_fabricated_lasso_tail_as_a_witness() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1071),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1072),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1073),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 1,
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
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(107), limits());
    host.cell = Some(AtomCell::Known(false));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(107),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .expect("lasso word allocates");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: false,
                loop_start: None,
            },
            &mut host,
        )
        .expect("lasso stem advances");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 1,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: true,
                loop_start: Some(0),
            },
            &mut host,
        )
        .expect("lasso closes at its admitted row");
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 10_000,
            max_completions: 8,
            max_scratch_bytes: 100_000,
        },
        &mut host,
    )
    .expect("anchor is retained");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::False
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-3, FR-044-AC-5"]
#[test]
fn unbounded_future_observes_lasso_past_after_its_transient() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1091),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1092),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 20,
                    end: Some(20),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1093),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 1,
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
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(109), limits());
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(109),
        execution_stream(property),
        execution_limits(32),
        &mut host,
    )
    .expect("lasso word allocates");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: false,
                loop_start: None,
            },
            &mut host,
        )
        .expect("lasso stem advances");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 1,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: true,
                loop_start: Some(0),
            },
            &mut host,
        )
        .expect("lasso closes at its admitted row");
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 10_000,
            max_completions: 8,
            max_scratch_bytes: 100_000,
        },
        &mut host,
    )
    .expect("anchor is retained");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-4, FR-044-AC-5"]
#[test]
fn counted_lasso_does_not_invent_progress_on_a_zero_count_cycle() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1095),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1096),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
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
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(109), limits());
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(109),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .expect("lasso word allocates");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: false,
                loop_start: None,
            },
            &mut host,
        )
        .expect("lasso stem advances");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 1,
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closes_loop: true,
                loop_start: Some(0),
            },
            &mut host,
        )
        .expect("lasso closes at its admitted row");
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Counted,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 10_000,
            max_completions: 8,
            max_scratch_bytes: 100_000,
        },
        &mut host,
    )
    .expect("anchor is retained");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::False
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-5, TC-198"]
#[test]
fn counted_lasso_keeps_tied_past_visits_until_recurrence() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1091),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1092),
            kind: DiscreteNodeKind::Atom { slot: 1 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1093),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(0),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 3,
            subformula: PreparedSubformulaIdentity::new(1094),
            kind: DiscreteNodeKind::And { left: 1, right: 2 },
        },
        DiscreteNode {
            occurrence_index: 4,
            subformula: PreparedSubformulaIdentity::new(1095),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 3,
            },
        },
    ];
    let slots = [
        DiscreteAtomSlot::new(AtomSlotIdentity::new(1091)),
        DiscreteAtomSlot::new(AtomSlotIdentity::new(1092)),
    ];
    let graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(109), limits());
    host.position_cells = vec![
        (8, slots[1].identity(), AtomCell::Known(true)),
        (9, slots[0].identity(), AtomCell::Known(true)),
    ];
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(109),
        execution_stream(property),
        execution_limits(16),
        &mut host,
    )
    .expect("lasso word allocates");
    for position in 0..10 {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor: position,
                    position,
                    progressed: true,
                    counted_edge: position == 9,
                    active: true,
                    closes_loop: false,
                    loop_start: None,
                },
                &mut host,
            )
            .expect("stem and loop rows advance");
    }
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 10,
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                closes_loop: true,
                loop_start: Some(0),
            },
            &mut host,
        )
        .expect("closing row advances");
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Counted,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 100_000,
            max_completions: 8,
            max_scratch_bytes: 1_000_000,
        },
        &mut host,
    )
    .expect("anchor is retained");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-4, FR-044-AC-5"]
#[test]
fn counted_lasso_past_reach_scales_with_rows_per_counted_cycle() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1097),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1098),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 20,
                    end: Some(20),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1099),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 1,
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
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(109), limits());
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(109),
        execution_stream(property),
        execution_limits(32),
        &mut host,
    )
    .expect("lasso word allocates");
    for (cursor, position, counted_edge, closes_loop, loop_start) in [
        (0, 0, true, false, None),
        (1, 1, false, false, None),
        (2, 0, true, true, Some(0)),
    ] {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position,
                    progressed: true,
                    counted_edge,
                    active: true,
                    closes_loop,
                    loop_start,
                },
                &mut host,
            )
            .expect("lasso row advances");
    }
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Counted,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 100_000,
            max_completions: 8,
            max_scratch_bytes: 1_000_000,
        },
        &mut host,
    )
    .expect("anchor is retained");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
}

#[doc = "Trace: FR-044-AC-3"]
#[test]
fn open_cutoff_does_not_turn_a_distant_unavailable_future_into_false() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1061),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1062),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 2,
                    end: Some(2),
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
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(106), limits());
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut stream = execution_stream(property);
    stream.cutoff = Some(0);
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(106),
        stream,
        execution_limits(2),
        &mut host,
    )
    .expect("open word allocates");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                #[cfg(feature = "infinite-trace")]
                closes_loop: false,
                #[cfg(feature = "infinite-trace")]
                loop_start: None,
            },
            &mut host,
        )
        .expect("open row advances");
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 10_000,
            max_completions: 8,
            max_scratch_bytes: 100_000,
        },
        &mut host,
    )
    .expect("anchor is retained");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::Both
    );
    assert_eq!(
        outcome.completed[0].reason,
        Some(DiscreteEvaluationReason::OpenBoundary)
    );
}

#[doc = "Trace: FR-044-AC-3"]
#[test]
fn open_unbounded_future_does_not_treat_the_synthetic_tail_as_closed() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1081),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1082),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1083),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 1,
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
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(108), limits());
    host.cell = Some(AtomCell::Known(false));
    let property = plan.property();
    let mut stream = execution_stream(property);
    stream.cutoff = Some(0);
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(108),
        stream,
        execution_limits(2),
        &mut host,
    )
    .expect("open word allocates");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                #[cfg(feature = "infinite-trace")]
                closes_loop: false,
                #[cfg(feature = "infinite-trace")]
                loop_start: None,
            },
            &mut host,
        )
        .expect("open row advances");
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 10_000,
            max_completions: 64,
            max_scratch_bytes: 100_000,
        },
        &mut host,
    )
    .expect("anchor is retained");
    assert_eq!(
        outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::Both
    );
}

#[cfg(feature = "infinite-trace")]
fn evaluate_open_single_row(
    nodes: &[DiscreteNode],
    slots: &[DiscreteAtomSlot],
    root: u64,
    values: &[bool],
) -> (
    DiscreteEvaluationPossibilities,
    Option<DiscreteEvaluationReason>,
) {
    let graph = DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile: "mltl.infinite-trace/v1",
        extent: DiscreteExtent::Open { origin: 0 },
        root,
        prepared_formula: PreparedFormulaIdentity::new(131),
        nodes,
        atom_slots: slots,
    };
    let mut host = TestHost {
        position_cells: values
            .iter()
            .enumerate()
            .map(|(slot, value)| (0, slots[slot].identity(), AtomCell::Known(*value)))
            .collect(),
        ..TestHost::default()
    };
    let plan = PreparedPlan::prepare(
        graph,
        ExecutionRegistryIdentity::new(131),
        limits(),
        &mut host,
    )
    .expect("open graph prepares");
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(131),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .expect("open word allocates");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: false,
                loop_start: None,
            },
            &mut host,
        )
        .expect("observed row advances");
    let result = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 5_000_000,
            max_completions: 65_536,
            max_scratch_bytes: 10_000_000,
        },
        &mut host,
    )
    .expect("open future evaluates");
    assert!(result.stopped_at.is_none(), "{result:?}");
    (
        result.completed[0].possibilities,
        result.completed[0].reason,
    )
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-3"]
#[test]
fn open_future_preserves_compound_witnesses_and_tautologies() {
    let compound_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1311),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1312),
            kind: DiscreteNodeKind::Atom { slot: 1 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1313),
            kind: DiscreteNodeKind::And { left: 0, right: 1 },
        },
        DiscreteNode {
            occurrence_index: 3,
            subformula: PreparedSubformulaIdentity::new(1315),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 2,
            },
        },
    ];
    let compound_slots = [
        DiscreteAtomSlot::new(AtomSlotIdentity::new(1311)),
        DiscreteAtomSlot::new(AtomSlotIdentity::new(1312)),
    ];
    let tautology_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1321),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1322),
            kind: DiscreteNodeKind::Equivalent { left: 0, right: 0 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1323),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 1,
            },
        },
    ];
    let tautology_slots = [DiscreteAtomSlot::new(AtomSlotIdentity::new(1321))];

    assert_eq!(
        evaluate_open_single_row(&compound_nodes, &compound_slots, 3, &[true, true]).0,
        DiscreteEvaluationPossibilities::True,
        "a known conjunction witness settles eventually"
    );
    assert_eq!(
        evaluate_open_single_row(&tautology_nodes, &tautology_slots, 2, &[true]).0,
        DiscreteEvaluationPossibilities::True,
        "a repeated atom is a tautological eventuality"
    );
    let (possibilities, reason) =
        evaluate_open_single_row(&compound_nodes, &compound_slots, 3, &[true, false]);
    assert_eq!(possibilities, DiscreteEvaluationPossibilities::Both);
    assert_eq!(reason, Some(DiscreteEvaluationReason::OpenBoundary));
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-3"]
#[test]
fn open_suffix_keeps_alternating_gf_obligations_live() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1301),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1302),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1303),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 1,
            },
        },
        DiscreteNode {
            occurrence_index: 3,
            subformula: PreparedSubformulaIdentity::new(1304),
            kind: DiscreteNodeKind::Not { operand: 0 },
        },
        DiscreteNode {
            occurrence_index: 4,
            subformula: PreparedSubformulaIdentity::new(1305),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 3,
            },
        },
        DiscreteNode {
            occurrence_index: 5,
            subformula: PreparedSubformulaIdentity::new(1306),
            kind: DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 4,
            },
        },
        DiscreteNode {
            occurrence_index: 6,
            subformula: PreparedSubformulaIdentity::new(1307),
            kind: DiscreteNodeKind::And { left: 2, right: 5 },
        },
    ];
    let slots = one_slot();
    let graph = atom_graph(
        "mltl.infinite-trace/v1",
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(130), limits());
    host.cell = Some(AtomCell::Known(false));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(130),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .expect("open word allocates");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: false,
                loop_start: None,
            },
            &mut host,
        )
        .expect("observed prefix row advances");
    let result = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 100_000,
            max_completions: 512,
            max_scratch_bytes: 10_000_000,
        },
        &mut host,
    )
    .expect("open suffix is evaluated");
    assert_eq!(result.completed.len(), 1, "{result:?}");
    assert_eq!(
        result.completed[0].possibilities,
        DiscreteEvaluationPossibilities::Both
    );
    assert_eq!(
        result.completed[0].reason,
        Some(DiscreteEvaluationReason::OpenBoundary)
    );

    let mut until_nodes = nodes.to_vec();
    until_nodes.push(DiscreteNode {
        occurrence_index: 7,
        subformula: PreparedSubformulaIdentity::new(1308),
        kind: DiscreteNodeKind::False,
    });
    until_nodes.push(DiscreteNode {
        occurrence_index: 8,
        subformula: PreparedSubformulaIdentity::new(1309),
        kind: DiscreteNodeKind::Until {
            interval: DiscreteInterval {
                start: 0,
                end: None,
            },
            left: 7,
            right: 6,
        },
    });
    let (possibilities, reason) = evaluate_open_single_row(&until_nodes, &slots, 8, &[false]);
    assert_eq!(
        possibilities,
        DiscreteEvaluationPossibilities::Both,
        "a later stable guard blocker must not erase an unresolved current witness"
    );
    assert_eq!(reason, Some(DiscreteEvaluationReason::OpenBoundary));

    let until_false = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1308),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1309),
            kind: DiscreteNodeKind::False,
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1310),
            kind: DiscreteNodeKind::Until {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                left: 0,
                right: 1,
            },
        },
    ];
    assert_eq!(
        evaluate_open_single_row(&until_false, &slots, 2, &[true]).0,
        DiscreteEvaluationPossibilities::False,
        "a false right annihilator settles unbounded until"
    );
    let release_true = [
        until_false[0],
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1311),
            kind: DiscreteNodeKind::True,
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1312),
            kind: DiscreteNodeKind::Release {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                left: 0,
                right: 1,
            },
        },
    ];
    assert_eq!(
        evaluate_open_single_row(&release_true, &slots, 2, &[false]).0,
        DiscreteEvaluationPossibilities::True,
        "a true right annihilator settles unbounded release"
    );
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-2"]
#[test]
fn release_keeps_the_first_resolved_counterwitness() {
    let slots = one_slot();
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1341),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1342),
            kind: DiscreteNodeKind::Release {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                left: 0,
                right: 0,
            },
        },
    ];
    let graph = DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile: "mltl.closed-trace/v1",
        extent: DiscreteExtent::Closed { last: 1 },
        root: 1,
        prepared_formula: PreparedFormulaIdentity::new(1341),
        nodes: &nodes,
        atom_slots: &slots,
    };
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(134), limits());
    host.cell = Some(AtomCell::Known(false));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(134),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .expect("closed word allocates");
    for cursor in 0..=1 {
        state
            .advance(
                property,
                AdvanceInput {
                    cursor,
                    position: cursor,
                    progressed: true,
                    counted_edge: cursor != 0,
                    active: true,
                    closes_loop: false,
                    loop_start: None,
                },
                &mut host,
            )
            .expect("closed word advances");
    }
    let result = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 2,
            max_work: 100,
            max_completions: 8,
            max_scratch_bytes: 100_000,
        },
        &mut host,
    )
    .expect("release evaluates");
    assert_eq!(
        result.completed[0].possibilities,
        DiscreteEvaluationPossibilities::False
    );
    assert_eq!(result.completed[0].decisive_position, Some(0));
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-044-AC-3"]
#[test]
fn observed_infinite_prefix_future_witness_keeps_its_atom_and_position() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1311),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1312),
            kind: DiscreteNodeKind::Future {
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
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(131), limits());
    host.cell = Some(AtomCell::Known(true));
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(131),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .expect("open infinite prefix allocates");
    state
        .advance(
            property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: true,
                active: true,
                closes_loop: false,
                loop_start: None,
            },
            &mut host,
        )
        .expect("observed witness is read");
    let result = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 1_000,
            max_completions: 8,
            max_scratch_bytes: 100_000,
        },
        &mut host,
    )
    .expect("prefix witness evaluates");
    let result = &result.completed[0];
    assert_eq!(result.possibilities, DiscreteEvaluationPossibilities::True);
    assert_eq!(result.decisive_position, Some(0));
    assert_eq!(
        result.decisive_atom,
        Some(tl_mltl::AtomCellKey {
            position: 0,
            slot: slots[0].identity(),
        })
    );
}

#[doc = "Trace: TC-193, FR-044-AC-1, FR-044-AC-2, FR-044-AC-6, FR-044-AC-10"]
#[cfg(feature = "independent-checking")]
#[test]
fn short_three_symbol_words_match_the_independent_closed_oracle_at_every_anchor() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1321),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1322),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let oracle = tl_oracle::Formula::Future(
        tl_oracle::Interval::Closed { start: 0, end: 1 },
        Box::new(tl_oracle::Formula::Atom(PropositionId(0))),
    );
    let mut checked_words = 0_u64;
    for len in 1..=4_u32 {
        for code in 0..3_u32.pow(len) {
            let mut digits = code;
            let values: Vec<u32> = (0..len)
                .map(|_| {
                    let value = digits % 3;
                    digits /= 3;
                    value
                })
                .collect();
            let last = u64::from(len - 1);
            let graph = atom_graph(
                "mltl.closed-trace/v1",
                DiscreteExtent::Closed { last },
                &nodes,
                &slots,
            );
            let mut host = TestHost {
                position_cells: values
                    .iter()
                    .enumerate()
                    .map(|(position, value)| {
                        (
                            u64::try_from(position).expect("short word"),
                            slots[0].identity(),
                            match value {
                                0 => AtomCell::Known(false),
                                1 => AtomCell::Known(true),
                                _ => AtomCell::Missing(AtomCellIdentity::new(
                                    u64::try_from(position).expect("short word") + 1,
                                )),
                            },
                        )
                    })
                    .collect(),
                ..TestHost::default()
            };
            let plan = PreparedPlan::prepare(
                graph,
                ExecutionRegistryIdentity::new(132),
                limits(),
                &mut host,
            )
            .expect("short word graph prepares");
            let property = plan.property();
            let mut state = ExecutionState::new(
                property,
                ExecutionBindingIdentity::new(132),
                execution_stream(property),
                execution_limits(5),
                &mut host,
            )
            .expect("short word state allocates");
            for (position, _) in values.iter().enumerate() {
                let cursor = u64::try_from(position).expect("short word");
                state
                    .advance(
                        property,
                        AdvanceInput {
                            cursor,
                            position: cursor,
                            progressed: true,
                            counted_edge: true,
                            active: true,
                            #[cfg(feature = "infinite-trace")]
                            closes_loop: false,
                            #[cfg(feature = "infinite-trace")]
                            loop_start: None,
                        },
                        &mut host,
                    )
                    .expect("word position advances");
            }
            let anchors: Vec<u64> = (0..len).map(u64::from).collect();
            let actual = tl_mltl::evaluate_all(
                property,
                &state,
                &anchors,
                DistanceMode::Position,
                DiscreteEvaluationLimits {
                    max_diagnostic_polls: 4,
                    max_work: 10_000,
                    max_completions: 64,
                    max_scratch_bytes: 1_000_000,
                },
                &mut host,
            )
            .expect("all short-word anchors evaluate");
            assert!(actual.stopped_at.is_none());
            let unknown_positions = values
                .iter()
                .enumerate()
                .filter_map(|(position, value)| (*value == 2).then_some(position))
                .collect::<Vec<_>>();
            let mut expected = vec![BTreeSet::new(); values.len()];
            for completion in 0..(1_usize << unknown_positions.len()) {
                let oracle_cells: Vec<BTreeMap<PropositionId, bool>> = values
                    .iter()
                    .enumerate()
                    .map(|(position, value)| {
                        let value = match *value {
                            0 => false,
                            1 => true,
                            _ => {
                                let unknown = unknown_positions
                                    .iter()
                                    .position(|candidate| *candidate == position)
                                    .expect("unknown position has a completion index");
                                completion & (1 << unknown) != 0
                            }
                        };
                        BTreeMap::from([(PropositionId(0), value)])
                    })
                    .collect();
                let complete_word = oracle_cells
                    .iter()
                    .map(|cell| [cell[&PropositionId(0)], false])
                    .collect::<Vec<_>>();
                for (position, outcomes) in expected.iter_mut().enumerate() {
                    let oracle_value = tl_oracle::evaluate_closed_trace_v1(
                        &oracle,
                        &oracle_cells,
                        position,
                        tl_oracle::Limits::default(),
                    )
                    .expect("oracle evaluates a bounded word");
                    assert_eq!(
                        finite_harness::production(
                            finite_harness::Profile::ClosedFuture,
                            &oracle,
                            &complete_word,
                            position,
                        ),
                        tl_oracle::population::CaseResult::Admitted(oracle_value),
                        "legacy native evaluator agrees for word {values:?} at {position}"
                    );
                    outcomes.insert(oracle_value);
                }
            }
            assert_eq!(actual.completed.len(), values.len());
            for (position, (result, expected)) in
                actual.completed.iter().zip(expected.iter()).enumerate()
            {
                let single = tl_mltl::evaluate_at(
                    property,
                    &state,
                    u64::try_from(position).expect("short word anchor"),
                    DistanceMode::Position,
                    DiscreteEvaluationLimits {
                        max_diagnostic_polls: 4,
                        max_work: 10_000,
                        max_completions: 64,
                        max_scratch_bytes: 1_000_000,
                    },
                    &mut host,
                )
                .expect("single short-word anchor evaluates");
                assert_eq!(single.completed[0], *result, "word={values:?}");
                assert!(result.active);
                assert!(!result.support.is_empty());
                assert!(result.support.iter().all(|cell| {
                    cell.position < u64::try_from(values.len()).expect("short word length")
                        && cell.slot == slots[0].identity()
                }));
                if result.possibilities == DiscreteEvaluationPossibilities::True {
                    assert!(result.decisive_atom.is_some(), "true witness is retained");
                }
                if let Some(decisive) = result.decisive_atom {
                    assert!(result.support.contains(&decisive));
                    assert_eq!(result.decisive_position, Some(decisive.position));
                } else {
                    assert_eq!(result.decisive_position, None);
                }
                assert_eq!(
                    result.possibilities,
                    match (expected.contains(&false), expected.contains(&true),) {
                        (true, false) => DiscreteEvaluationPossibilities::False,
                        (false, true) => DiscreteEvaluationPossibilities::True,
                        _ => DiscreteEvaluationPossibilities::Both,
                    },
                    "word={values:?} position={position}"
                );
            }
            let first_actual_failure = actual
                .completed
                .iter()
                .position(|result| result.possibilities == DiscreteEvaluationPossibilities::False);
            let first_expected_failure = expected
                .iter()
                .position(|outcomes| outcomes == &BTreeSet::from([false]));
            assert_eq!(
                first_actual_failure, first_expected_failure,
                "word={values:?}"
            );
            let ordered: Vec<u64> = anchors.iter().rev().chain(&anchors[..1]).copied().collect();
            let reads = host.reads;
            let observations = host.availability_reads;
            let limits = DiscreteEvaluationLimits {
                max_diagnostic_polls: 128,
                max_work: 100_000,
                max_completions: 128,
                max_scratch_bytes: 1_000_000,
            };
            let reordered = tl_mltl::evaluate_all(
                property,
                &state,
                &ordered,
                DistanceMode::Position,
                limits,
                &mut host,
            )
            .expect("repeated and reversed anchors evaluate");
            assert!(
                reordered.stopped_at.is_none(),
                "word={values:?} anchors={ordered:?}: {:?}",
                reordered.stopped_at
            );
            assert_eq!(reordered.completed.len(), ordered.len());
            for (&anchor, result) in ordered.iter().zip(&reordered.completed) {
                assert_eq!(*result, actual.completed[usize::try_from(anchor).unwrap()]);
            }
            let empty = tl_mltl::evaluate_all(
                property,
                &state,
                &[],
                DistanceMode::Position,
                limits,
                &mut host,
            )
            .expect("empty anchor requests evaluate");
            assert!(empty.stopped_at.is_none());
            assert!(empty.completed.is_empty());
            assert_eq!(host.reads, reads);
            assert_eq!(host.availability_reads, observations);
            checked_words += 1;
        }
    }
    assert_eq!(checked_words, 120);
}

#[doc = "Trace: FR-044-AC-2, FR-044-AC-6"]
#[cfg(feature = "independent-checking")]
#[test]
fn fourteen_closed_formulae_match_both_oracles_on_all_short_words() {
    use tl_oracle::Formula as F;
    let atom = || Box::new(F::Atom(PropositionId(0)));
    let interval = |start, end| tl_oracle::Interval::Closed { start, end };
    let formulas = vec![
        F::False,
        F::True,
        F::Atom(PropositionId(0)),
        F::Not(atom()),
        F::And(atom(), Box::new(F::True)),
        F::Or(atom(), Box::new(F::False)),
        F::Implies(atom(), Box::new(F::True)),
        F::Equivalent(atom(), atom()),
        F::Future(interval(0, 1), atom()),
        F::Globally(interval(0, 1), atom()),
        F::Until(interval(0, 1), atom(), Box::new(F::True)),
        F::Release(interval(0, 1), atom(), Box::new(F::False)),
        F::Future(
            interval(1, 2),
            Box::new(F::Or(atom(), Box::new(F::Not(atom())))),
        ),
        F::Globally(interval(1, 2), Box::new(F::Implies(atom(), atom()))),
    ];
    assert_eq!(formulas.len(), 14);
    let slots = one_slot();
    for (formula_index, oracle) in formulas.iter().enumerate() {
        let mut nodes = Vec::new();
        let root = lower_discrete_oracle_formula(oracle, &mut nodes);
        for len in 1..=4_u32 {
            for code in 0..3_u32.pow(len) {
                let mut digits = code;
                let values: Vec<u32> = (0..len)
                    .map(|_| {
                        let value = digits % 3;
                        digits /= 3;
                        value
                    })
                    .collect();
                let last = u64::from(len - 1);
                let graph = DiscreteGraphInput {
                    edition: DISCRETE_GRAPH_V1,
                    profile: "mltl.closed-trace/v1",
                    extent: DiscreteExtent::Closed { last },
                    root,
                    prepared_formula: PreparedFormulaIdentity::new(
                        20_000 + u64::try_from(formula_index).expect("small formula list"),
                    ),
                    nodes: &nodes,
                    atom_slots: &slots,
                };
                let mut host = TestHost {
                    position_cells: values
                        .iter()
                        .enumerate()
                        .map(|(position, value)| {
                            (
                                u64::try_from(position).expect("short word"),
                                slots[0].identity(),
                                match value {
                                    0 => AtomCell::Known(false),
                                    1 => AtomCell::Known(true),
                                    _ => AtomCell::Missing(AtomCellIdentity::new(
                                        u64::try_from(position).expect("short word") + 1,
                                    )),
                                },
                            )
                        })
                        .collect(),
                    ..TestHost::default()
                };
                let plan = PreparedPlan::prepare(
                    graph,
                    ExecutionRegistryIdentity::new(140 + formula_index as u64),
                    limits(),
                    &mut host,
                )
                .expect("formula graph prepares");
                let property = plan.property();
                let mut state = ExecutionState::new(
                    property,
                    ExecutionBindingIdentity::new(140 + formula_index as u64),
                    execution_stream(property),
                    execution_limits(5),
                    &mut host,
                )
                .expect("word state allocates");
                for (position, _) in values.iter().enumerate() {
                    let cursor = u64::try_from(position).expect("short word");
                    state
                        .advance(
                            property,
                            AdvanceInput {
                                cursor,
                                position: cursor,
                                progressed: true,
                                counted_edge: true,
                                active: true,
                                #[cfg(feature = "infinite-trace")]
                                closes_loop: false,
                                #[cfg(feature = "infinite-trace")]
                                loop_start: None,
                            },
                            &mut host,
                        )
                        .expect("word position advances");
                }
                let anchors: Vec<u64> = (0..len).map(u64::from).collect();
                let actual = tl_mltl::evaluate_all(
                    property,
                    &state,
                    &anchors,
                    DistanceMode::Position,
                    DiscreteEvaluationLimits {
                        max_diagnostic_polls: 4,
                        max_work: 50_000,
                        max_completions: 64,
                        max_scratch_bytes: 2_000_000,
                    },
                    &mut host,
                )
                .expect("formula evaluates at every anchor");
                assert!(actual.stopped_at.is_none());
                let unknown_positions = values
                    .iter()
                    .enumerate()
                    .filter_map(|(position, value)| (*value == 2).then_some(position))
                    .collect::<Vec<_>>();
                let mut expected = vec![BTreeSet::new(); values.len()];
                for completion in 0..(1_usize << unknown_positions.len()) {
                    let cells: Vec<BTreeMap<PropositionId, bool>> = values
                        .iter()
                        .enumerate()
                        .map(|(position, value)| {
                            let value = match *value {
                                0 => false,
                                1 => true,
                                _ => {
                                    let unknown = unknown_positions
                                        .iter()
                                        .position(|candidate| *candidate == position)
                                        .expect("unknown position has a completion index");
                                    completion & (1 << unknown) != 0
                                }
                            };
                            BTreeMap::from([(PropositionId(0), value)])
                        })
                        .collect();
                    let complete_word = cells
                        .iter()
                        .map(|cell| [cell[&PropositionId(0)], false])
                        .collect::<Vec<_>>();
                    for (position, outcomes) in expected.iter_mut().enumerate() {
                        let reference = tl_oracle::evaluate_closed_trace_v1(
                            oracle,
                            &cells,
                            position,
                            tl_oracle::Limits::default(),
                        )
                        .expect("closed-trace oracle evaluates");
                        assert_eq!(
                            finite_harness::production(
                                finite_harness::Profile::ClosedFuture,
                                oracle,
                                &complete_word,
                                position,
                            ),
                            tl_oracle::population::CaseResult::Admitted(reference),
                            "native oracle mismatch formula={formula_index} word={values:?} at={position}"
                        );
                        outcomes.insert(reference);
                    }
                }
                assert_eq!(actual.completed.len(), values.len());
                for (position, (result, outcomes)) in
                    actual.completed.iter().zip(expected.iter()).enumerate()
                {
                    assert!(result.active);
                    assert_eq!(
                        result.possibilities,
                        match (outcomes.contains(&false), outcomes.contains(&true)) {
                            (true, false) => DiscreteEvaluationPossibilities::False,
                            (false, true) => DiscreteEvaluationPossibilities::True,
                            _ => DiscreteEvaluationPossibilities::Both,
                        },
                        "formula={formula_index} word={values:?} position={position}"
                    );
                }
                assert_eq!(
                    actual.completed.iter().position(|result| {
                        result.possibilities == DiscreteEvaluationPossibilities::False
                    }),
                    expected
                        .iter()
                        .position(|outcomes| { outcomes == &BTreeSet::from([false]) }),
                    "first failure formula={formula_index} word={values:?}"
                );
            }
        }
    }
}

#[doc = "Trace: TC-193, FR-044-AC-2, FR-044-AC-6"]
#[cfg(feature = "independent-checking")]
#[test]
fn short_three_symbol_histories_match_origin_complete_oracles_at_every_anchor() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1341),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1342),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 0,
            },
        },
    ];
    let slots = one_slot();
    let oracle = tl_oracle::Formula::Once(
        tl_oracle::Interval::Closed { start: 0, end: 1 },
        Box::new(tl_oracle::Formula::Atom(PropositionId(0))),
    );
    let mut checked_words = 0_u64;
    for len in 1..=4_u32 {
        for code in 0..3_u32.pow(len) {
            let mut digits = code;
            let values: Vec<u32> = (0..len)
                .map(|_| {
                    let value = digits % 3;
                    digits /= 3;
                    value
                })
                .collect();
            let last = u64::from(len - 1);
            let graph = atom_graph(
                "mltl.origin-complete-history/v1",
                DiscreteExtent::Closed { last },
                &nodes,
                &slots,
            );
            let mut host = TestHost {
                position_cells: values
                    .iter()
                    .enumerate()
                    .map(|(position, value)| {
                        (
                            u64::try_from(position).expect("short history"),
                            slots[0].identity(),
                            match value {
                                0 => AtomCell::Known(false),
                                1 => AtomCell::Known(true),
                                _ => AtomCell::Missing(AtomCellIdentity::new(
                                    u64::try_from(position).expect("short history") + 1,
                                )),
                            },
                        )
                    })
                    .collect(),
                ..TestHost::default()
            };
            let plan = PreparedPlan::prepare(
                graph,
                ExecutionRegistryIdentity::new(134),
                limits(),
                &mut host,
            )
            .expect("short history graph prepares");
            let property = plan.property();
            let mut state = ExecutionState::new(
                property,
                ExecutionBindingIdentity::new(134),
                execution_stream(property),
                execution_limits(5),
                &mut host,
            )
            .expect("short history state allocates");
            for (position, _) in values.iter().enumerate() {
                let cursor = u64::try_from(position).expect("short history");
                state
                    .advance(
                        property,
                        AdvanceInput {
                            cursor,
                            position: cursor,
                            progressed: true,
                            counted_edge: true,
                            active: true,
                            #[cfg(feature = "infinite-trace")]
                            closes_loop: false,
                            #[cfg(feature = "infinite-trace")]
                            loop_start: None,
                        },
                        &mut host,
                    )
                    .expect("history position advances");
            }
            let anchors: Vec<u64> = (0..len).map(u64::from).collect();
            let actual = tl_mltl::evaluate_all(
                property,
                &state,
                &anchors,
                DistanceMode::Position,
                DiscreteEvaluationLimits {
                    max_diagnostic_polls: 4,
                    max_work: 10_000,
                    max_completions: 64,
                    max_scratch_bytes: 1_000_000,
                },
                &mut host,
            )
            .expect("all short-history anchors evaluate");
            assert!(actual.stopped_at.is_none());
            let unknown_positions = values
                .iter()
                .enumerate()
                .filter_map(|(position, value)| (*value == 2).then_some(position))
                .collect::<Vec<_>>();
            let mut expected = vec![BTreeSet::new(); values.len()];
            for completion in 0..(1_usize << unknown_positions.len()) {
                let oracle_cells: Vec<BTreeMap<PropositionId, bool>> = values
                    .iter()
                    .enumerate()
                    .map(|(position, value)| {
                        let value = match *value {
                            0 => false,
                            1 => true,
                            _ => {
                                let unknown = unknown_positions
                                    .iter()
                                    .position(|candidate| *candidate == position)
                                    .expect("unknown position has a completion index");
                                completion & (1 << unknown) != 0
                            }
                        };
                        BTreeMap::from([(PropositionId(0), value)])
                    })
                    .collect();
                let complete_word = oracle_cells
                    .iter()
                    .map(|cell| [cell[&PropositionId(0)], false])
                    .collect::<Vec<_>>();
                for (position, outcomes) in expected.iter_mut().enumerate() {
                    let oracle_value = tl_oracle::evaluate_origin_complete(
                        &oracle,
                        &oracle_cells,
                        position,
                        tl_oracle::Limits::default(),
                    )
                    .expect("origin-complete oracle evaluates the history");
                    assert_eq!(
                        finite_harness::production(
                            finite_harness::Profile::OriginPast,
                            &oracle,
                            &complete_word,
                            position,
                        ),
                        tl_oracle::population::CaseResult::Admitted(oracle_value),
                        "legacy native evaluator agrees for history {values:?} at {position}"
                    );
                    outcomes.insert(oracle_value);
                }
            }
            assert_eq!(actual.completed.len(), values.len());
            for (position, (result, expected)) in
                actual.completed.iter().zip(expected.iter()).enumerate()
            {
                assert!(result.active);
                assert_eq!(
                    result.possibilities,
                    match (expected.contains(&false), expected.contains(&true)) {
                        (true, false) => DiscreteEvaluationPossibilities::False,
                        (false, true) => DiscreteEvaluationPossibilities::True,
                        _ => DiscreteEvaluationPossibilities::Both,
                    },
                    "history={values:?} position={position}"
                );
            }
            assert_eq!(
                actual.completed.iter().position(|result| {
                    result.possibilities == DiscreteEvaluationPossibilities::False
                }),
                expected
                    .iter()
                    .position(|outcomes| outcomes == &BTreeSet::from([false])),
                "first failure history={values:?}"
            );
            checked_words += 1;
        }
    }
    assert_eq!(checked_words, 120);
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: TC-193, FR-044-AC-5, FR-044-AC-6"]
#[cfg(feature = "independent-checking")]
#[test]
fn all_short_lasso_decompositions_match_the_independent_fixpoint_oracle() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1331),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1332),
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
    let oracle = tl_oracle::Formula::Globally(
        tl_oracle::Interval::Unbounded { start: 0 },
        Box::new(tl_oracle::Formula::Atom(PropositionId(0))),
    );
    let independent_formula = InfiniteFormulaDocument::new(
        SemanticProfile::InfiniteTraceV1,
        InfiniteClock::EventPosition,
        NodeId(1),
        vec![
            InfiniteNode::new(InfiniteNodeKind::Proposition {
                proposition: PropositionId(0),
            }),
            InfiniteNode::new(InfiniteNodeKind::Globally {
                interval: TemporalInterval::Unbounded(UnboundedInterval::new(0)),
                operand: NodeId(0),
            }),
        ],
    )
    .expect("independent lasso formula validates");
    let mut checked = 0_u64;
    for len in 1..=3_u32 {
        for prefix in 0..len {
            for code in 0..3_u32.pow(len) {
                let mut digits = code;
                let values: Vec<u32> = (0..len)
                    .map(|_| {
                        let value = digits % 3;
                        digits /= 3;
                        value
                    })
                    .collect();
                let last = values.len() - 1;
                let graph = atom_graph(
                    "mltl.infinite-trace/v1",
                    DiscreteExtent::Open { origin: 0 },
                    &nodes,
                    &slots,
                );
                let mut host = TestHost {
                    position_cells: values
                        .iter()
                        .enumerate()
                        .map(|(position, value)| {
                            (
                                u64::try_from(position).expect("short lasso"),
                                slots[0].identity(),
                                match value {
                                    0 => AtomCell::Known(false),
                                    1 => AtomCell::Known(true),
                                    _ => AtomCell::Missing(AtomCellIdentity::new(
                                        u64::try_from(position).expect("short lasso") + 1,
                                    )),
                                },
                            )
                        })
                        .collect(),
                    ..TestHost::default()
                };
                let plan = PreparedPlan::prepare(
                    graph,
                    ExecutionRegistryIdentity::new(133),
                    limits(),
                    &mut host,
                )
                .expect("short lasso graph prepares");
                let property = plan.property();
                let mut state = ExecutionState::new(
                    property,
                    ExecutionBindingIdentity::new(133),
                    execution_stream(property),
                    execution_limits(8),
                    &mut host,
                )
                .expect("short lasso state allocates");
                for (position, _) in values.iter().enumerate() {
                    let cursor = u64::try_from(position).expect("short lasso");
                    state
                        .advance(
                            property,
                            AdvanceInput {
                                cursor,
                                position: cursor,
                                progressed: true,
                                counted_edge: true,
                                active: true,
                                closes_loop: false,
                                loop_start: None,
                            },
                            &mut host,
                        )
                        .expect("lasso position advances");
                }
                let closure_cursor = u64::try_from(values.len()).expect("short lasso");
                state
                    .advance(
                        property,
                        AdvanceInput {
                            cursor: closure_cursor,
                            position: u64::from(prefix),
                            progressed: true,
                            counted_edge: true,
                            active: true,
                            closes_loop: true,
                            loop_start: Some(u64::from(prefix)),
                        },
                        &mut host,
                    )
                    .expect("lasso closes on a retained loop position");
                let anchors: Vec<u64> = (0..=closure_cursor).collect();
                let actual = tl_mltl::evaluate_all(
                    property,
                    &state,
                    &anchors,
                    DistanceMode::Position,
                    DiscreteEvaluationLimits {
                        max_diagnostic_polls: 4,
                        max_work: 20_000,
                        max_completions: 64,
                        max_scratch_bytes: 2_000_000,
                    },
                    &mut host,
                )
                .expect("all lasso anchors evaluate");
                assert!(actual.stopped_at.is_none());
                let unknown_positions = values
                    .iter()
                    .enumerate()
                    .filter_map(|(position, value)| (*value == 2).then_some(position))
                    .collect::<Vec<_>>();
                let mut expected = vec![BTreeSet::new(); actual.completed.len()];
                for completion in 0..(1_usize << unknown_positions.len()) {
                    let complete_values = values
                        .iter()
                        .enumerate()
                        .map(|(position, value)| match *value {
                            0 => false,
                            1 => true,
                            _ => {
                                let unknown = unknown_positions
                                    .iter()
                                    .position(|candidate| *candidate == position)
                                    .expect("unknown position has a completion index");
                                completion & (1 << unknown) != 0
                            }
                        })
                        .collect::<Vec<_>>();
                    let oracle_cells: Vec<BTreeMap<PropositionId, bool>> = complete_values
                        .iter()
                        .map(|value| BTreeMap::from([(PropositionId(0), *value)]))
                        .collect();
                    for (position, outcomes) in expected.iter_mut().enumerate() {
                        outcomes.insert(
                            tl_oracle::fixpoint::decide_complete(
                                &oracle,
                                &oracle_cells,
                                prefix as usize,
                                position,
                                tl_oracle::Limits::default(),
                            )
                            .expect("independent fixpoint oracle settles the completed lasso"),
                        );
                    }
                }
                let propositions = vec![PropositionId(0)];
                let observations = values
                    .iter()
                    .enumerate()
                    .map(|(position, value)| {
                        let valuation = PartialValuation::new(
                            "discrete-lasso-corpus".to_owned(),
                            &propositions,
                            vec![ValuationEntry {
                                proposition: PropositionId(0),
                                value: match *value {
                                    0 => PartialValue::False,
                                    1 => PartialValue::True,
                                    _ => PartialValue::Missing,
                                },
                            }],
                        )
                        .expect("complete lasso valuation validates");
                        TraceObservation {
                            position: u32::try_from(position).expect("short lasso"),
                            valuation,
                        }
                    })
                    .collect::<Vec<_>>();
                let prefix_observations = observations[..prefix as usize].to_vec();
                let loop_observations = observations[prefix as usize..].to_vec();
                let independent_trace = LassoTraceDocument::new(
                    SemanticProfile::InfiniteTraceV1,
                    InfiniteClock::EventPosition,
                    "discrete-lasso-corpus".to_owned(),
                    propositions,
                    prefix_observations,
                    loop_observations,
                )
                .expect("complete lasso trace validates");
                let graph_id = independent_formula
                    .content_identity()
                    .expect("formula identity encodes");
                let trace_id = independent_trace
                    .content_identity()
                    .expect("trace identity encodes");
                for (position, (result, expected)) in
                    actual.completed.iter().zip(expected.iter()).enumerate()
                {
                    let single = tl_mltl::evaluate_at(
                        property,
                        &state,
                        u64::try_from(position).expect("short lasso anchor"),
                        DistanceMode::Position,
                        DiscreteEvaluationLimits {
                            max_diagnostic_polls: 4,
                            max_work: 20_000,
                            max_completions: 64,
                            max_scratch_bytes: 2_000_000,
                        },
                        &mut host,
                    )
                    .expect("single lasso anchor evaluates");
                    assert_eq!(single.completed[0], *result, "values={values:?}");
                    let independent =
                        tl_mltl::infinite::evaluate_lasso(&tl_mltl::infinite::LassoRequest {
                            formula: &independent_formula,
                            trace: &independent_trace,
                            fairness: None,
                            evidence_closure: tl_mltl::infinite::EvidenceClosure::Closed,
                            graph_id: &graph_id,
                            trace_id: &trace_id,
                            selected_position: u64::try_from(position)
                                .expect("short lasso position"),
                            limit: tl_mltl::infinite::EvaluationLimit::default(),
                        })
                        .expect("independent native lasso evaluator settles the loop");
                    let independent_possibilities = match independent.disposition {
                        tl_mltl::infinite::Disposition::Proved => {
                            DiscreteEvaluationPossibilities::True
                        }
                        tl_mltl::infinite::Disposition::Refuted => {
                            DiscreteEvaluationPossibilities::False
                        }
                        tl_mltl::infinite::Disposition::Inconclusive => {
                            DiscreteEvaluationPossibilities::Both
                        }
                        other => panic!("complete short lasso returned {other:?}"),
                    };
                    let expected_possibilities =
                        match (expected.contains(&false), expected.contains(&true)) {
                            (true, false) => DiscreteEvaluationPossibilities::False,
                            (false, true) => DiscreteEvaluationPossibilities::True,
                            _ => DiscreteEvaluationPossibilities::Both,
                        };
                    if expected_possibilities == DiscreteEvaluationPossibilities::Both {
                        assert_eq!(
                            result.reason,
                            Some(DiscreteEvaluationReason::MissingCell),
                            "partial lasso reports its unresolved cell"
                        );
                    } else {
                        assert!(
                            result.reason.is_none()
                                || result.reason == Some(DiscreteEvaluationReason::MissingCell),
                            "settled lasso reports only relevant missing-cell evidence"
                        );
                    }
                    assert!(result.support.iter().all(|cell| {
                        cell.position < u64::try_from(values.len()).expect("short lasso length")
                            && cell.slot == slots[0].identity()
                    }));
                    assert!(!result.support.is_empty());
                    if let Some(decisive) = result.decisive_atom {
                        assert!(result.support.contains(&decisive));
                        assert_eq!(result.decisive_position, Some(decisive.position));
                    } else {
                        assert_eq!(result.decisive_position, None);
                    }
                    assert_eq!(
                        result.possibilities, expected_possibilities,
                        "prefix={prefix} values={values:?} position={position}"
                    );
                    assert_eq!(
                        independent_possibilities, expected_possibilities,
                        "independent lasso evaluator prefix={prefix} values={values:?} position={position}"
                    );
                }
                assert_eq!(actual.completed.len(), last + 2);
                let actual_first_failure = actual.completed.iter().position(|result| {
                    result.possibilities == DiscreteEvaluationPossibilities::False
                });
                let expected_first_failure = expected
                    .iter()
                    .position(|outcomes| outcomes == &BTreeSet::from([false]));
                assert_eq!(
                    actual_first_failure, expected_first_failure,
                    "prefix={prefix} values={values:?}"
                );
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 102);
}

#[doc = "Trace: FR-044-AC-5, FR-044-AC-6"]
#[cfg(feature = "infinite-trace")]
#[cfg(feature = "independent-checking")]
#[test]
fn ten_infinite_formulae_match_fixpoints_on_all_short_lassos() {
    use tl_oracle::Formula as F;
    let atom = || Box::new(F::Atom(PropositionId(0)));
    let negated = || Box::new(F::Not(atom()));
    let unbounded = |start| tl_oracle::Interval::Unbounded { start };
    let bounded = tl_oracle::Interval::Closed { start: 0, end: 2 };
    let formulas = vec![
        F::Atom(PropositionId(0)),
        F::Not(atom()),
        F::Future(unbounded(0), atom()),
        F::Globally(unbounded(0), atom()),
        F::Until(unbounded(0), atom(), negated()),
        F::Release(unbounded(0), atom(), negated()),
        F::Once(bounded, atom()),
        F::Historically(bounded, atom()),
        F::Since(bounded, atom(), negated()),
        F::Triggered(bounded, atom(), negated()),
    ];
    assert_eq!(formulas.len(), 10);
    let slots = one_slot();
    for (formula_index, oracle) in formulas.iter().enumerate() {
        let mut nodes = Vec::new();
        let root = lower_discrete_oracle_formula(oracle, &mut nodes);
        for len in 1..=3_u32 {
            for prefix in 0..len {
                for code in 0..3_u32.pow(len) {
                    let mut digits = code;
                    let values: Vec<u32> = (0..len)
                        .map(|_| {
                            let value = digits % 3;
                            digits /= 3;
                            value
                        })
                        .collect();
                    let graph = DiscreteGraphInput {
                        edition: DISCRETE_GRAPH_V1,
                        profile: "mltl.infinite-trace/v1",
                        extent: DiscreteExtent::Open { origin: 0 },
                        root,
                        prepared_formula: PreparedFormulaIdentity::new(
                            30_000 + u64::try_from(formula_index).expect("small formula list"),
                        ),
                        nodes: &nodes,
                        atom_slots: &slots,
                    };
                    let registry = ExecutionRegistryIdentity::new(
                        300 + u64::try_from(formula_index).expect("small formula list"),
                    );
                    let mut host = TestHost {
                        position_cells: values
                            .iter()
                            .enumerate()
                            .map(|(position, value)| {
                                (
                                    u64::try_from(position).expect("short lasso"),
                                    slots[0].identity(),
                                    match value {
                                        0 => AtomCell::Known(false),
                                        1 => AtomCell::Known(true),
                                        _ => AtomCell::Missing(AtomCellIdentity::new(
                                            u64::try_from(position).expect("short lasso") + 1,
                                        )),
                                    },
                                )
                            })
                            .collect(),
                        ..TestHost::default()
                    };
                    let plan = PreparedPlan::prepare(graph, registry, limits(), &mut host)
                        .expect("formula graph prepares");
                    let property = plan.property();
                    let binding = ExecutionBindingIdentity::new(
                        300 + u64::try_from(formula_index).expect("small formula list"),
                    );
                    let mut state = ExecutionState::new(
                        property,
                        binding,
                        execution_stream(property),
                        execution_limits(8),
                        &mut host,
                    )
                    .expect("lasso state allocates");
                    for (position, _) in values.iter().enumerate() {
                        let cursor = u64::try_from(position).expect("short lasso");
                        state
                            .advance(
                                property,
                                AdvanceInput {
                                    cursor,
                                    position: cursor,
                                    progressed: true,
                                    counted_edge: true,
                                    active: true,
                                    closes_loop: false,
                                    loop_start: None,
                                },
                                &mut host,
                            )
                            .expect("lasso position advances");
                    }
                    let closure_cursor = u64::try_from(values.len()).expect("short lasso");
                    state
                        .advance(
                            property,
                            AdvanceInput {
                                cursor: closure_cursor,
                                position: u64::from(prefix),
                                progressed: true,
                                counted_edge: true,
                                active: true,
                                closes_loop: true,
                                loop_start: Some(u64::from(prefix)),
                            },
                            &mut host,
                        )
                        .expect("lasso closes on a retained loop row");
                    let anchors: Vec<u64> = (0..=closure_cursor).collect();
                    let actual = tl_mltl::evaluate_all(
                        property,
                        &state,
                        &anchors,
                        DistanceMode::Position,
                        DiscreteEvaluationLimits {
                            max_diagnostic_polls: 8,
                            max_work: 100_000,
                            max_completions: 64,
                            max_scratch_bytes: 10_000_000,
                        },
                        &mut host,
                    )
                    .expect("all lasso anchors evaluate");
                    assert!(actual.stopped_at.is_none());
                    assert_eq!(actual.completed.len(), anchors.len());
                    let unknown_positions = values
                        .iter()
                        .enumerate()
                        .filter_map(|(position, value)| (*value == 2).then_some(position))
                        .collect::<Vec<_>>();
                    let mut expected = vec![BTreeSet::new(); actual.completed.len()];
                    for completion in 0..(1_usize << unknown_positions.len()) {
                        let cells: Vec<BTreeMap<PropositionId, bool>> = values
                            .iter()
                            .enumerate()
                            .map(|(position, value)| {
                                let value = match *value {
                                    0 => false,
                                    1 => true,
                                    _ => {
                                        let unknown = unknown_positions
                                            .iter()
                                            .position(|candidate| *candidate == position)
                                            .expect("unknown lasso position has an index");
                                        completion & (1 << unknown) != 0
                                    }
                                };
                                BTreeMap::from([(PropositionId(0), value)])
                            })
                            .collect();
                        for (position, outcomes) in expected.iter_mut().enumerate() {
                            outcomes.insert(
                                tl_oracle::fixpoint::decide_complete(
                                    oracle,
                                    &cells,
                                    prefix as usize,
                                    // The discrete API evaluates the closure
                                    // row at its logical position. The oracle
                                    // must see that visit, not fold it back to
                                    // the canonical loop entry.
                                    position,
                                    tl_oracle::Limits::default(),
                                )
                                .expect("independent fixpoint settles the completed lasso"),
                            );
                        }
                    }
                    for (position, (result, outcomes)) in
                        actual.completed.iter().zip(expected.iter()).enumerate()
                    {
                        assert!(result.active);
                        let single = tl_mltl::evaluate_at(
                            property,
                            &state,
                            u64::try_from(position).expect("short lasso anchor"),
                            DistanceMode::Position,
                            DiscreteEvaluationLimits {
                                max_diagnostic_polls: 8,
                                max_work: 100_000,
                                max_completions: 64,
                                max_scratch_bytes: 10_000_000,
                            },
                            &mut host,
                        )
                        .expect("single lasso anchor evaluates");
                        assert_eq!(single.completed[0], *result);
                        assert_eq!(
                            result.possibilities,
                            match (outcomes.contains(&false), outcomes.contains(&true)) {
                                (true, false) => DiscreteEvaluationPossibilities::False,
                                (false, true) => DiscreteEvaluationPossibilities::True,
                                _ => DiscreteEvaluationPossibilities::Both,
                            },
                            "formula={formula_index} prefix={prefix} values={values:?} position={position}"
                        );
                    }
                    assert_eq!(
                        actual.completed.iter().position(|result| {
                            result.possibilities == DiscreteEvaluationPossibilities::False
                        }),
                        expected
                            .iter()
                            .position(|outcomes| outcomes == &BTreeSet::from([false])),
                        "first failure formula={formula_index} prefix={prefix} values={values:?}"
                    );
                }
            }
        }
    }
}

#[doc = "Trace: FR-044-AC-2"]
#[test]
fn until_lower_bound_excludes_earlier_guard_positions_and_selects_witness() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1101),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1102),
            kind: DiscreteNodeKind::Atom { slot: 1 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1103),
            kind: DiscreteNodeKind::Until {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                left: 0,
                right: 1,
            },
        },
    ];
    let slots = [
        DiscreteAtomSlot::new(AtomSlotIdentity::new(1101)),
        DiscreteAtomSlot::new(AtomSlotIdentity::new(1102)),
    ];
    let graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 1 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(110), limits());
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(110),
        execution_stream(property),
        execution_limits(4),
        &mut host,
    )
    .expect("word state allocates");
    for (position, left, right) in [(0, false, false), (1, true, true)] {
        host.cells = vec![
            (slots[0].identity(), AtomCell::Known(left)),
            (slots[1].identity(), AtomCell::Known(right)),
        ];
        state
            .advance(
                property,
                AdvanceInput {
                    cursor: position,
                    position,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    #[cfg(feature = "infinite-trace")]
                    closes_loop: false,
                    #[cfg(feature = "infinite-trace")]
                    loop_start: None,
                },
                &mut host,
            )
            .expect("word row advances");
    }
    let outcome = tl_mltl::evaluate_at(
        property,
        &state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 2,
            max_work: 1_000,
            max_completions: 16,
            max_scratch_bytes: 100_000,
        },
        &mut host,
    )
    .expect("anchor is retained");
    let result = &outcome.completed[0];
    assert_eq!(result.possibilities, DiscreteEvaluationPossibilities::True);
    assert_eq!(
        result.decisive_atom,
        Some(tl_mltl::AtomCellKey {
            position: 1,
            slot: slots[1].identity(),
        })
    );
    assert_eq!(result.decisive_position, Some(1));

    let zero_lower_nodes = [
        nodes[0],
        nodes[1],
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1104),
            kind: DiscreteNodeKind::Until {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                left: 0,
                right: 1,
            },
        },
    ];
    let zero_graph = atom_graph(
        "mltl.closed-trace/v1",
        DiscreteExtent::Closed { last: 1 },
        &zero_lower_nodes,
        &slots,
    );
    let (zero_plan, mut zero_host) =
        prepare_plan(zero_graph, ExecutionRegistryIdentity::new(111), limits());
    let zero_property = zero_plan.property();
    let mut zero_state = ExecutionState::new(
        zero_property,
        ExecutionBindingIdentity::new(111),
        execution_stream(zero_property),
        execution_limits(4),
        &mut zero_host,
    )
    .expect("word state allocates");
    for (position, left, right) in [(0, false, false), (1, true, true)] {
        zero_host.cells = vec![
            (slots[0].identity(), AtomCell::Known(left)),
            (slots[1].identity(), AtomCell::Known(right)),
        ];
        zero_state
            .advance(
                zero_property,
                AdvanceInput {
                    cursor: position,
                    position,
                    progressed: true,
                    counted_edge: true,
                    active: true,
                    #[cfg(feature = "infinite-trace")]
                    closes_loop: false,
                    #[cfg(feature = "infinite-trace")]
                    loop_start: None,
                },
                &mut zero_host,
            )
            .expect("word row advances");
    }
    let zero_outcome = tl_mltl::evaluate_at(
        zero_property,
        &zero_state,
        0,
        DistanceMode::Position,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 2,
            max_work: 1_000,
            max_completions: 16,
            max_scratch_bytes: 100_000,
        },
        &mut zero_host,
    )
    .expect("anchor is retained");
    assert_eq!(
        zero_outcome.completed[0].possibilities,
        DiscreteEvaluationPossibilities::False
    );
}

#[doc = "Trace: FR-044-AC-5"]
#[test]
fn evaluator_stops_when_the_ring_evicted_required_past_history() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1201),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1202),
            kind: DiscreteNodeKind::StrongPrevious { operand: 0 },
        },
    ];
    let slots = one_slot();
    let graph = atom_graph(
        "tl-syntax.mixed-finite/v1",
        DiscreteExtent::Closed { last: 2 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(120), limits());
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(120),
        execution_stream(property),
        execution_limits(2),
        &mut host,
    )
    .expect("bounded carry allocates");
    for position in 0..3 {
        host.cell = Some(AtomCell::Known(position == 0));
        state
            .advance(
                property,
                AdvanceInput {
                    cursor: position,
                    position,
                    progressed: true,
                    counted_edge: position != 1,
                    active: true,
                    #[cfg(feature = "infinite-trace")]
                    closes_loop: false,
                    #[cfg(feature = "infinite-trace")]
                    loop_start: None,
                },
                &mut host,
            )
            .expect("word row advances");
    }
    let outcome = tl_mltl::evaluate_all(
        property,
        &state,
        &[2],
        DistanceMode::Counted,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 1_000,
            max_completions: 8,
            max_scratch_bytes: 100_000,
        },
        &mut host,
    )
    .expect("both anchors remain retained");
    assert!(outcome.completed.is_empty());
    assert!(matches!(
        outcome.stopped_at,
        Some((
            0,
            2,
            tl_mltl::DiscreteEvaluationStop::Limit(tl_mltl::DiscreteEvaluationStopLimit::Reach)
        ))
    ));
}

#[doc = "Trace: FR-044-AC-4"]
#[test]
fn counted_previous_uses_counted_distance_not_adjacent_storage_row() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1301),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1302),
            kind: DiscreteNodeKind::StrongPrevious { operand: 0 },
        },
    ];
    let slots = one_slot();
    let graph = atom_graph(
        "tl-syntax.mixed-finite/v1",
        DiscreteExtent::Closed { last: 2 },
        &nodes,
        &slots,
    );
    let (plan, mut host) = prepare_plan(graph, ExecutionRegistryIdentity::new(130), limits());
    let property = plan.property();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(130),
        execution_stream(property),
        execution_limits(4),
        &mut host,
    )
    .expect("word state allocates");
    for (position, value, counted_edge) in [(0, true, true), (1, false, true), (2, false, false)] {
        host.cell = Some(AtomCell::Known(value));
        state
            .advance(
                property,
                AdvanceInput {
                    cursor: position,
                    position,
                    progressed: true,
                    counted_edge,
                    active: true,
                    #[cfg(feature = "infinite-trace")]
                    closes_loop: false,
                    #[cfg(feature = "infinite-trace")]
                    loop_start: None,
                },
                &mut host,
            )
            .expect("word row advances");
    }
    let eval_limits = DiscreteEvaluationLimits {
        max_diagnostic_polls: 1,
        max_work: 1_000,
        max_completions: 8,
        max_scratch_bytes: 100_000,
    };
    let positional = tl_mltl::evaluate_at(
        property,
        &state,
        2,
        DistanceMode::Position,
        eval_limits,
        &mut host,
    )
    .expect("position anchor is retained");
    assert_eq!(
        positional.completed[0].possibilities,
        DiscreteEvaluationPossibilities::False
    );
    let counted = tl_mltl::evaluate_at(
        property,
        &state,
        2,
        DistanceMode::Counted,
        eval_limits,
        &mut host,
    )
    .expect("counted anchor is retained");
    assert_eq!(
        counted.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
}

#[doc = "Trace: FR-042-AC-1, FR-044-AC-2, FR-044-AC-4"]
#[test]
fn counted_previous_at_origin_matches_once_over_the_false_extension() {
    let slots = [];
    let previous_nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1401),
            kind: DiscreteNodeKind::True,
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1402),
            kind: DiscreteNodeKind::StrongPrevious { operand: 0 },
        },
    ];
    let previous_graph = atom_graph(
        "mltl.origin-complete-history/v1",
        DiscreteExtent::Closed { last: 0 },
        &previous_nodes,
        &slots,
    );
    let (previous_plan, mut previous_host) = prepare_plan(
        previous_graph,
        ExecutionRegistryIdentity::new(140),
        limits(),
    );
    let previous_property = previous_plan.property();
    let mut previous_state = ExecutionState::new(
        previous_property,
        ExecutionBindingIdentity::new(140),
        execution_stream(previous_property),
        execution_limits(2),
        &mut previous_host,
    )
    .expect("origin history allocates");
    previous_state
        .advance(
            previous_property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                #[cfg(feature = "infinite-trace")]
                closes_loop: false,
                #[cfg(feature = "infinite-trace")]
                loop_start: None,
            },
            &mut previous_host,
        )
        .expect("origin row advances");
    let previous = tl_mltl::evaluate_at(
        previous_property,
        &previous_state,
        0,
        DistanceMode::Counted,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 100,
            max_completions: 2,
            max_scratch_bytes: 10_000,
        },
        &mut previous_host,
    )
    .expect("origin is retained");

    let once_nodes = [
        previous_nodes[0],
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1403),
            kind: DiscreteNodeKind::Once {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(1),
                },
                operand: 0,
            },
        },
    ];
    let once_graph = atom_graph(
        "mltl.origin-complete-history/v1",
        DiscreteExtent::Closed { last: 0 },
        &once_nodes,
        &slots,
    );
    let (once_plan, mut once_host) =
        prepare_plan(once_graph, ExecutionRegistryIdentity::new(141), limits());
    let once_property = once_plan.property();
    let mut once_state = ExecutionState::new(
        once_property,
        ExecutionBindingIdentity::new(141),
        execution_stream(once_property),
        execution_limits(2),
        &mut once_host,
    )
    .expect("origin history allocates");
    once_state
        .advance(
            once_property,
            AdvanceInput {
                cursor: 0,
                position: 0,
                progressed: true,
                counted_edge: false,
                active: true,
                #[cfg(feature = "infinite-trace")]
                closes_loop: false,
                #[cfg(feature = "infinite-trace")]
                loop_start: None,
            },
            &mut once_host,
        )
        .expect("origin row advances");
    let once = tl_mltl::evaluate_at(
        once_property,
        &once_state,
        0,
        DistanceMode::Counted,
        DiscreteEvaluationLimits {
            max_diagnostic_polls: 1,
            max_work: 100,
            max_completions: 2,
            max_scratch_bytes: 10_000,
        },
        &mut once_host,
    )
    .expect("origin is retained");
    assert_eq!(
        previous.completed[0].possibilities,
        DiscreteEvaluationPossibilities::True
    );
    assert_eq!(
        once.completed[0].possibilities,
        previous.completed[0].possibilities
    );
}
