//! Opt-in successor and settlement checks against retained evaluation and
//! direct equations over short words.

use super::*;
use tl_mltl::AtomCellKey;

const WORD_POSITIONS: [u64; 4] = [0, 3, 6, 9];
const EVALUATION_LIMITS: DiscreteEvaluationLimits = DiscreteEvaluationLimits {
    max_diagnostic_polls: 4,
    max_work: 100_000,
    max_completions: 1_024,
    max_scratch_bytes: 100_000,
};
const RETENTION: ResidualLimits = ResidualLimits {
    detail: ResidualDetail::OutcomeOnly,
    max_evidence_keys: 0,
    max_undo_bytes: 4096,
};

type State<'plan, 'graph> = ResidualExecution<'plan, 'graph, ()>;

#[derive(Clone, Copy)]
enum Selector {
    Future,
    #[cfg(feature = "infinite-trace")]
    Safety,
}

impl Selector {
    fn root(self) -> DiscreteNodeKind {
        match self {
            Self::Future => DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(2),
                },
                operand: 0,
            },
            #[cfg(feature = "infinite-trace")]
            Self::Safety => DiscreteNodeKind::Globally {
                interval: DiscreteInterval {
                    start: 0,
                    end: None,
                },
                operand: 0,
            },
        }
    }

    fn profile(self) -> &'static str {
        match self {
            Self::Future => "mltl.online-prefix/v1",
            #[cfg(feature = "infinite-trace")]
            Self::Safety => "mltl.infinite-trace/v1",
        }
    }

    fn direct_settlement(self, word: &[bool]) -> (DiscreteEvaluationPossibilities, Option<usize>) {
        use DiscreteEvaluationPossibilities::{False, True};
        match self {
            Self::Future => {
                let witness = (1..word.len().min(3)).find(|index| word[*index]);
                (if witness.is_some() { True } else { False }, witness)
            }
            #[cfg(feature = "infinite-trace")]
            Self::Safety => {
                let breach = word.iter().position(|value| !value);
                let result = if breach.is_some() {
                    False
                } else {
                    DiscreteEvaluationPossibilities::Both
                };
                (result, breach)
            }
        }
    }

    fn current_breach(self, value: bool) -> bool {
        !value
            && match self {
                Self::Future => false,
                #[cfg(feature = "infinite-trace")]
                Self::Safety => true,
            }
    }

    fn settle_for_qualification(
        self,
        state: &mut State<'_, '_>,
        position: u64,
        host: &mut TestHost,
    ) -> DiscreteEvaluationPossibilities {
        let result = match self {
            Self::Future => {
                // A separate explicitly closed word at this prefix. This
                // comparison makes no assertion about an open Future verdict.
                let (settled, undo) = state
                    .close(closure_at(position), EVALUATION_LIMITS, host)
                    .unwrap();
                state.rollback(&mut undo.unwrap()).unwrap();
                settled
            }
            #[cfg(feature = "infinite-trace")]
            Self::Safety => state.settle_open(EVALUATION_LIMITS, host).unwrap(),
        };
        assert!(result.completed[0].support.is_empty());
        result.completed[0].possibilities
    }
}

fn start<'plan, 'graph>(
    property: PreparedProperty<'plan, 'graph>,
    binding: ExecutionBindingIdentity,
    host: &mut TestHost,
) -> State<'plan, 'graph> {
    ResidualExecution::new(
        property,
        binding,
        execution_stream(property),
        execution_limits(1),
        (),
        RETENTION,
        host,
    )
    .unwrap()
}

fn nodes(selector: Selector) -> [DiscreteNode; 2] {
    [
        one_atom_nodes()[0],
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1902),
            kind: selector.root(),
        },
    ]
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct View {
    position: tl_mltl::CarriedPosition,
    offset: u64,
    first: Option<u64>,
    mark: Option<u64>,
}

