---
id: FR-044
title: Evaluate discrete words at ordered anchors
type: FR
relationships:
  - target: ix://agent-ix/tl-mltl/MRS-001
    type: implements
  - target: ix://agent-ix/tl-mltl/StR-001
    type: implements
  - target: ix://agent-ix/tl-mltl/FR-001
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-003
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-030
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-031
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-032
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-040
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-042
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-043
    type: depends_on
  - target: ix://agent-ix/filament-spec-language/FR-932
    type: references
---

# FR-044: Evaluate discrete words at ordered anchors

## Description

When provided with a validated graph and the prepared plan defined by FR-043,
`tl-mltl` SHALL evaluate an admitted discrete word at one caller-selected
anchor or at an ordered set of anchors. The one-anchor and many-anchor operations SHALL have
identical per-anchor semantics; existing finite, prefix, past, and infinite
entry points SHALL remain adapters to those semantics and preserve their
existing profile and result contracts.

This requirement defines evaluation over discrete positions. It does not
change graph editions, profile admission, FSL correspondence, or the host-owned
interpretation of predicates, captures, clocks, and activation identity.

## Inputs

- One prepared discrete plan and binding from FR-043.
- A selected anchor or an ordered sequence of anchors in that binding's
  position domain.
- The binding's admitted word kind, end mode, origin or history cutoff, count
  mask, activation selection, keyed atom cells, progress, and optional lasso.
- The caller's work, cancellation, and scratch-reservation limits.

The evaluator SHALL use only the position, atom, identity, and stop semantics
admitted by the selected profile. It SHALL NOT infer additional positions from
elapsed time or from an array index.

## Outputs

For each requested anchor, the evaluator returns one ordered result carrying
the anchor and activation identity, the profile-appropriate Boolean truth or
possibility set, and any decisive position/atom, reason, and support. An
incomplete, undefined, refused, unavailable, interrupted, or resource-limited
evaluation retains its typed non-verdict result and original host-stop
attribution; it is never coerced to false or to a conclusive result.

## Behavior

### Anchors and formula evaluation

- `evaluate_at` evaluates the root at the requested admitted anchor.
  `evaluate_all` returns the same result that repeated `evaluate_at` calls
  would return for the same ordered anchors, binding, and admitted inputs.
  Every requested anchor occurrence, including a repeated anchor, has one
  result in caller order; an empty sequence yields no results and no atom
  reads. An anchor outside the binding's admitted domain is refused before its
  evaluation. Evaluation order SHALL NOT renumber an activation, witness, support
  position, or first failure.
- A host stop while evaluating an ordered anchor sequence SHALL identify the
  exact anchor and SHALL prevent evaluation or commitment of every later
  anchor. Any completed results returned before that stop form an exact prefix
  in the caller's order.
- The origin activation is at the binding's authoritative origin. The each
  activation is the ordered set supplied by the host for that binding. A silent
  fixed-sample position is a position but is not an activation. Event progress
  that adds no row SHALL NOT fabricate a position or activation.
- Boolean nodes and F/G/U/R/O/H/S/T use the selected profile's existing
  semantics in FR-001, FR-003, FR-031, and FR-042. W and M remain derived
  through the exact FR-016 lowering and add no operator keyword.
- Mixed future/past nesting is evaluated when the selected profile admits the
  graph. Past evaluation uses FR-031/FR-042's false extension before the
  authoritative origin, while a history cutoff after origin remains
  unavailable history, not an authoritative beginning. An evaluation needing
  that history returns its profile's incomplete or typed-stop result.
- Past evaluation never wraps backward from the lasso loop to a position before
  origin. The first traversal of a loop position may have a past transient;
  repeated traversal uses the lasso's periodic word and the settled past value.

### Position distance, progress, and end modes

- With positional distance, each adjacent position contributes one offset.
  With counted distance, each traversed edge contributes its admitted count
  bit (zero or one); the distance from an anchor to itself is zero. Temporal
  interval bounds apply to the sum of those bits, not to row indices. Positions
  on zero-count edges remain in the word and can supply witnesses or operands.
- A lasso's edge from its final stored position to its loop start carries its
  own count bit and participates in every traversal. A zero-count loop remains
  distinct from a loop with counted progress; the evaluator SHALL use the
  admitted lasso fixed-point semantics rather than inventing progress or
  treating the loop as finite closure.
- Closed finite and open finite words retain their distinct FR-001 and FR-003
  end rules. An observed prefix of an infinite word retains the selected
  infinite profile's prefix semantics; it is never silently treated as a
  complete lasso. A decisive observed `F p` witness may be returned as an
  evaluator truth with its witness position and atom, but it SHALL NOT be
  promoted to a settled liveness proof; FR-033 retains settlement authority.
- Event-position words contain only admitted event positions; event progress
  advances progress without adding a row. Fixed-sample words retain silent
  sample positions and retain their admitted edge count even when no event
  activates the formula. Event and sample clocks remain discrete position clocks; this
  requirement adds no timestamped or dense-time interpretation.

### Partial cells, lasso completion, and fairness

- Missing and conflicting cells retain their distinct reasons. A completion
  assigns one Boolean value per keyed proposition/position and reuses it for
  every occurrence and every loop revisit in that binding. The evaluator SHALL
  return the exact possibility set across common completions; it SHALL NOT
  choose a completion independently per subformula. Thus repeated references
  to one missing keyed cell in `p or not p` retain one shared assignment and
  yield the singleton true possibility when the profile admits Boolean
  completion semantics.
