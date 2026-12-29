use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

use tl_mltl::{
    AdvanceInput, AdvanceResult, AtomCell, AtomCellIdentity, ExecutionBindingIdentity,
    ExecutionError, ExecutionHost, ExecutionLimits, ExecutionRegistryIdentity, ExecutionState,
    ExecutionStream, HostStop, PlanPreparationError, PreparationError, PreparationLimits,
    PreparedPlan, StorageReservation,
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

struct TestHost {
    value: bool,
    cell: Option<AtomCell>,
    cells: Vec<(AtomSlotIdentity, AtomCell)>,
    available: bool,
    reads: u64,
    charged: u64,
    reserved: Arc<AtomicU64>,
    fail_read: Option<HostStop<u32>>,
    stop_cancel: Option<HostStop<u32>>,
    stop_charge: Option<HostStop<u32>>,
    stop_reserve: Option<HostStop<u32>>,
    reserve_short: Option<u64>,
}

impl Default for TestHost {
    fn default() -> Self {
        Self {
            value: false,
            cell: None,
            cells: Vec::new(),
            available: true,
            reads: 0,
            charged: 0,
            reserved: Arc::new(AtomicU64::new(0)),
            fail_read: None,
            stop_cancel: None,
            stop_charge: None,
            stop_reserve: None,
            reserve_short: None,
        }
    }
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

    fn reserve_storage(
        &mut self,
        bytes: u64,
    ) -> Result<StorageReservation, HostStop<Self::Payload>> {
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
            .cells
            .iter()
            .find_map(|(cell_slot, cell)| (*cell_slot == slot).then_some(*cell))
            .or(self.cell)
            .unwrap_or(AtomCell::Known(self.value)))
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

// Trace: FR-043-AC-2, FR-043-AC-4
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

// Trace: FR-043-AC-7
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
// Trace: FR-043-AC-9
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
    let mut host = TestHost::default();
    assert!(matches!(
        PreparedPlan::prepare(graph, ExecutionRegistryIdentity::new(8), small, &mut host),
        Err(PlanPreparationError::Invalid(PreparationError::ScratchLimitExceeded { bytes, limit: 1 })) if bytes > 1
    ));
}

// Trace: FR-043-AC-1, FR-043-AC-2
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

// Trace: FR-043-AC-1, FR-043-AC-5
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

// Trace: FR-043-AC-6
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