fn check_word(
    selector: Selector,
    property: PreparedProperty<'_, '_>,
    binding: ExecutionBindingIdentity,
    slot: AtomSlotIdentity,
    word: [bool; 4],
) {
    let mut host = TestHost::default();
    let mut state = start(property, binding, &mut host);
    let mut actual = Vec::new();
    let mut expected = Vec::new();
    let mut actual_language = Vec::new();
    let mut expected_language = Vec::new();
    let mut open_language = Vec::new();
    let mut expected_open = Vec::new();
    for (offset, (position, value)) in WORD_POSITIONS.into_iter().zip(word).enumerate() {
        let input = transition_input(position);
        host.cell = Some(AtomCell::Known(value));
        let (advance, undo) = state.advance_with_breach(input, &mut host).unwrap();
        drop(undo.unwrap());

        let view = advance.successor.unwrap();
        assert_eq!(view.property, property.key());
        assert_eq!(view.binding, binding);
        assert_eq!(view.observed_unknowns, 0);
        assert_eq!(view.reason, None);
        assert_eq!(view.first_possible_witness, view.first_witness);
        for key in [view.first_witness, advance.concrete_breach]
            .into_iter()
            .flatten()
        {
            assert_eq!(key.slot, slot);
        }
        actual.push(View {
            position: view.position,
            offset: view.offset,
            first: view.first_witness.map(|key| key.position),
            mark: advance.concrete_breach.map(|key| key.position),
        });
        actual_language.push(selector.settle_for_qualification(&mut state, position, &mut host));

        let (truth, first) = selector.direct_settlement(&word[..=offset]);
        expected_language.push(truth);
        if matches!(selector, Selector::Future) {
            let open = state.settle_open(EVALUATION_LIMITS, &mut host).unwrap();
            let result = &open.completed[0];
            open_language.push(result.possibilities);
            expected_open.push(if first.is_none() && offset < 2 {
                DiscreteEvaluationPossibilities::Both
            } else {
                truth
            });
            assert_eq!(
                result.decisive_position,
                first.map(|index| WORD_POSITIONS[index])
            );
        }
        expected.push(View {
            position: tl_mltl::CarriedPosition {
                cursor: input.cursor,
                position,
                progressed: input.progressed,
                counted_edge: input.counted_edge,
                active: input.active,
                #[cfg(feature = "infinite-trace")]
                closes_loop: false,
                #[cfg(feature = "infinite-trace")]
                loop_start: None,
                synthetic_false: false,
            },
            offset: offset as u64,
            first: first.map(|index| WORD_POSITIONS[index]),
            mark: selector.current_breach(value).then_some(position),
        });
    }
    let first_rejection = |language: &[DiscreteEvaluationPossibilities]| {
        language
            .iter()
            .position(|result| *result == DiscreteEvaluationPossibilities::False)
    };
    assert_eq!(
        first_rejection(&actual_language),
        first_rejection(&expected_language)
    );
    assert_eq!(actual_language, expected_language, "{word:?}");
    assert_eq!(
        first_rejection(&open_language),
        first_rejection(&expected_open)
    );
    assert_eq!(open_language, expected_open, "{word:?}");
    assert_eq!(actual, expected, "{word:?}");
    assert_bad_streams_detected(actual, &expected);
}

fn assert_bad_streams_detected(mut actual: Vec<View>, expected: &[View]) {
    let first = actual.remove(0);
    assert_ne!(actual, expected, "missing successor");
    actual.insert(0, first);
    actual.push(first);
    assert_ne!(actual, expected, "extra successor");
    actual.pop();
    actual.swap(0, 1);
    assert_ne!(actual, expected, "reordered successors");
}

