use std::collections::BTreeSet;

use tl_mltl::{
    evaluate_past, map_past_to_c2po, ClockBinding, MappingSourceIdentity, MappingSourceState,
    PastEvaluationLimits, PastEvaluationRelationInput, PastMappingError, PositionHistoryDocument,
    PositionObservation, TargetOriginContract,
};
use tl_syntax::{
    Formula, Interval, Node, NodeId, NodeKind, OwnedSignalDeclaration, PastOperatorKind,
    PropositionBinding, PropositionId, SemanticProfile, SignalCatalogDocument, SignalDomain,
    SignalId,
};

fn source() -> MappingSourceIdentity {
    MappingSourceIdentity {
        revision: "source".to_owned(),
        state: MappingSourceState::Clean,
    }
}

fn catalog() -> SignalCatalogDocument {
    SignalCatalogDocument::new(
        vec![
            OwnedSignalDeclaration::new(SignalId(1), "p".to_owned(), SignalDomain::Boolean),
            OwnedSignalDeclaration::new(SignalId(2), "q".to_owned(), SignalDomain::Boolean),
        ],
        vec![
            PropositionBinding::new(PropositionId(0), SignalId(1)),
            PropositionBinding::new(PropositionId(1), SignalId(2)),
        ],
    )
    .unwrap()
}

fn contract(operators: &[PastOperatorKind]) -> TargetOriginContract {
    let mut origin = TargetOriginContract::reviewed_r2u2_4_2();
    origin.admitted_operators = operators.iter().copied().collect::<BTreeSet<_>>();
    origin
}

fn render(
    nodes: &[Node],
    origin: &TargetOriginContract,
) -> Result<tl_mltl::PastMappingManifest, PastMappingError> {
    let formula = Formula::new(
        SemanticProfile::OriginCompleteHistoryV1,
        NodeId(u32::try_from(nodes.len() - 1).unwrap()),
        nodes,
    )
    .unwrap();
    map_past_to_c2po(
        formula,
        "past",
        b"formula-v2",
        source(),
        &catalog(),
        origin,
        100,
    )
}

fn p() -> Node {
    Node::new(NodeKind::Proposition {
        proposition: PropositionId(0),
    })
}
fn q() -> Node {
    Node::new(NodeKind::Proposition {
        proposition: PropositionId(1),
    })
}
fn interval(a: u32, b: u32) -> Interval {
    Interval::new(a, b).unwrap()
}

#[doc = "Trace: TC-160, TC-165, FR-038-AC-1, FR-039-AC-1"]
#[test]
fn admitted_once_historically_and_previous_render_exact_past_forms() {
    let origin = contract(&[
        PastOperatorKind::Once,
        PastOperatorKind::Historically,
        PastOperatorKind::StrongPrevious,
    ]);
    let once = render(
        &[
            p(),
            Node::new(NodeKind::Once {
                interval: interval(0, 1),
                operand: NodeId(0),
            }),
        ],
        &origin,
    )
    .unwrap();
    assert_eq!(once.expression, "O[0,1](p)");
    assert_eq!(once.clock, "event_position");
    assert_eq!(once.profile, "mltl.origin-complete-history/v1");
    let historically = render(
        &[
            p(),
            Node::new(NodeKind::Historically {
                interval: interval(0, 0),
                operand: NodeId(0),
            }),
        ],
        &origin,
    )
    .unwrap();
    assert_eq!(historically.expression, "p");
    let previous = render(
        &[
            p(),
            Node::new(NodeKind::StrongPrevious { operand: NodeId(0) }),
        ],
        &origin,
    )
    .unwrap();
    assert_eq!(previous.expression, "O[1,1](p)");
}

#[doc = "Trace: TC-160, TC-161, TC-166, FR-038-AC-1, FR-039-AC-1"]
#[test]
fn since_and_triggered_zero_windows_lower_without_target_past_operators() {
    let origin = contract(&[PastOperatorKind::Since, PastOperatorKind::Triggered]);
    let since = render(
        &[
            p(),
            q(),
            Node::new(NodeKind::Since {
                interval: interval(0, 0),
                left: NodeId(0),
                right: NodeId(1),
            }),
        ],
        &origin,
    )
    .unwrap();
    assert_eq!(since.expression, "q");
    let trigger = render(
        &[
            p(),
            q(),
            Node::new(NodeKind::Triggered {
                interval: interval(0, 0),
                left: NodeId(0),
                right: NodeId(1),
            }),
        ],
        &origin,
    )
    .unwrap();
    assert_eq!(trigger.expression, "(!(!q))");
}

