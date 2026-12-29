use tl_mltl::{
    AdvanceInput, AdvanceResult, AtomCell, ExecutionBindingIdentity, ExecutionError, ExecutionHost,
    ExecutionLimits, ExecutionRegistryIdentity, ExecutionState, HostStop, PreparationError,
    PreparationLimits, PreparedPlan,
};
use tl_syntax::formula::discrete::{
    AtomSlotIdentity, DiscreteAtomSlot, DiscreteExtent, DiscreteGraphInput, DiscreteGraphLimits,
    DiscreteInterval, DiscreteNode, DiscreteNodeKind, PreparedFormulaIdentity,
    PreparedSubformulaIdentity, DISCRETE_GRAPH_V1,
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

#[derive(Default)]
struct TestHost {
    value: bool,
    reads: u64,
    charged: u64,
    reserved: u64,
    fail_read: Option<HostStop<u32>>,
    stop_cancel: Option<HostStop<u32>>,
    stop_charge: Option<HostStop<u32>>,
}

impl ExecutionHost for TestHost {
    type Payload = u32;

    fn poll_cancel(&mut self) -> Result<(), HostStop<Self::Payload>> {
        self.stop_cancel.take().map_or(Ok(()), Err)
    }

    fn charge_work(&mut self, units: u64) -> Result<(), HostStop<Self::Payload>> {
        self.charged += units;
        self.stop_charge.take().map_or(Ok(()), Err)
    }

    fn reserve_storage(&mut self, bytes: u64) -> Result<(), HostStop<Self::Payload>> {
        self.reserved += bytes;
        Ok(())
    }

    fn release_storage(&mut self, bytes: u64) {
        self.reserved -= bytes;
    }

    fn read_atom(
        &mut self,
        _position: u64,
        _slot: AtomSlotIdentity,
    ) -> Result<AtomCell, HostStop<Self::Payload>> {
        self.reads += 1;
        if let Some(stop) = self.fail_read.take() {
            return Err(stop);
        }
        Ok(AtomCell::Known(self.value))
    }
}

fn execution_limits(max_carried_positions: u64) -> ExecutionLimits {
    ExecutionLimits {
        max_carried_positions,
        max_storage_bytes: 16_384,
    }
}

// Trace: FR-043-AC-1, FR-043-AC-2, FR-043-AC-7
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
    let first = PreparedPlan::prepare(graph, ExecutionRegistryIdentity::new(1), limits())
        .expect("first registry prepares graph");
    let second = PreparedPlan::prepare(graph, ExecutionRegistryIdentity::new(2), limits())
        .expect("second registry prepares graph");

    assert_eq!(first.property().subformula(0), Some(nodes[0].subformula));
    assert_ne!(first.property().key(), second.property().key());
    assert_eq!(first.summary().occurrence_count, 1);
    assert_eq!(first.summary().atom_read_count, 1);
    assert_eq!(first.atom_read_order(), &[0]);
}

// Trace: FR-043-AC-2, FR-043-AC-4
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
    let plan = PreparedPlan::prepare(graph, ExecutionRegistryIdentity::new(7), limits())
        .expect("repeated occurrence graph prepares");
    let property = plan.property();
    assert_eq!(plan.summary().occurrence_count, 2);
    assert_eq!(plan.summary().atom_read_count, 1);
    assert_eq!(property.subformula(0), Some(nodes[0].subformula));
    assert_eq!(property.subformula(1), Some(nodes[1].subformula));

    let mut host = TestHost::default();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(40),
        execution_limits(1),
        &mut host,
    )
    .expect("binding state allocates");
    state
        .advance(
            property,
            AdvanceInput {
                position: 0,
                progressed: true,
                counted_edge: true,
                closes_loop: false,
            },
            &mut host,
        )
        .expect("one slot read advances both occurrences");
    assert_eq!(host.reads, 1);
}