#[doc = "Trace: FR-114-AC-6"]
#[test]
fn bounded_future_successors_match_independent_open_and_closed_prefixes() {
    check_selector_words(Selector::Future);
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-114-AC-6"]
#[test]
fn safety_successors_match_independent_open_prefixes() {
    check_selector_words(Selector::Safety);
}

fn check_selector_words(selector: Selector) {
    let slots = one_slot();
    let nodes = nodes(selector);
    let graph = atom_graph(
        selector.profile(),
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(114), limits());
    for bits in 0..(1_u8 << WORD_POSITIONS.len()) {
        let word = std::array::from_fn(|index| bits & (1 << index) != 0);
        check_word(
            selector,
            plan.property(),
            ExecutionBindingIdentity::new(u64::from(bits)),
            slots[0].identity(),
            word,
        );
    }
}

#[doc = "Trace: FR-114-AC-5"]
#[test]
fn checked_support_keeps_original_window_keys() {
    let slots = one_slot();
    let nodes = nodes(Selector::Future);
    let graph = atom_graph(
        Selector::Future.profile(),
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(117), limits());
    let property = plan.property();
    let mut host = TestHost::default();
    let mut state = ResidualExecution::new(
        property,
        ExecutionBindingIdentity::new(117),
        execution_stream(property),
        execution_limits(1),
        (),
        ResidualLimits {
            detail: ResidualDetail::OrderedSupport,
            max_evidence_keys: 2,
            ..RETENTION
        },
        &mut host,
    )
    .unwrap();
    for position in WORD_POSITIONS {
        host.cell = Some(AtomCell::Known(false));
        let (_, undo) = state
            .advance_with_breach(transition_input(position), &mut host)
            .unwrap();
        drop(undo.unwrap());
    }
    let (settled, _) = state
        .close(closure_at(9), EVALUATION_LIMITS, &mut host)
        .unwrap();
    let expected = [3, 6].map(|position| AtomCellKey {
        position,
        slot: slots[0].identity(),
    });
    let actual = &settled.completed[0].support;
    assert_eq!(actual, &expected);
    let mut substituted = actual.clone();
    substituted[0].position = 9;
    assert_ne!(substituted, expected, "substituted support key");
    let mut reordered = actual.clone();
    reordered.swap(0, 1);
    assert_ne!(reordered, expected, "reordered support keys");
}

#[cfg(feature = "infinite-trace")]
#[doc = "Trace: FR-114-AC-3"]
#[test]
fn open_safety_retry_replays_only_the_current_visit_breach() {
    let slots = one_slot();
    let nodes = nodes(Selector::Safety);
    let graph = atom_graph(
        Selector::Safety.profile(),
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(115), limits());
    let mut host = TestHost::default();
    let mut state = start(
        plan.property(),
        ExecutionBindingIdentity::new(115),
        &mut host,
    );
    let key = |position| AtomCellKey {
        position,
        slot: slots[0].identity(),
    };
    for (position, cell, mark) in [
        (0, AtomCell::Known(false), Some(key(0))),
        (3, AtomCell::Known(true), None),
        (6, AtomCell::Missing(AtomCellIdentity::new(115)), None),
    ] {
        host.cell = Some(cell);
        let (advance, undo) = state
            .advance_with_breach(transition_input(position), &mut host)
            .unwrap();
        assert_eq!(advance.concrete_breach, mark);
        assert_eq!(advance.successor.unwrap().first_witness, Some(key(0)));
        drop(undo.unwrap());
    }
    let input = transition_input(9);
    host.available = false;
    let (advance, undo) = state.advance_with_breach(input, &mut host).unwrap();
    assert_eq!((advance.successor, advance.concrete_breach), (None, None));
    assert!(undo.is_none());
    host.available = true;
    host.cell = Some(AtomCell::Known(false));
    let (staged, undo) = state.advance_with_breach(input, &mut host).unwrap();
    assert_eq!(staged.concrete_breach, Some(key(9)));
    state.rollback(&mut undo.unwrap()).unwrap();
    assert_eq!(state.execution().carried_position(0).unwrap().position, 6);
    let (retried, undo) = state.advance_with_breach(input, &mut host).unwrap();
    assert_eq!(retried, staged);
    drop(undo.unwrap());
    assert_eq!(
        state
            .settle_open(EVALUATION_LIMITS, &mut host)
            .unwrap()
            .concrete_breach,
        Some(key(0))
    );
}

#[test]
fn unsupported_compound_selector_refuses_before_the_host() {
    let slots = one_slot();
    let nodes = [
        one_atom_nodes()[0],
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(1902),
            kind: DiscreteNodeKind::Not { operand: 0 },
        },
        DiscreteNode {
            occurrence_index: 2,
            subformula: PreparedSubformulaIdentity::new(1903),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 1,
                    end: Some(2),
                },
                operand: 1,
            },
        },
    ];
    let graph = atom_graph(
        Selector::Future.profile(),
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(116), limits());
    let property = plan.property();
    let mut host = TestHost::default();
    let rejected = ResidualExecution::new(
        property,
        ExecutionBindingIdentity::new(116),
        execution_stream(property),
        execution_limits(1),
        (),
        RETENTION,
        &mut host,
    );
    assert!(matches!(rejected, Err(ResidualError::UnsupportedProperty)));
    assert_eq!((host.reads, host.availability_reads, host.polls), (0, 0, 0));
}

