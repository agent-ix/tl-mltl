use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};

use tl_mltl::discrete::{
    ExecutionHost, ExecutionRegistryIdentity, ExecutionStream, HostStop, PreparationLimits,
    PreparedPlan, StorageReservation, TemporalActivationMode, TemporalBindingContext,
    TemporalClosure, TemporalError, TemporalLimits, TemporalObservation, TemporalProgram,
};
use tl_mltl::AtomCell;
use tl_syntax::formula::discrete::{
    AtomSlotIdentity, DiscreteAtomSlot, DiscreteExtent, DiscreteGraphInput, DiscreteGraphLimits,
    DiscreteInterval, DiscreteNode, DiscreteNodeKind, PreparedFormulaIdentity,
    PreparedSubformulaIdentity, DISCRETE_GRAPH_V1,
};

static FAIL_NEXT_ALLOCATION: AtomicBool = AtomicBool::new(false);

struct FailOneAllocation;

#[global_allocator]
static TEST_ALLOCATOR: FailOneAllocation = FailOneAllocation;

unsafe impl GlobalAlloc for FailOneAllocation {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if FAIL_NEXT_ALLOCATION.swap(false, Ordering::AcqRel) {
            return null_mut();
        }
        // SAFETY: forwarding the allocator contract and layout to the system allocator.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: this pointer was allocated by the forwarded system allocator.
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if FAIL_NEXT_ALLOCATION.swap(false, Ordering::AcqRel) {
            return null_mut();
        }
        // SAFETY: forwarding the allocator contract and original layout to the system allocator.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if FAIL_NEXT_ALLOCATION.swap(false, Ordering::AcqRel) {
            return null_mut();
        }
        // SAFETY: forwarding the allocator contract and layout to the system allocator.
        unsafe { System.alloc_zeroed(layout) }
    }
}

struct Host;

impl ExecutionHost for Host {
    type Payload = ();

    fn poll_cancel(&mut self) -> Result<(), HostStop<Self::Payload>> {
        Ok(())
    }

    fn charge_work(&mut self, _units: u64) -> Result<(), HostStop<Self::Payload>> {
        Ok(())
    }

    fn reserve_storage(
        &mut self,
        bytes: u64,
    ) -> Result<StorageReservation, HostStop<Self::Payload>> {
        Ok(StorageReservation::new(bytes, |_| {}))
    }

    fn position_available(&mut self, _position: u64) -> Result<bool, HostStop<Self::Payload>> {
        Ok(true)
    }

    fn read_atom(
        &mut self,
        _position: u64,
        _slot: AtomSlotIdentity,
    ) -> Result<AtomCell, HostStop<Self::Payload>> {
        Ok(AtomCell::Known(false))
    }
}

#[test]
fn live_advance_reports_allocation_refusal_without_publishing() {
    let nodes = [
        DiscreteNode {
            occurrence_index: 0,
            subformula: PreparedSubformulaIdentity::new(1),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        },
        DiscreteNode {
            occurrence_index: 1,
            subformula: PreparedSubformulaIdentity::new(2),
            kind: DiscreteNodeKind::Future {
                interval: DiscreteInterval {
                    start: 0,
                    end: Some(1),
                },
                operand: 0,
            },
        },
    ];
    let slots = [DiscreteAtomSlot::new(AtomSlotIdentity::new(1))];
    let extent = DiscreteExtent::Open { origin: 0 };
    let graph = DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile: "tl-syntax.mixed-finite/v1",
        extent,
        root: 1,
        prepared_formula: PreparedFormulaIdentity::new(1),
        nodes: &nodes,
        atom_slots: &slots,
    };
    let mut host = Host;
    let plan = PreparedPlan::prepare(
        graph,
        ExecutionRegistryIdentity::new(1),
        PreparationLimits {
            graph: DiscreteGraphLimits {
                max_nodes: 8,
                max_atom_slots: 1,
                max_work: 32,
            },
            max_work: 32,
            max_plan_bytes: 16_384,
        },
        &mut host,
    )
    .expect("valid graph prepares");
    let program = TemporalProgram::compile(plan.property()).expect("temporal formula compiles");
    let context = TemporalBindingContext {
        stream: ExecutionStream {
            extent,
            origin: 0,
            cutoff: None,
            active: true,
        },
        distance: tl_mltl::DistanceMode::Position,
        activation: TemporalActivationMode::Origin,
    };
    let limits = TemporalLimits {
        max_states: 8,
        max_marks: 8,
        max_work: 32,
        max_past_positions: 2,
    };
    let initial = program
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
            limits,
        )
        .expect("initial state publishes before failure injection");
    assert_eq!(initial.len(), 1);

    FAIL_NEXT_ALLOCATION.store(true, Ordering::Release);
    let refused = program.advance(
        &initial[0].state,
        TemporalObservation {
            position: 1,
            progressed: true,
            counted_edge: true,
            active: false,
            closure: TemporalClosure::Open,
            atoms: &[AtomCell::Known(false)],
        },
        limits,
    );
    assert_eq!(refused, Err(TemporalError::Allocation));
    assert!(!FAIL_NEXT_ALLOCATION.load(Ordering::Acquire));
    assert_eq!(
        program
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
                limits,
            )
            .expect("input state remains reusable after allocation refusal"),
        program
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
                limits,
            )
            .expect("repeated call publishes deterministically")
    );
}