#[doc = "Trace: TC-161, TC-093, FR-038-AC-1, FR-010-AC-4"]
#[test]
fn zero_window_lowerings_preserve_source_verdicts_at_origin() {
    let interval = interval(0, 0);
    let historically_nodes = [
        p(),
        Node::new(NodeKind::Historically {
            interval,
            operand: NodeId(0),
        }),
    ];
    let since_nodes = [
        p(),
        q(),
        Node::new(NodeKind::Since {
            interval,
            left: NodeId(0),
            right: NodeId(1),
        }),
    ];
    let triggered_nodes = [
        p(),
        q(),
        Node::new(NodeKind::Triggered {
            interval,
            left: NodeId(0),
            right: NodeId(1),
        }),
    ];
    let dual_nodes = [
        p(),
        q(),
        Node::new(NodeKind::Not { operand: NodeId(0) }),
        Node::new(NodeKind::Not { operand: NodeId(1) }),
        Node::new(NodeKind::Since {
            interval,
            left: NodeId(2),
            right: NodeId(3),
        }),
        Node::new(NodeKind::Not { operand: NodeId(4) }),
    ];
    let triggered = Formula::new(
        SemanticProfile::OriginCompleteHistoryV1,
        NodeId(2),
        &triggered_nodes,
    )
    .unwrap();
    let historically = Formula::new(
        SemanticProfile::OriginCompleteHistoryV1,
        NodeId(1),
        &historically_nodes,
    )
    .unwrap();
    let since = Formula::new(
        SemanticProfile::OriginCompleteHistoryV1,
        NodeId(2),
        &since_nodes,
    )
    .unwrap();
    let dual = Formula::new(
        SemanticProfile::OriginCompleteHistoryV1,
        NodeId(5),
        &dual_nodes,
    )
    .unwrap();
    // Under Miri the 64 observation patterns are sampled (every 9th, so 0..=63
    // still spans all three positions' bits); the native run covers all 64.
    let pattern_step = if cfg!(miri) { 9 } else { 1 };
    for pattern in (0..64_u8).step_by(pattern_step) {
        let observations = (0..3_u64)
            .map(|position| {
                let propositions = [PropositionId(0), PropositionId(1)]
                    .into_iter()
                    .filter(|proposition| {
                        let bit = position * 2 + u64::from(proposition.0);
                        u64::from(pattern) & (1 << bit) != 0
                    })
                    .collect();
                PositionObservation::new(position, propositions, None)
            })
            .collect();
        let history = PositionHistoryDocument::new(
            "triggered-dual",
            1,
            0,
            2,
            Some(ClockBinding::EventPosition),
            observations,
        )
        .unwrap();
        for position in 0..3 {
            let verdict = |formula, id| {
                evaluate_past(
                    formula,
                    id,
                    &history,
                    position,
                    "triggered-dual",
                    1,
                    PastEvaluationRelationInput::Original,
                    PastEvaluationLimits::default(),
                )
                .unwrap()
                .verdict
            };
            assert_eq!(
                verdict(triggered, "triggered"),
                verdict(dual, "dual"),
                "pattern {pattern}, position {position}"
            );
            let p_at_position = u64::from(pattern) & (1 << (position * 2)) != 0;
            let q_at_position = u64::from(pattern) & (1 << (position * 2 + 1)) != 0;
            assert_eq!(verdict(historically, "historically"), p_at_position);
            assert_eq!(verdict(since, "since"), q_at_position);
            assert_eq!(verdict(triggered, "triggered"), q_at_position);
        }
    }
}

#[doc = "Trace: TC-166, TC-167, FR-039-AC-1, FR-039-AC-2"]
#[test]
fn target_4_2_origin_mismatch_intervals_refuse_without_artifact() {
    let origin = contract(&[
        PastOperatorKind::Once,
        PastOperatorKind::Historically,
        PastOperatorKind::Since,
        PastOperatorKind::Triggered,
    ]);
    for (kind, operator, bounds) in [
        (
            NodeKind::Once {
                interval: interval(2, 2),
                operand: NodeId(0),
            },
            PastOperatorKind::Once,
            interval(2, 2),
        ),
        (
            NodeKind::Historically {
                interval: interval(2, 2),
                operand: NodeId(0),
            },
            PastOperatorKind::Historically,
            interval(2, 2),
        ),
        (
            NodeKind::Since {
                interval: interval(0, 2),
                left: NodeId(0),
                right: NodeId(1),
            },
            PastOperatorKind::Since,
            interval(0, 2),
        ),
        (
            NodeKind::Triggered {
                interval: interval(1, 1),
                left: NodeId(0),
                right: NodeId(1),
            },
            PastOperatorKind::Triggered,
            interval(1, 1),
        ),
    ] {
        let nodes = [p(), q(), Node::new(kind)];
        assert_eq!(
            render(&nodes, &origin),
            Err(PastMappingError::TargetOriginIntervalMismatch {
                operator,
                interval: bounds
            })
        );
    }
}