#[doc = "Trace: FR-114-AC-2"]
#[test]
fn bounded_open_future_matches_retained_open_prefixes() {
    let slots = one_slot();
    let nodes = nodes(Selector::Future);
    let graph = atom_graph(
        Selector::Future.profile(),
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(118), limits());
    let property = plan.property();
    let known = AtomCell::Known;
    let missing = AtomCell::Missing(AtomCellIdentity::new(50));
    let conflicting = AtomCell::Conflicting(AtomCellIdentity::new(50));
    for word in [
        [known(false); 4],
        [known(false), known(true), known(false), known(false)],
        [known(false), missing, known(true), known(false)],
        [known(false), conflicting, missing, known(false)],
        [missing, known(false), known(false), conflicting],
    ] {
        let mut host = TestHost::default();
        let (mut state, mut retained) =
            start_open_pair(property, execution_stream(property), &mut host);
        assert_eq!(
            state.settle_open(EVALUATION_LIMITS, &mut host),
            Err(ResidualError::MissingAnchor)
        );
        let reads = host.reads;
        assert!(matches!(
            state.advance_with_breach(transition_input(3), &mut host),
            Err(ResidualError::OriginMismatch)
        ));
        assert_eq!(host.reads, reads);
        for (offset, (position, cell)) in WORD_POSITIONS.into_iter().zip(word).enumerate() {
            host.cell = Some(cell);
            let input = transition_input(position);
            drop(state.advance_with_breach(input, &mut host).unwrap().1);
            retained.advance(property, input, &mut host).unwrap();
            assert_bounded_open_matches(property, &state, &retained, EVALUATION_LIMITS, &mut host);
            let unknowns = word[..=offset]
                .iter()
                .filter(|cell| !matches!(cell, AtomCell::Known(_)))
                .count();
            // The full domain counts the two conceptual suffix keys even
            // after the selected anchor's window has ended.
            let minimum = 1 << (unknowns + 2);
            let mut limits = EVALUATION_LIMITS;
            limits.max_completions = minimum;
            assert_bounded_open_matches(property, &state, &retained, limits, &mut host);
            assert_eq!(
                state
                    .settle_open(limits, &mut host)
                    .unwrap()
                    .completed
                    .len(),
                1
            );
            limits.max_completions = minimum - 1;
            assert_eq!(
                state.settle_open(limits, &mut host).unwrap().stopped_at,
                Some((
                    0,
                    0,
                    DiscreteEvaluationStop::Limit(DiscreteEvaluationStopLimit::Completions)
                ))
            );
            assert_bounded_open_matches(property, &state, &retained, limits, &mut host);
        }
    }
}

fn start_open_pair<'plan, 'graph>(
    property: PreparedProperty<'plan, 'graph>,
    stream: ExecutionStream,
    host: &mut TestHost,
) -> (State<'plan, 'graph>, ExecutionState<'plan, 'graph>) {
    let binding = ExecutionBindingIdentity::new(118);
    let state = ResidualExecution::new(
        property,
        binding,
        stream,
        execution_limits(1),
        (),
        ResidualLimits {
            detail: ResidualDetail::OrderedSupport,
            max_evidence_keys: 2,
            ..RETENTION
        },
        host,
    )
    .unwrap();
    let retained =
        ExecutionState::new(property, binding, stream, execution_limits(4), host).unwrap();
    (state, retained)
}

