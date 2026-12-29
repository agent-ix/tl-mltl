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
  `evaluate_all` returns the same result that an ordered serial execution of
  `evaluate_at` calls would return for the same ordered anchors, binding,
  admitted inputs, and one shared work/cancellation allowance. The allowance
  is cumulative across the batch and is never reset at an anchor boundary.
  The parity baseline prepares the FR-043 plan once and gives both paths the
  same prepared-plan generation, initial cache state, and batch-local memo
  lifetime/keying; serial dispatch differs only in calling `evaluate_at` once
  per anchor. Both paths execute the same canonical work checkpoints in the
  same order, charge each checkpoint before cache lookup or reused work, and
  use the same cancellation-poll sequence. A cache hit may avoid computation
  but SHALL NOT suppress, reorder, or change the charge at that checkpoint.
  Separate `evaluate_at` calls with fresh preparation or fresh memo state are
  not the stop-parity baseline.
  Every requested anchor occurrence, including a repeated anchor, has one
  result in caller order; an empty sequence yields no results and no atom
  reads. Before evaluating any anchor, the evaluator SHALL validate the whole
  requested sequence. Any out-of-domain anchor causes a typed batch refusal
  before atom reads or partial results, even when an earlier anchor would
  otherwise stop semantically; the refusal identifies the first invalid
  anchor in caller order. Evaluation order SHALL NOT renumber an activation,
  witness, support position, or first failure.
- A host stop while evaluating an ordered anchor sequence SHALL identify the
  exact anchor and SHALL prevent evaluation or commitment of every later
  anchor. Completed results before the stop are retained as an exact caller-
  order prefix alongside the stop. Cancellation polling has its own allowance;
  an exhausted poll allowance stops before the next poll. Direct
  word-evaluation work and completion-enumeration charges use their own
  route-owned limits; any FSL FR-523 usage retains its named counters. These
  quantities are not merged into one scalar or exchanged for diagnostic poll
  allowance. Explored model-state and reached automaton-state budgets remain
  with their model-checking owner. A stop does not erase the completed prefix
  or charge the denied operation.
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

- For an originally open finite word explicitly closed at its admitted end
  by FR-043, the same evaluator SHALL use the closed finite false-extension
  rule at that boundary. Evaluation SHALL preserve the original prepared
  graph identity and SHALL perform no owner read for the extension.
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
- Scratch reservation, cancellation polling, and work charging SHALL occur at
  the existing semantic boundaries before the corresponding allocation or
  operation. Diagnostic cancellation polls, direct word-evaluation work, and
  completion-enumeration charges are distinct quantities. Where an execution
  reports FSL FR-523 usage, its named counters retain their FR-523 meanings and
  are reported separately; FR-044 does not derive one quantity from another.
  Explored model-state and reached automaton-state budgets remain with their
  model-checking owner and SHALL NOT be mapped to evaluator work or completion
  units. Structural comparison, atom decoding, subformula evaluation, and
  result/support materialization SHALL be charged at their canonical work
  checkpoints. A refused operation commits no semantic count, denied charge,
  or partial result beyond an already completed batch prefix.
- Performance evidence SHALL report cold preparation separately from warm
  evaluation and vary word length, formula DAG size, repeated subformula
  count, ambiguous-cell count, and requested anchor count. It SHALL report
  scratch/peak storage, charged work, cancellation points, and the costs of
  atom decoding and result materialization. This requirement defines no
  universal speedup or limit beyond caller-supplied budgets.

### Bounded residual evaluation

The caller SHALL select outcome-only or ordered supporting evidence before
binding the residual. Outcome-only SHALL retain the origin, first reason,
decisive keys, and bounded completion facts without collecting the
supporting key sequence. Ordered support SHALL use the same reduction and
retain the original key order within the declared evidence limit. The
result SHALL distinguish omitted support from requested empty support. An
active residual SHALL keep its original detail selection after eviction.

The caller SHALL own the activation token, observe the admitted inputs in
order, and supply any explicit closure. TL SHALL own the logical
continuation and semantic reductions. A residual SHALL share the
ordered candidate reduction with retained-anchor evaluation. It SHALL
preserve the original anchor and evidence keys, reason selection, and
completion search bound. It SHALL honor cancellation and the caller's
time budget without re-reading discarded observations or rebuilding the
word. The caller SHALL bound live rows, retained evidence, settlement
output, and undo storage separately.