#[doc = "Trace: TC-162, TC-167, FR-038-AC-2, FR-039-AC-2"]
#[test]
fn absent_or_operator_incomplete_origin_evidence_refuses_without_artifact() {
    let nodes = [
        p(),
        Node::new(NodeKind::StrongPrevious { operand: NodeId(0) }),
    ];
    assert_eq!(
        render(&nodes, &contract(&[])),
        Err(PastMappingError::TargetOriginUnverified(
            PastOperatorKind::StrongPrevious
        ))
    );
}

#[doc = "Trace: TC-162, TC-167, FR-038-AC-2, FR-039-AC-2"]
#[test]
fn each_target_origin_identity_field_is_required() {
    let nodes = [p()];
    let corruptions: [fn(&mut TargetOriginContract); 2] = [
        |origin: &mut TargetOriginContract| origin.target.name.clear(),
        |origin: &mut TargetOriginContract| origin.target.version.clear(),
    ];
    for corrupt in corruptions {
        let mut invalid = contract(&[]);
        corrupt(&mut invalid);
        assert_eq!(
            render(&nodes, &invalid),
            Err(PastMappingError::MissingOriginEvidence)
        );
    }
}

#[doc = "Trace: TC-166, TC-167, FR-039-AC-1, FR-039-AC-2"]
#[test]
fn well_formed_but_unreviewed_target_substitutions_refuse_before_output() {
    let nodes = [
        p(),
        Node::new(NodeKind::Once {
            interval: interval(0, 1),
            operand: NodeId(0),
        }),
    ];
    let substitutions: [fn(&mut TargetOriginContract); 2] = [
        |origin| origin.target.name = "another C2PO".to_owned(),
        |origin| origin.target.version = "C2PO v4.2.0".to_owned(),
    ];
    for substitute in substitutions {
        let mut origin = contract(&[PastOperatorKind::Once]);
        substitute(&mut origin);
        assert_eq!(
            render(&nodes, &origin),
            Err(PastMappingError::TargetOriginMismatch)
        );
    }
}

#[doc = "Trace: TC-166, FR-039-AC-1"]
#[test]
fn reviewed_target_admits_only_measured_origin_interval_cells() {
    let origin = contract(&[
        PastOperatorKind::Once,
        PastOperatorKind::Historically,
        PastOperatorKind::Since,
        PastOperatorKind::Triggered,
    ]);
    for (kind, interval, admitted) in [
        (0, interval(0, 0), true),
        (0, interval(0, 1), true),
        (0, interval(1, 1), false),
        (0, interval(2, 2), false),
        (1, interval(0, 0), true),
        (1, interval(0, 1), false),
        (1, interval(2, 2), false),
        (2, interval(0, 1), false),
        (2, interval(0, 2), false),
        (3, interval(0, 0), true),
        (3, interval(0, 1), false),
        (3, interval(1, 1), false),
    ] {
        let (operator, node) = match kind {
            0 => (
                PastOperatorKind::Once,
                NodeKind::Once {
                    interval,
                    operand: NodeId(0),
                },
            ),
            1 => (
                PastOperatorKind::Historically,
                NodeKind::Historically {
                    interval,
                    operand: NodeId(0),
                },
            ),
            2 => (
                PastOperatorKind::Since,
                NodeKind::Since {
                    interval,
                    left: NodeId(0),
                    right: NodeId(1),
                },
            ),
            _ => (
                PastOperatorKind::Triggered,
                NodeKind::Triggered {
                    interval,
                    left: NodeId(0),
                    right: NodeId(1),
                },
            ),
        };
        let result = render(&[p(), q(), Node::new(node)], &origin);
        if admitted {
            assert!(result.is_ok(), "{operator:?} {interval:?}: {result:?}");
        } else {
            assert_eq!(
                result,
                Err(PastMappingError::TargetOriginIntervalMismatch { operator, interval })
            );
        }
    }
}