// Trace: FR-043-AC-3, FR-043-AC-4, FR-043-AC-7, FR-043-AC-8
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
    let plan = PreparedPlan::prepare(graph, ExecutionRegistryIdentity::new(3), limits())
        .expect("graph prepares");
    let property = plan.property();
    let mut host_a = TestHost {
        value: true,
        ..TestHost::default()
    };
    let mut host_b = TestHost {
        value: false,
        ..TestHost::default()
    };
    let mut state_a = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(11),
        execution_limits(2),
        &mut host_a,
    )
    .expect("first state allocates bounded carry");
    let mut state_b = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(12),
        execution_limits(2),
        &mut host_b,
    )
    .expect("second state allocates separate carry");

    for position in 0..5 {
        let input = AdvanceInput {
            position,
            progressed: position != 2,
            counted_edge: position != 0,
            closes_loop: false,
        };
        assert_eq!(
            state_a
                .advance(property, input, &mut host_a)
                .expect("first stream advances"),
            AdvanceResult::Observed
        );
        assert_eq!(
            state_b
                .advance(property, input, &mut host_b)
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
    assert_eq!(host_a.reads, 5);
    assert_eq!(host_b.reads, 5);
}

// Trace: FR-043-AC-5, FR-043-AC-6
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
    let plan = PreparedPlan::prepare(graph, ExecutionRegistryIdentity::new(4), limits())
        .expect("graph prepares");
    let property = plan.property();
    let mut host = TestHost::default();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(20),
        execution_limits(1),
        &mut host,
    )
    .expect("state allocates");
    assert_eq!(
        state
            .advance(
                property,
                AdvanceInput {
                    position: 1,
                    progressed: false,
                    counted_edge: false,
                    closes_loop: false,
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
        execution_limits(1),
        &mut host,
    )
    .expect("second state allocates");
    host.fail_read = Some(HostStop::Unavailable(73));
    let result = stopped.advance(
        property,
        AdvanceInput {
            position: 0,
            progressed: true,
            counted_edge: true,
            closes_loop: false,
        },
        &mut host,
    );
    assert_eq!(result, Err(ExecutionError::Host(HostStop::Unavailable(73))));
    assert_eq!(stopped.usage().positions, 0);
    assert_eq!(stopped.carried_len(), 0);
}

// Trace: FR-043-AC-5, FR-043-AC-8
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
    let plan = PreparedPlan::prepare(graph, ExecutionRegistryIdentity::new(5), limits())
        .expect("past graph prepares");
    assert_eq!(plan.summary().past_reach, tl_mltl::TemporalReach::Finite(2));
    let mut host = TestHost::default();
    assert_eq!(
        ExecutionState::new(
            plan.property(),
            ExecutionBindingIdentity::new(30),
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

// Trace: FR-043-AC-5, FR-043-AC-8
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
    let plan = PreparedPlan::prepare(graph, ExecutionRegistryIdentity::new(6), limits())
        .expect("unbounded-past graph prepares");
    let mut host = TestHost::default();
    assert_eq!(
        ExecutionState::new(
            plan.property(),
            ExecutionBindingIdentity::new(31),
            execution_limits(8),
            &mut host,
        )
        .err(),
        Some(ExecutionError::UnboundedPastReach)
    );
}

// Trace: FR-043-AC-1, FR-043-AC-5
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
    assert!(matches!(
        PreparedPlan::prepare(graph, ExecutionRegistryIdentity::new(8), small),
        Err(PreparationError::ScratchLimitExceeded { bytes, limit: 1 }) if bytes > 1
    ));
}

// Trace: FR-043-AC-5, FR-043-AC-6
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
    let plan = PreparedPlan::prepare(graph, ExecutionRegistryIdentity::new(9), limits())
        .expect("graph prepares");
    let property = plan.property();
    let mut host = TestHost {
        stop_cancel: Some(HostStop::Cancelled(81)),
        ..TestHost::default()
    };
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(44),
        execution_limits(1),
        &mut host,
    )
    .expect("state allocates");
    let input = AdvanceInput {
        position: 4,
        progressed: false,
        counted_edge: false,
        closes_loop: false,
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
        state.advance(
            property,
            AdvanceInput {
                position: 3,
                ..input
            },
            &mut host
        ),
        Err(ExecutionError::PositionOrder)
    );
}