The first execution class is one origin activation of position-counted
`Future[lo,hi]` applied directly to an atom, where `hi` is finite, on an
originally open finite-profile binding. Its reversible appends SHALL consume
the original binding input path and preserve its cursor and availability
rules. An open boundary SHALL return no undo handle. An admitted advance SHALL
check its applicable retention limits and prepare displaced data before
reading new atoms or changing state. Explicit close SHALL validate the
original closure and applicable retention limits before installing it.
Retain only the candidate evidence keys,
the first known true candidate, the first unknown reason, the count of
distinct unknown cells in the word, and anchor metadata. For this shape,
completion zero makes every unknown false. The all-true completion
supplies the opposite truth extreme; these extremes SHALL use the same
existential candidate reducer and honor the declared bound on the full
common completion domain. End extension SHALL use
semantic false and SHALL NOT fabricate observations or evidence.

The prepared property SHALL lower this class to a versioned residual
program that borrows the original prepared plan and carries the ordered
atom slot and inclusive positional bounds of the existential reduction.
The same program MAY be used for multiple original bindings. Starting
the program SHALL use the same carried execution, continuation and
reducer as the direct residual entry point. An unsupported property
SHALL expose no executable residual program.

Close evaluates the complete finite binding using the retained
continuation, even if its origin row is no longer stored. Limits on live
continuation, undo, and settlement output SHALL apply to the actual data
those owners hold. A refused evaluation SHALL reverse the staged close.
Accepted operations SHALL return a handle to the caller's existing
transaction; reversing it SHALL restore the earlier cursor, usage and
continuation without a host read. This class does not change eligibility
of the ordinary retained-anchor evaluator or qualify a general
residual checkpoint codec.

Once the original TL binding has committed an explicit closure, the
bounded residual SHALL offer immutable settlement using the same closed
reducer as the reversible close. Settlement SHALL return the same anchor,
reason, ordered support and decisive evidence, including after an
authenticated restore. It SHALL enforce its search and result-size limits
without changing carry, preparing undo, or
requesting positions or atoms. Before closure or after its rollback, this
entry point SHALL return a typed still-open refusal before evaluating or
applying finite false extension.

