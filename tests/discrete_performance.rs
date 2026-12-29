//! FR-044-AC-10: reproducible phase measurements for prepared word execution.

use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use tl_mltl::{
    AdvanceInput, AtomCell, AtomCellIdentity, DiscreteEvaluationLimits, DistanceMode,
    ExecutionBindingIdentity, ExecutionHost, ExecutionLimits, ExecutionRegistryIdentity,
    ExecutionState, ExecutionStream, HostStop, PreparationLimits, PreparedPlan, StorageReservation,
};
use tl_syntax::formula::discrete::{
    AtomSlotIdentity, DiscreteAtomSlot, DiscreteExtent, DiscreteGraphInput, DiscreteGraphLimits,
    DiscreteNode, DiscreteNodeKind, PreparedFormulaIdentity, PreparedSubformulaIdentity,
    DISCRETE_GRAPH_V1,
};

#[derive(Default)]
struct PerfHost {
    cells: Vec<Vec<AtomCell>>,
    reads: u64,
    polls: u64,
    charged: u64,
    current_storage: Arc<AtomicU64>,
    peak_storage: Arc<AtomicU64>,
}

impl ExecutionHost for PerfHost {
    type Payload = ();

    fn poll_cancel(&mut self) -> Result<(), HostStop<Self::Payload>> {
        self.polls += 1;
        Ok(())
    }

    fn charge_work(&mut self, units: u64) -> Result<(), HostStop<Self::Payload>> {
        self.charged = self.charged.saturating_add(units);
        Ok(())
    }

    fn reserve_storage(
        &mut self,
        bytes: u64,
    ) -> Result<StorageReservation, HostStop<Self::Payload>> {
        let current = self.current_storage.fetch_add(bytes, Ordering::Relaxed) + bytes;
        self.peak_storage.fetch_max(current, Ordering::Relaxed);
        let current_storage = Arc::clone(&self.current_storage);
        Ok(StorageReservation::new(bytes, move |released| {
            current_storage.fetch_sub(released, Ordering::Relaxed);
        }))
    }

    fn position_available(&mut self, position: u64) -> Result<bool, HostStop<Self::Payload>> {
        Ok(usize::try_from(position)
            .ok()
            .is_some_and(|position| position < self.cells.len()))
    }

    fn read_atom(
        &mut self,
        position: u64,
        slot: AtomSlotIdentity,
    ) -> Result<AtomCell, HostStop<Self::Payload>> {
        self.reads += 1;
        usize::try_from(position)
            .ok()
            .and_then(|position| self.cells.get(position))
            .and_then(|row| {
                usize::try_from(slot.value())
                    .ok()
                    .and_then(|slot| row.get(slot))
            })
            .copied()
            .ok_or(HostStop::ReadFailure(()))
    }
}

struct Measurement {
    cold_prepare: Duration,
    observe: Duration,
    warm_median: Duration,
    charged_work: u64,
    polls: u64,
    atom_reads: u64,
    peak_storage: u64,
    completed_anchors: usize,
    completion_evaluations: u64,
}

