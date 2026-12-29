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
  - target: ix://agent-ix/tl-mltl/FR-016
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-042
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-043
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-033
    type: depends_on
  - target: ix://agent-ix/filament-spec-language/FR-327
    type: depends_on
  - target: ix://agent-ix/filament-spec-language/FR-523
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
- Separate caller allowances for diagnostic cancellation polls, direct
  word-evaluation work, and completion enumeration. These allowances have
  distinct units and are not interchangeable. Explored model-state and reached
  automaton-state limits belong to their model-checking owner, not this direct
  evaluator contract.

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
  For each valid requested anchor, `evaluate_all` returns the same semantic
  evaluation as `evaluate_at` under the same binding and admitted inputs.
  Every requested anchor occurrence has one result in caller order, including
  repeated anchors; an empty sequence yields no results and no atom reads.
  Before evaluating any anchor, the evaluator SHALL validate the whole
  requested sequence. An out-of-domain anchor causes a typed batch refusal
  before atom reads or partial results. Evaluation order SHALL NOT renumber an
  activation, witness, or support position. The entry points retain their own
  execution and resource behavior.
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
  the evaluator preserves distinct transient visit identities and their past
  values until recurrence establishes the settled periodic value. A stored row
  reused on a loop traversal does not collapse distinct logical visits before
  that recurrence point.

- For distinct positions tied at the same counted distance, candidate order is
  the temporal traversal order from the anchor, with distance as the primary
  key and traversal ordinal as the tie-break. For future U, the left guard is
  required at every candidate strictly before the selected witness in that
  same ordered sequence; the first valid witness in this order is decisive.
  Future R uses its dual ordering and boundary. Past S and T use reverse
  traversal order with the same distance/tie rule. This makes zero-count edges
  retain their positions without making a row-index or storage-order shortcut
  choose a different witness.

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

- For an execution using FR-327 finite-clause semantics, atom reads at each
  eligible observed position execute the complete required atom-read sequence
  in the FR-043 prepared order, stopping only at the FR-327 contract's typed
  stop rule. Ordinary Boolean results do not short-circuit this sequence, even
  when a Boolean shortcut already determines the formula value. `Undefined`
  and refused results retain FR-327's non-value precedence and stop rule; a
  shortcut SHALL NOT skip a required read that can determine that precedence.
  FR-044 does not impose FR-327's ordering on a profile that does not admit it.
  A synthetic pre-origin or post-end position supplied by the selected
  profile performs no host atom callback, as required by FR-043/FR-327.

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
- Finite closure uses the selected profile's existing terminal rule: under
  FR-001 closed semantics, an atom beyond the final stored position is false,
  without an observation or host atom callback. An open end remains pending
  when an unavailable future value can affect the result. In particular, an
  infinite-prefix evaluation SHALL NOT replace an unavailable unbounded future
  by a fabricated finite or periodic suffix: when the unavailable continuation
  affects the result and there is no observed decisive prefix witness, its
  result remains `Both` with `OpenBoundary`. An observed `F p` witness or `G p`
  violation remains decisive and retains its observed atom and position. A true stutter is a
  repeated value only when an already-admitted lasso supplies that loop value;
  it does not change profile admission or make a lasso admissible under a
  finite profile.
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
- Each route may enforce its own scratch, cancellation, and work bounds at
  safe operation boundaries. FR-044 defines no shared charge schedule and
  does not require one route to reproduce another route's resource use,
  cancellation polls, or stop position.
- Performance comparison is opt-in. When requested, compare elapsed time only;
  TL need only be as fast as the selected FSL comparison. No like-for-like
  accounting, phase, resource-use, or stop comparison is required.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-044-AC-1 | For every admitted graph, binding, and ordered anchor sequence, completed `evaluate_all` results match `evaluate_at` at each corresponding valid anchor and preserve caller order, including repeated and empty sequences. Each entry point may use its own resource behavior. Whole-sequence anchor prevalidation returns a typed refusal before any atom read or partial result when an anchor is outside the admitted domain. | property-based-testing |