#[doc = "Trace: TC-166, TC-167, FR-039-AC-1, FR-039-AC-2"]
#[test]
fn only_reviewed_homogeneous_temporal_nesting_is_exported() {
    let origin = contract(&[
        PastOperatorKind::Once,
        PastOperatorKind::Historically,
        PastOperatorKind::StrongPrevious,
    ]);
    let once_chain = [
        p(),
        Node::new(NodeKind::Once {
            interval: interval(0, 1),
            operand: NodeId(0),
        }),
        Node::new(NodeKind::Once {
            interval: interval(0, 1),
            operand: NodeId(1),
        }),
        Node::new(NodeKind::Once {
            interval: interval(0, 1),
            operand: NodeId(2),
        }),
    ];
    assert!(render(&once_chain, &origin).is_ok());
    let mut too_deep = once_chain.to_vec();
    too_deep.push(Node::new(NodeKind::Once {
        interval: interval(0, 1),
        operand: NodeId(3),
    }));
    assert_eq!(
        render(&too_deep, &origin),
        Err(PastMappingError::TargetOriginShapeUnverified(NodeId(4)))
    );
    let previous_chain = [
        p(),
        Node::new(NodeKind::StrongPrevious { operand: NodeId(0) }),
        Node::new(NodeKind::StrongPrevious { operand: NodeId(1) }),
    ];
    assert!(render(&previous_chain, &origin).is_ok());
    let mut too_deep_previous = previous_chain.to_vec();
    too_deep_previous.push(Node::new(NodeKind::StrongPrevious { operand: NodeId(2) }));
    assert_eq!(
        render(&too_deep_previous, &origin),
        Err(PastMappingError::TargetOriginShapeUnverified(NodeId(3)))
    );
    let mixed_chain = [
        p(),
        Node::new(NodeKind::Historically {
            interval: interval(0, 0),
            operand: NodeId(0),
        }),
        Node::new(NodeKind::Once {
            interval: interval(0, 1),
            operand: NodeId(1),
        }),
    ];
    assert_eq!(
        render(&mixed_chain, &origin),
        Err(PastMappingError::TargetOriginShapeUnverified(NodeId(2)))
    );
    let mixed_branches = [
        p(),
        Node::new(NodeKind::Historically {
            interval: interval(0, 0),
            operand: NodeId(0),
        }),
        Node::new(NodeKind::Once {
            interval: interval(0, 1),
            operand: NodeId(0),
        }),
        Node::new(NodeKind::And {
            left: NodeId(1),
            right: NodeId(2),
        }),
    ];
    assert_eq!(
        render(&mixed_branches, &origin),
        Err(PastMappingError::TargetOriginShapeUnverified(NodeId(3)))
    );
}

#[doc = "Trace: TC-162, TC-167, FR-038-AC-2, FR-039-AC-2"]
#[test]
fn past_mapping_refuses_wrong_profile_and_exhausted_render_budget() {
    let nodes = [p()];
    let origin = contract(&[]);
    let map = |profile, limit| {
        let formula = Formula::new(profile, NodeId(0), &nodes).unwrap();
        map_past_to_c2po(formula, "p", b"p", source(), &catalog(), &origin, limit)
    };
    assert_eq!(
        map(SemanticProfile::ClosedTraceV1, 1),
        Err(PastMappingError::UnsupportedProfile)
    );
    assert_eq!(
        map(SemanticProfile::OriginCompleteHistoryV1, 0),
        Err(PastMappingError::ResourceIncomplete)
    );
}

#[doc = "Trace: TC-162, TC-167, FR-038-AC-2, FR-039-AC-2"]
#[test]
fn past_mapping_refuses_signal_names_with_no_target_identifier() {
    let nodes = [p()];
    let formula =
        Formula::new(SemanticProfile::OriginCompleteHistoryV1, NodeId(0), &nodes).unwrap();
    let catalog = SignalCatalogDocument::new(
        vec![OwnedSignalDeclaration::new(
            SignalId(1),
            "p.signal".to_owned(),
            SignalDomain::Boolean,
        )],
        vec![PropositionBinding::new(PropositionId(0), SignalId(1))],
    )
    .unwrap();
    assert_eq!(
        map_past_to_c2po(formula, "p", b"p", source(), &catalog, &contract(&[]), 10),
        Err(PastMappingError::UnsupportedSignal(PropositionId(0)))
    );
}

#[doc = "Trace: TC-176, NFR-001-AC-4"]
#[test]
fn past_mapping_refuses_an_unbound_proposition() {
    let origin = contract(&[PastOperatorKind::Once]);
    let unbound = vec![Node::new(NodeKind::Proposition {
        proposition: PropositionId(9),
    })];
    assert_eq!(
        render(&unbound, &origin).unwrap_err(),
        PastMappingError::Binding(tl_mltl::ContextualBindingError::MissingProposition {
            proposition: PropositionId(9)
        })
    );
}

// A negation chain deeper than the formula-document depth ceiling cannot be
// given a canonical graph identity.
#[doc = "Trace: TC-176, NFR-001-AC-4"]
#[test]
fn past_mapping_refuses_an_unidentifiable_graph() {
    let origin = contract(&[PastOperatorKind::Once]);
    let mut deep = vec![p()];
    for index in 0..=tl_syntax::MAX_FORMULA_DOCUMENT_DEPTH {
        deep.push(Node::new(NodeKind::Not {
            operand: NodeId(u32::try_from(index).unwrap()),
        }));
    }
    assert!(matches!(
        render(&deep, &origin).unwrap_err(),
        PastMappingError::Identity(_)
    ));
}