fn assert_bounded_open_matches(
    property: PreparedProperty<'_, '_>,
    state: &State<'_, '_>,
    retained: &ExecutionState<'_, '_>,
    limits: DiscreteEvaluationLimits,
    host: &mut TestHost,
) {
    let before = carry_data(state.execution());
    let reads = (host.reads, host.availability_reads);
    let mut direct =
        tl_mltl::evaluate_at(property, retained, 0, DistanceMode::Position, limits, host).unwrap();
    let last = state.execution().carried_position(0).unwrap().position;
    for result in &mut direct.completed {
        result.support.retain(|key| key.position <= last);
    }
    let carried = state.settle_open(limits, host).unwrap();
    assert_eq!(carried.evaluation, direct);
    assert_eq!(carried.concrete_breach, None);
    assert_eq!((host.reads, host.availability_reads), reads);
    assert_eq!(carry_data(state.execution()), before);
    assert_eq!(state.execution().closure(), None);
}

#[doc = "Trace: FR-114-AC-2"]
#[test]
fn bounded_future_cutoff_stays_open_until_explicit_close_and_reopens_on_rollback() {
    let slots = one_slot();
    let nodes = nodes(Selector::Future);
    let graph = atom_graph(
        Selector::Future.profile(),
        DiscreteExtent::Open { origin: 0 },
        &nodes,
        &slots,
    );
    let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(121), limits());
    let property = plan.property();
    let stream = ExecutionStream {
        cutoff: Some(3),
        ..execution_stream(property)
    };
    let mut host = TestHost::default();
    let (mut state, mut retained) = start_open_pair(property, stream, &mut host);
    host.cell = Some(AtomCell::Known(false));
    for position in [0, 3] {
        let input = transition_input(position);
        drop(state.advance_with_breach(input, &mut host).unwrap().1);
        retained.advance(property, input, &mut host).unwrap();
    }
    let before = carry_data(state.execution());
    let callbacks = host_callbacks(&host);
    let (nonvisit, undo) = state
        .advance_with_breach(transition_input(6), &mut host)
        .unwrap();
    assert_eq!(nonvisit.visit, AdvanceResult::OpenBoundary);
    assert!(nonvisit.successor.is_none());
    assert!(undo.is_none());
    assert_eq!(host_callbacks(&host), callbacks);
    assert_eq!(carry_data(state.execution()), before);
    assert_eq!(
        state.settle_closed(EVALUATION_LIMITS, &mut host),
        Err(ResidualError::StillOpen)
    );
    assert_bounded_open_matches(property, &state, &retained, EVALUATION_LIMITS, &mut host);
    let open = state.settle_open(EVALUATION_LIMITS, &mut host).unwrap();
    assert_eq!(
        open.completed[0].possibilities,
        DiscreteEvaluationPossibilities::Both
    );
    assert_eq!(
        open.completed[0].reason,
        Some(DiscreteEvaluationReason::OpenBoundary)
    );

    let reads = (host.reads, host.availability_reads);
    let (closed, undo) = state
        .close(closure_at(3), EVALUATION_LIMITS, &mut host)
        .unwrap();
    let mut retained_undo = retained.close(property, closure_at(3), &mut host).unwrap();
    assert_eq!(
        closed.evaluation,
        tl_mltl::evaluate_at(
            property,
            &retained,
            0,
            DistanceMode::Position,
            EVALUATION_LIMITS,
            &mut host
        )
        .unwrap()
    );
    assert_eq!(
        closed.completed[0].possibilities,
        DiscreteEvaluationPossibilities::False
    );
    assert_eq!(
        state.settle_open(EVALUATION_LIMITS, &mut host),
        Err(ResidualError::UnsupportedProperty)
    );
    state.rollback(&mut undo.unwrap()).unwrap();
    retained.rollback(&mut retained_undo).unwrap();
    assert_eq!((host.reads, host.availability_reads), reads);
    assert_eq!(carry_data(state.execution()), before);
    assert_eq!(
        state.settle_open(EVALUATION_LIMITS, &mut host).unwrap(),
        open
    );
    assert_bounded_open_matches(property, &state, &retained, EVALUATION_LIMITS, &mut host);
}