- A complete lasso result is distinct from finite-prefix evidence. When
  fairness premises are admitted, only completions satisfying the existing
  FR-032 fairness contract contribute to the result. No fair completion is not
  a vacuous proof or refutation.
- A mixed formula that the selected TL profile can evaluate does not thereby
  gain a new FSL correspondence. An export or mapping request rejected by its
  existing classification (including the mixed-direction refusal in FR-932)
  remains refused; FR-044 does not widen FR-040 export admission.
- Exhausting a caller limit while enumerating completions, evaluating a lasso
  fixed point, or producing support returns the corresponding typed resource
  result. It never returns an approximation as exact.

### Preparation and work accounting

- Formula and atom-read equivalence preparation SHALL occur once per matching
  caller-owned graph/profile identity as specified by FR-043. `evaluate_all`
  SHALL reuse that plan across its anchors; it SHALL NOT recursively rescan the
  full formula, repeat observation decoding, or rebuild structural equivalence
  for each position.
- Shared subformula work is permitted only where the prepared identity and the
  binding's position, atom completion, activation, and other semantic inputs
  match. Sharing SHALL NOT merge occurrence identity, support, capture,
  fairness, activation, or product state.
- Scratch reservation, cancellation polling, and work charging SHALL occur at
  the existing semantic boundaries before the corresponding allocation or
  operation. Structural comparison, atom decoding, subformula evaluation, and
  result/support materialization SHALL be charged when performed. A refused
  operation commits no semantic count or partial result.
- Performance evidence SHALL report cold preparation separately from warm
  evaluation and vary word length, formula DAG size, repeated subformula
  count, ambiguous-cell count, and requested anchor count. It SHALL report
  scratch/peak storage, charged work, cancellation points, and the costs of
  atom decoding and result materialization. This requirement defines no
  universal speedup or limit beyond caller-supplied budgets.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-044-AC-1 | The invariant is that, for every graph, binding, and ordered anchor sequence admitted by FR-043, `evaluate_all` returns the same per-anchor outcomes in the same order as separate `evaluate_at` calls, including empty sequences, repeated anchors, and exact stop-prefix attribution. | property-based-testing |
| FR-044-AC-2 | Boolean, F/G/U/R/O/H/S/T and derived W/M agree with independent definitions for nesting in either direction, inclusive endpoints, nonzero guards, origin, and history cutoff; U/S left guards never read below their lower bound. | property-based-testing |
| FR-044-AC-3 | Closed and open event/sample words preserve closure, unknown future, silent positions, event progress, origin/each activation, and first-failure ordering; unobserved future never becomes false except under the admitted closed-profile rule. An observed `F p` witness in an infinite prefix retains its evaluator truth and identifies its witness position and atom without producing a settled liveness proof. | property-based-testing |
| FR-044-AC-4 | For every admitted word and anchor, the positional/count-distance invariant is agreement with independent edge-distance semantics, including an uncounted witness, zero-count loop, counted loop, and counted lasso-closing edge. | property-based-testing |
| FR-044-AC-5 | For every admitted prefix, lasso, partial valuation, and fairness set, the evaluation invariant is preservation of the selected profile and FR-033 settlement boundary, independent past fixed point, common cell completions including correlated `p or not p`, and FR-032 fairness without vacuous settlement. | property-based-testing |
| FR-044-AC-6 | The independent native and development-only oracle agreement invariant holds over all 120 nonempty three-symbol words through length four and 102 stem/loop decompositions through length three for truth/possibilities, reason, support, activation, decisive atom, and first failure. Hand-calculated vectors do not use the constructors under test; `evaluate_closed_trace_v1` and `evaluate_origin_complete` replace the legacy clipping routine; clipping and zero-guard mutations are detected. | property-based-testing |
| FR-044-AC-7 | In the two `mltl_differential.rs` integration suites, TC-2604 and TC-3024 preserve the existing supported cases and mixed-direction export refusal under FR-932. | integration-testing |
| FR-044-AC-8 | Existing finite, prefix, past, and infinite entry points preserve their prior profile, result, and refusal contracts as adapters to the shared evaluation semantics. | integration-testing |
| FR-044-AC-9 | An out-of-domain anchor returns the declared typed refusal before any atom read or partial result. | unit-testing |
| FR-044-AC-10 | Preparation and multi-anchor evaluation reuse caller-owned plan and equivalence identities, charge structural comparison/read/evaluation/materialization at semantic boundaries, and compare TL with current FSL on the same supported semantics and outputs, including cold preparation. Measurements report cold/warm scaling across every named dimension without per-anchor full-formula rescans or repeated observation decoding; each reported regression has a phase cause and disposition before promotion. | performance-benchmarking |

## Dependencies

FR-043 owns prepared graph, identity, word-shape, host-stop, and resource
contracts. FR-001, FR-003, and FR-042 own finite closed, open-prefix, and
origin-complete past semantics. FR-030 through FR-032 own infinite possibility,
operator, lasso, and fairness semantics. These contracts remain distinct;
FR-044 composes them only under each admitted profile. FR-033 owns infinite
settlement, and FR-040 owns infinite-safety export admission. FR-044 adds no FSL
correspondence or model-proof claim. The existing FSL differential checks are
FR-932 TC-2604 and TC-3024, executed by both
`fsl-eval/tests/it/mltl_differential.rs` and
`tests/it/mltl_differential.rs` in `filament-spec-language`.