fn measure(
    word_len: usize,
    dag_nodes: usize,
    repeated_atoms: usize,
    ambiguous_cells: usize,
    anchor_count: usize,
) -> Measurement {
    assert!(word_len > 0 && dag_nodes > 0 && repeated_atoms > 0 && anchor_count > 0);
    let slot = AtomSlotIdentity::new(0);
    let slots = [DiscreteAtomSlot::new(slot)];
    let mut nodes = Vec::with_capacity(dag_nodes + repeated_atoms * 2);
    nodes.push(DiscreteNode {
        occurrence_index: 0,
        subformula: PreparedSubformulaIdentity::new(10),
        kind: DiscreteNodeKind::Atom { slot: 0 },
    });
    let mut root = 0_u64;
    for index in 1..repeated_atoms {
        let atom = u64::try_from(nodes.len()).expect("small graph");
        nodes.push(DiscreteNode {
            occurrence_index: atom,
            subformula: PreparedSubformulaIdentity::new(10),
            kind: DiscreteNodeKind::Atom { slot: 0 },
        });
        let joined = u64::try_from(nodes.len()).expect("small graph");
        nodes.push(DiscreteNode {
            occurrence_index: joined,
            subformula: PreparedSubformulaIdentity::new(
                100 + u64::try_from(index).expect("small repetition count"),
            ),
            kind: DiscreteNodeKind::And {
                left: root,
                right: atom,
            },
        });
        root = joined;
    }
    for index in 0..dag_nodes {
        let occurrence = u64::try_from(nodes.len()).expect("small graph");
        nodes.push(DiscreteNode {
            occurrence_index: occurrence,
            subformula: PreparedSubformulaIdentity::new(
                10_000 + u64::try_from(index).expect("small DAG"),
            ),
            kind: DiscreteNodeKind::Not { operand: root },
        });
        root = occurrence;
    }
    let last = u64::try_from(word_len - 1).expect("small word");
    let graph = DiscreteGraphInput {
        edition: DISCRETE_GRAPH_V1,
        profile: "mltl.closed-trace/v1",
        extent: DiscreteExtent::Closed { last },
        root,
        prepared_formula: PreparedFormulaIdentity::new(1),
        nodes: &nodes,
        atom_slots: &slots,
    };
    let mut host = PerfHost {
        cells: (0..word_len)
            .map(|position| {
                vec![if position < ambiguous_cells {
                    AtomCell::Missing(AtomCellIdentity::new(
                        u64::try_from(position).expect("small word") + 1,
                    ))
                } else {
                    AtomCell::Known(true)
                }]
            })
            .collect(),
        ..PerfHost::default()
    };
    let cold_start = Instant::now();
    let plan = PreparedPlan::prepare(
        graph,
        ExecutionRegistryIdentity::new(1),
        PreparationLimits {
            graph: DiscreteGraphLimits {
                max_nodes: u64::MAX,
                max_atom_slots: 1,
                max_work: u64::MAX,
            },
            max_work: u64::MAX,
            max_plan_bytes: u64::MAX,
        },
        &mut host,
    )
    .expect("benchmark graph prepares");
    let cold_prepare = cold_start.elapsed();
    let property = plan.property();
    let observe_start = Instant::now();
    let mut state = ExecutionState::new(
        property,
        ExecutionBindingIdentity::new(1),
        ExecutionStream {
            extent: DiscreteExtent::Closed { last },
            origin: 0,
            cutoff: None,
            active: true,
        },
        ExecutionLimits {
            max_carried_positions: u64::try_from(word_len).expect("small word"),
            max_storage_bytes: u64::MAX,
        },
        &mut host,
    )
    .expect("benchmark word allocates");
    for position in 0..word_len {
        let position = u64::try_from(position).expect("small word position");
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
            .expect("benchmark position advances");
    }
    let observe = observe_start.elapsed();
    let anchor_count = anchor_count.min(word_len);
    let anchors = (0..anchor_count)
        .map(|index| u64::try_from((index * word_len) / anchor_count).expect("small anchor"))
        .collect::<Vec<_>>();
    let first_anchor = anchors[0];
    let last_anchor = *anchors.last().expect("anchors are nonempty");
    let unknown_cells = (first_anchor..=last_anchor)
        .filter(|position| {
            usize::try_from(*position).is_ok_and(|position| position < ambiguous_cells)
        })
        .count();
    let completion_sets = 1_u64
        .checked_shl(u32::try_from(unknown_cells).expect("small ambiguity count"))
        .expect("small ambiguity count fits");
    let completion_evaluations = completion_sets
        .checked_mul(u64::try_from(anchors.len()).expect("small anchor count"))
        .expect("small completion count");
    let limits = DiscreteEvaluationLimits {
        max_diagnostic_polls: u64::MAX,
        max_work: u64::MAX,
        max_completions: u64::MAX,
        max_scratch_bytes: u64::MAX,
    };
    let mut samples = Vec::with_capacity(9);
    let mut reference = None;
    for _ in 0..9 {
        let start = Instant::now();
        let result = tl_mltl::evaluate_all(
            property,
            &state,
            &anchors,
            DistanceMode::Position,
            limits,
            &mut host,
        )
        .expect("benchmark anchors evaluate");
        samples.push(start.elapsed());
        assert!(result.stopped_at.is_none());
        if let Some(reference) = &reference {
            assert_eq!(&result, reference, "warm repetitions preserve exact output");
        } else {
            reference = Some(result);
        }
    }
    samples.sort_unstable();
    Measurement {
        cold_prepare,
        observe,
        warm_median: samples[samples.len() / 2],
        charged_work: host.charged,
        polls: host.polls,
        atom_reads: host.reads,
        peak_storage: host.peak_storage.load(Ordering::Relaxed),
        completed_anchors: reference.map_or(0, |result| result.completed.len()),
        completion_evaluations,
    }
}

/// Run with `cargo test --release --test discrete_performance -- --ignored --nocapture`.
// Trace: FR-044-AC-10
#[test]
#[ignore = "manual performance evidence; run in release mode"]
fn prepared_execution_phase_scaling() {
    let cases = [
        ("baseline", 64, 8, 1, 0, 1),
        ("word-512", 512, 8, 1, 0, 1),
        ("dag-64", 64, 64, 1, 0, 1),
        ("repeated-32", 64, 8, 32, 0, 1),
        ("ambiguous-4", 64, 8, 1, 4, 1),
        ("anchors-32", 64, 8, 1, 0, 32),
    ];
    eprintln!("case,word,dag,repeated,ambiguous,anchors,cold_us,observe_us,warm_median_us,work,polls,atom_reads,peak_bytes,completed,completion_evaluations");
    for (name, word, dag, repeated, ambiguous, anchors) in cases {
        let measured = measure(word, dag, repeated, ambiguous, anchors);
        eprintln!(
            "{name},{word},{dag},{repeated},{ambiguous},{anchors},{},{},{},{},{},{},{},{},{}",
            measured.cold_prepare.as_micros(),
            measured.observe.as_micros(),
            measured.warm_median.as_micros(),
            measured.charged_work,
            measured.polls,
            measured.atom_reads,
            measured.peak_storage,
            measured.completed_anchors,
            measured.completion_evaluations,
        );
    }
}