| FR-044-AC-2 | Boolean, F/G/U/R/O/H/Y/S/T and derived W/M preserve their defined semantics for nesting in either direction, inclusive endpoints, nonzero guards, origin, and history cutoff; Y at origin agrees with FR-042, and U/S left guards never read below their lower bound. Distinct positions tied at counted distance use traversal order for guard checking and witness selection; U/S and dual R/T vectors cover the tie. | property-based-testing |
| FR-044-AC-3 | Closed and open event/sample words preserve closure, unknown future, silent positions, event progress, origin/each activation, and first-failure ordering; with one stored row and `p=true` in every mode, `G[1,1]p` is false under closed false extension, pending on the same open prefix, and true only on an already-admitted true-stutter lasso. An observed `F p` witness in an infinite prefix retains its evaluator truth and identifies its witness position and atom without producing a settled liveness proof. | property-based-testing |
| FR-044-AC-4 | For every admitted word and anchor, positional/count-distance semantics include uncounted witnesses, zero-count loops, counted loops, and counted lasso-closing edges. | property-based-testing |
| FR-044-AC-5 | For every admitted prefix, lasso, partial valuation, and fairness set, evaluation preserves the selected profile and FR-033 settlement boundary, past fixed-point semantics, common cell completions including correlated `p or not p`, and FR-032 fairness without vacuous settlement. | property-based-testing |
| FR-044-AC-6 | Optional independent checking is available only when the `independent-checking` feature is explicitly enabled. It checks closed, origin-complete past, and lasso cases; the feature is off by default and does not gate ordinary evaluation. | property-based-testing |
| FR-044-AC-7 | In the two `mltl_differential.rs` integration suites, TC-2604 and TC-3024 preserve the existing supported cases and mixed-direction export refusal under FR-932. | integration-testing |
| FR-044-AC-8 | Existing finite, prefix, past, and infinite entry points preserve their prior profile, result, and refusal contracts as adapters to the shared evaluation semantics. | integration-testing |
| FR-044-AC-9 | An out-of-domain anchor in any batch slot returns the declared typed batch refusal for the first invalid anchor before any atom read or partial result, including an invalid interior anchor when an earlier anchor would otherwise stop. | unit-testing |
| FR-044-AC-10 | Preparation and multi-anchor evaluation reuse caller-owned plan and equivalence identities without rescanning the full formula or decoding observations per anchor. Performance comparison is opt-in and compares elapsed time only; TL need only be as fast as the selected FSL comparison. No matching of route charges, polls, resource use, phase accounting, or stop positions is required. | performance-benchmarking |
| FR-044-AC-11 | FR-327-corresponding finite evaluation executes every required atom callback at each observed position in FR-043 prepared clause order until the FR-327 stop rule, even if all results are ordinary Booleans and a Boolean shortcut already decides the formula. Undefined/refused precedence is preserved, no shortcut skips a required potentially decisive non-value read, and synthetic pre-origin/post-end positions invoke no callback. | unit-testing |
| FR-044-AC-12 | Each evaluation route enforces its own diagnostic-poll, direct-work, completion, and scratch limits with its typed local refusal. A denied local operation does not commit its work, and prior completed batch results remain available. These local bounds impose no cross-route charge or stop parity. | property-based-testing |

## Dependencies

FR-043 owns prepared graph, identity, atom-read order, word-shape, host-stop,
and resource contracts. FR-001, FR-003, and FR-042 own finite closed,
open-prefix, and origin-complete past semantics. FR-016 owns exact W/M lowering;
FR-030 through FR-032 own infinite possibility, operator, lasso, and fairness
semantics. These contracts remain distinct; FR-044 composes them only under
each admitted profile. FR-033 owns infinite settlement, and FR-040 owns
infinite-safety export admission. FSL FR-327 supplies the finite-clause read
order/non-value behavior where that profile is admitted, and FSL FR-523 owns
its named usage counters; FR-044 adds no alternate meanings for either. FR-044
adds no FSL correspondence or model-proof claim. The existing FSL differential
checks are FR-932 TC-2604 and TC-3024, executed by both
`fsl-eval/tests/it/mltl_differential.rs` and
`tests/it/mltl_differential.rs` in `filament-spec-language`.