#[test]
fn bounded_open_future_refuses_conceptual_position_overflow() {
    let slots = one_slot();
    let nodes = nodes(Selector::Future);
    let origin = u64::MAX - 1;
    let graph = atom_graph(
        Selector::Future.profile(),
        DiscreteExtent::Open { origin },
        &nodes,
        &slots,
    );
    let (plan, _) = prepare_plan(graph, ExecutionRegistryIdentity::new(122), limits());
    let property = plan.property();
    let mut host = TestHost::default();
    let (mut state, mut retained) =
        start_open_pair(property, execution_stream(property), &mut host);
    let input = AdvanceInput {
        position: origin,
        ..transition_input(0)
    };
    drop(state.advance_with_breach(input, &mut host).unwrap().1);
    retained.advance(property, input, &mut host).unwrap();
    let before = carry_data(state.execution());
    let calls = host_callbacks(&host);
    assert_eq!(
        state.settle_open(EVALUATION_LIMITS, &mut host),
        Err(ResidualError::Evaluation(
            tl_mltl::DiscreteEvaluationError::CountOverflow
        ))
    );
    assert_eq!(host_callbacks(&host), calls);
    assert_eq!(carry_data(state.execution()), before);
    assert_eq!(
        tl_mltl::evaluate_at(
            property,
            &retained,
            0,
            DistanceMode::Position,
            EVALUATION_LIMITS,
            &mut host
        ),
        Err(tl_mltl::DiscreteEvaluationError::CountOverflow)
    );
}

fn host_callbacks(host: &TestHost) -> (u64, u64, u64) {
    (host.reads, host.availability_reads, host.polls)
}

#[test]
fn equal_property_and_binding_views_do_not_authorize_foreign_operations() {
    let slots = one_slot();
    let nodes = nodes(Selector::Future);
    let graph = || {
        atom_graph(
            Selector::Future.profile(),
            DiscreteExtent::Open { origin: 0 },
            &nodes,
            &slots,
        )
    };
    let registry = ExecutionRegistryIdentity::new(119);
    let (first, _) = prepare_plan(graph(), registry, limits());
    let (foreign, _) = prepare_plan(graph(), registry, limits());
    let property = first.property();
    let foreign_property = foreign.property();
    let binding = ExecutionBindingIdentity::new(119);
    assert_eq!(property.key(), foreign_property.key());
    let mut host = TestHost::default();
    let mut execution = ExecutionState::new(
        property,
        binding,
        execution_stream(property),
        execution_limits(1),
        &mut host,
    )
    .unwrap();
    let before = carry_data(&execution);
    let callbacks = host_callbacks(&host);
    let input = transition_input(0);
    assert_eq!(
        execution.advance(foreign_property, input, &mut host),
        Err(ExecutionError::PropertyMismatch)
    );
    assert_eq!(host_callbacks(&host), callbacks);
    assert_eq!(carry_data(&execution), before);

    let mut owner = start(property, binding, &mut host);
    let (original, undo) = owner.advance_with_breach(input, &mut host).unwrap();
    let mut undo = undo.unwrap();
    for borrowed in [property, foreign_property] {
        let mut other = start(borrowed, binding, &mut host);
        let (collision, other_undo) = other.advance_with_breach(input, &mut host).unwrap();
        assert_eq!(collision.successor, original.successor);
        let before = carry_data(other.execution());
        let callbacks = host_callbacks(&host);
        assert_eq!(
            other.rollback(&mut undo),
            Err(ExecutionRollbackError::ForeignState)
        );
        assert_eq!(host_callbacks(&host), callbacks);
        assert_eq!(carry_data(other.execution()), before);
        other.rollback(&mut other_undo.unwrap()).unwrap();
    }
    owner.rollback(&mut undo).unwrap();
    assert_eq!(owner.execution().carried_len(), 0);
}