An open InfiniteTrace origin binding MAY use the residual program for a
zero-lower unbounded `Globally` over exactly one admitted atom. This
instruction SHALL use the common unary reducer in the polarity of the
counterexample search. An observed prefix SHALL remain pending until a
known false candidate makes the verdict extension-stable. The residual
SHALL preserve the earliest known false candidate separately from any
decisive key in an unknown completion, and SHALL preserve the original
origin and first unknown reason. A binding with no admitted origin SHALL
refuse anchor settlement. The open instruction SHALL refuse finite close,
cutoff and lasso closure. Optional ordered support SHALL be bounded by the
declared retention limit and SHALL contain only admitted observation keys.
The open instruction SHALL check the same representable convergence extent
and shared completion domain as the retained evaluator, including conceptual
open-suffix cells. It SHALL compute these bounds without materializing those
cells or treating them as observed support.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-044-AC-1 | For every admitted graph, binding, and ordered anchor sequence, `evaluate_all` matches the serial `evaluate_at` parity baseline with one FR-043 preparation, the same initial and batch-local memo/cache state, identical semantic cache keys and lifetime, canonical work checkpoints charged before lookup/reuse, and the same cancellation-poll sequence. It preserves completed-prefix results, exact stop anchor, empty/repeated sequences, and caller order. Whole-sequence anchor prevalidation refuses the first invalid anchor before any atom read or partial result, including an invalid interior anchor after an earlier would-stop anchor. | property-based-testing |
| FR-044-AC-2 | Boolean, F/G/U/R/O/H/Y/S/T and derived W/M agree with independent definitions for nesting in either direction, inclusive endpoints, nonzero guards, origin, and history cutoff; Y at origin agrees with FR-042, and U/S left guards never read below their lower bound. Distinct positions tied at counted distance use traversal order for guard checking and first-witness selection; U/S and dual R/T vectors cover the tie. | property-based-testing |
| FR-044-AC-3 | Closed and open event/sample words preserve closure, unknown future, silent positions, event progress, origin/each activation, and first-failure ordering; with one stored row and `p=true` in every mode, `G[1,1]p` is false under closed false extension, pending on the same open prefix, and true only on an already-admitted true-stutter lasso. An observed `F p` witness in an infinite prefix retains its evaluator truth and identifies its witness position and atom without producing a settled liveness proof. | property-based-testing |
| FR-044-AC-4 | For every admitted word and anchor, the positional/count-distance invariant is agreement with independent edge-distance semantics, including an uncounted witness, zero-count loop, counted loop, and counted lasso-closing edge. | property-based-testing |
| FR-044-AC-5 | For every admitted prefix, lasso, partial valuation, and fairness set, the evaluation invariant is preservation of the selected profile and FR-033 settlement boundary, independent past fixed point, common cell completions including correlated `p or not p`, and FR-032 fairness without vacuous settlement. | property-based-testing |
| FR-044-AC-6 | Production `evaluate_at` and `evaluate_all` each agree with both independent native and development-only oracles over all 120 nonempty three-symbol words through length four and 102 stem/loop decompositions through length three for truth/possibilities, reason, support, activation, decisive atom, and first failure. Hand-calculated vectors do not use constructors under test; `evaluate_closed_trace_v1` and `evaluate_origin_complete` replace the legacy clipping routine; clipping and zero-guard mutations are detected. | property-based-testing |
| FR-044-AC-7 | In the two `mltl_differential.rs` integration suites, TC-2604 and TC-3024 preserve the existing supported cases and mixed-direction export refusal under FR-932. | integration-testing |
| FR-044-AC-8 | Existing finite, prefix, past, and infinite entry points preserve their prior profile, result, and refusal contracts as adapters to the shared evaluation semantics. | integration-testing |
| FR-044-AC-9 | An out-of-domain anchor in any batch slot returns the declared typed batch refusal for the first invalid anchor before any atom read or partial result, including an invalid interior anchor when an earlier anchor would otherwise stop. | unit-testing |
| FR-044-AC-10 | Preparation and multi-anchor evaluation reuse caller-owned plan and equivalence identities, charge structural comparison/read/evaluation/materialization at canonical semantic checkpoints, and compare TL with current FSL on the same supported semantics and outputs, including cold preparation. Diagnostic polls, direct evaluation work, completion enumeration, and any FSL FR-523 named usage are reported in their own units; explored model-state and reached automaton-state counts remain with their owner. Measurements report cold/warm scaling across every named dimension without per-anchor full-formula rescans or repeated observation decoding; each reported regression has a phase cause and disposition before promotion. | performance-benchmarking |
| FR-044-AC-11 | FR-327-corresponding finite evaluation executes every required atom callback at each observed position in FR-043 prepared clause order until the FR-327 stop rule, even if all results are ordinary Booleans and a Boolean shortcut already decides the formula. Undefined/refused precedence is preserved, no shortcut skips a required potentially decisive non-value read, and synthetic pre-origin/post-end positions invoke no callback. | unit-testing |
| FR-044-AC-12 | Evaluate the same originally open one-row state before closure, after an explicit close at that row, and after undoing the close. A formula requiring a true next-position atom remains pending in both open cases and is false in the closed case. Evaluation of the closed state preserves the original property and performs no observation read. | unit-testing |
| FR-044-AC-13 | For origin-activated positional `Future[1,2] p` on an admitted finite-profile word, the original prepared property emits the versioned existential-position program with the original atom and bounds. A property outside the class emits no residual program. After the same inputs, closing a one-row residual and a sufficiently retained evaluator yields the same ordered support, first reason and decisive key at the evicted anchor. Closing the residual requires no observation callback. Verify stale cursor and open boundary behavior and that structural evidence or undo capacity refusals leave carry unchanged. Undo and retry reproduce the same carry and result. | unit-testing |
| FR-044-AC-14 | On the FR-043 sparse recovery corpus, immutable settlement agrees with reversible close and retained-anchor evaluation. Recover a committed closed residual and reproduce settlement after origin eviction with no position or atom callback, carry mutation or undo data. Exercise residual search and output-size refusals against the caller's declared limits. Settlement on an open or rolled-back binding returns the typed still-open refusal before evaluating. | unit-testing |
| FR-044-AC-15 | For a zero-lower InfiniteTrace `Globally` over one atom, compare open-prefix possibilities and reason with retained evaluation. Verify missing origin refusal, pending healthy prefixes, first concrete false after repeated eviction and an earlier unknown that cannot become the concrete witness. Later breaches, rollback and authenticated recovery preserve the original origin and first concrete witness. Ordered support contains exactly the observed keys within its declared cap. | unit-testing |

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
