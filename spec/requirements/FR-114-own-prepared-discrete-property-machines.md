---
id: FR-114
title: Own prepared discrete temporal property machines
type: FR
relationships:
  - target: ix://agent-ix/tl-mltl/StR-001
    type: implements
  - target: ix://agent-ix/tl-mltl/FR-043
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-044
    type: depends_on
---

# FR-114: Own prepared discrete temporal property machines

## Description

TL SHALL compile an admitted prepared discrete property into one immutable,
model-independent temporal program and expose a bounded state machine for its
temporal semantics. The machine SHALL represent Boolean and temporal structure
in negation-normal form, retain bounded future and past memory, expose safety
and generalized-Büchi acceptance obligations, and produce ordered zero-or-more
successors for each admitted observation. The same program description SHALL
be shareable by independent bindings while states remain binding-local semantic
values. The FSL C5 consumer owns product state, model exploration, search,
fairness scheduling, and witnesses.

## Binding and observation

A binding supplies a TL/Syntax-owned semantic context: stream origin and
extent, positional or counted distance, activation mode, and temporal closure
semantics. An observation identifies the current semantic position, whether an
adjacent transition progressed, whether that edge contributes counted
distance, whether the binding is active, closure kind, and an explicit TL
semantic target state when closing a loop,
and the ordered atom cells in the prepared read order. It contains no FSL
product identity, producer-specific step reference, or model object.

The program's `initial` and `advance` operations SHALL return an ordered list
of zero or more structural states with deterministic semantic marks. A refusal
or resource-bound result SHALL be typed and SHALL publish no partial successor.
The machine SHALL preserve the distinction between an unobserved open suffix,
finite closure, and loop closure; it SHALL not infer a transition from progress
without an admitted visit. Past memory is binding-local and bounded by the
program's declared past reach. Infinite future obligations are represented as
acceptance marks/sets for the consumer; TL SHALL NOT run product search,
schedule fairness, or own witness reconstruction. Each missing or conflicting
atom observation SHALL preserve its variant and owner-assigned semantic cell
identity in transition input and deterministic successor identity. All uses of
one cell identity within an observation SHALL share one completion choice.
TL SHALL not infer recurrence from a cursor or visit ordinal. C5 compares the
complete row and property product identity and evaluates generalized-Büchi
acceptance over the repeatable product run.

An inactive first progressed `Each` visit SHALL seed only history and
retain a waiting lane. Its first later active visit SHALL start the root at
that position and read the history accumulated by that lane. An already
active lane SHALL continue its existing obligation without starting another.
Waiting is part of the complete state identity.

## Scoped atom reads

An embedding may supply the same visit metadata and a scoped source instead
of dense cells. The program SHALL validate the visit and binding before reading.
Compilation SHALL bind each literal's graph slot to its prepared column and
validated atom identity. Both polarities and every current-position use SHALL
share the first raw answer keyed by the visit position and that identity.
Only actual demands reach the source. Past samples already in a state and
finite false-extension positions SHALL use TL-owned values.

The source may supply a typed cell, abort execution with an opaque error, or
mark a demanded cell as blocked without a Boolean reading. An abort SHALL
stop immediately. A block SHALL propagate through dependent work without
choosing a value. TL SHALL continue independently justified alternatives and
past samples under the existing limits and cancellation. A TL refusal or
source abort takes precedence over a deferred blockage. A blocked or aborted visit
SHALL publish no successor. TL returns the blocked key as a locus and leaves
semantic diagnostic priority to the embedding. Cells and the source SHALL
stay scoped to the visit. Dense and pulled cells SHALL use one progression
implementation and preserve ordered transitions, marks, and loop targets.

A checked pulled loop SHALL ask the same scoped source to authorize the exact
closing visit and target before any cell access. This authorization has its
own scope with no dense valuation. Dense checked-loop authorizers continue
to receive their complete observation.

## Finite discrete liveness

The prepared infinite-trace program SHALL offer an elementary liveness state
whose complete equality determines its successor identity. Scope includes the
prepared program, signed root, binding, distance and activation policy. The
state SHALL distinguish waiting for activation, the active property, canonical
future obligations, finite past memory, outstanding history assertions, and
reached acceptance membership. Absolute visit coordinates SHALL be used for
authentication and concrete replay. They SHALL NOT distinguish otherwise
equal live states. An advance SHALL use the finite state itself.

Past memory SHALL preserve recurrence order across real zero-count visits.
An open shifted window SHALL fold evicted samples into its older recurrence.
Previous operators SHALL distinguish no predecessor from an occupied region
and retain the required all/any facts. Bounded distances SHALL use checked
arithmetic and a distinct expired condition for the maximum endpoint.
Virtual history SHALL follow the profile's before-origin completion.

When past memory needs the truth of an operand with future work, a transition
SHALL expand the chosen signed assertion at the current anchor. A branch SHALL
retain the resulting obligations and their acceptance membership after the
sample ages out, including while waiting for a selected activation. A read
blocked by a source diagnostic SHALL remain a blocked dependency. Logical
choices SHALL never stand in for a failed read. Distinct signed history owners
and live cell correlations SHALL remain distinguishable.

The program SHALL expose the signed source manifest, finite configuration
facts, and acceptance membership for independent proof export. Source aliases
SHALL be recoverable by checked graph child paths. The projection SHALL carry
the branch phase, normalized offsets and history assertions, and convey no
producer-supplied transition authority. An independent checker can validate
the facts without consulting TL progression.

## Behavior

- Compilation SHALL validate the exact prepared property and retain its root,
  atom read order, interval bounds, profile, and semantic identity. TL SHALL
  reject a foreign property or incompatible binding before atom reads or
  successor publication. Equal formula structure from another preparation is
  not the same owner.
- Compilation SHALL normalize all admitted Boolean operators and temporal
  duals into a deterministic NNF/tableau representation. Each temporal
  subformula SHALL have stable local identity; structurally equal occurrences
  may share immutable compiled data without merging their binding state.
- When TL processes a real observation, bounded shifts SHALL account for positional or
  counted distance according to the binding context, with checked arithmetic.
  Bounded future and past operators SHALL obey inclusive interval endpoints,
  origin boundaries, and the admitted closure semantics. Missing/conflicting
  atom cells SHALL retain their typed semantic uncertainty instead of being
  converted into a Boolean value.
- Tableau progression SHALL emit every eligible successor in deterministic
  traversal order, including zero successors for an impossible observation.
  The output SHALL be independent of hash iteration order. TL SHALL check
  local state, marks, and past-memory limits before publication.
- Finite safety obligations SHALL remain viable while an open suffix can
  satisfy them and become rejecting only when the observed or closed semantics
  proves a violation. Unbounded future obligations SHALL expose generalized
  Büchi acceptance sets and deterministic marks sufficient for a downstream
  C5 product consumer to evaluate acceptance. TL SHALL not choose a fair run.
- Repeated transitions from equal semantic state and equal observation SHALL
  produce equal ordered successors and marks. A transition refusal leaves the
  previous state usable. Progress without a visit produces no position or
  activation. Loop closure uses the supplied loop target and does not fabricate
  host observations.
- Each route SHALL enforce caller-supplied state, mark, past-position, and
  progression-work limits before TL returns a continuation. TL SHALL check
  the work limit before expanding a tableau branch. Exceeding any limit,
  checked overflow, allocation failure, or interruption produces its distinct
  typed refusal, leaves the previous state usable, and publishes no partial
  result. Default operation SHALL retain no detailed support; independent
  checking and qualification evidence remain opt-in.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-114-AC-1 | Compile a prepared graph containing constants, atoms, negation, conjunction, disjunction, implication, equivalence, and every future/past operator. Inspect the deterministic NNF/tableau and verify each positive/dual operator mapping and stable occurrence identity. A malformed or foreign prepared property is refused before observation access. | Test |
| FR-114-AC-2 | For positional and counted contexts, exercise bounded future and past at inclusive lower/upper endpoints, zero-count and positive-count real visits, origin boundaries, missing/conflicting cells, finite closure, and loop closure. Compare ordered transitions and semantic results with an independent bounded-word oracle. | Test |
| FR-114-AC-3 | For Boolean branching and nested temporal formulas, enumerate short observations and verify all eligible ordered successor states, zero-successor rejection, deterministic marks, and equal replay for equal state/observation pairs. Mutations that remove, add, or reorder a successor are detected by opt-in qualification. | Test |
| FR-114-AC-4 | For open safety and unbounded existential/until formulas, verify viable prefixes, rejecting prefixes, generalized-Büchi obligation/mark progression, and that acceptance data does not itself select a product run or fairness schedule. | Test |
| FR-114-AC-5 | Check exact-fit and one-short state, mark, past-memory, and progression-work limits. Exact fit publishes the complete successor list; one-short, checked position/count overflow, injected interruption, and allocation refusal return distinct typed errors and leave the previous state usable with no partial output. Verify the work limit is checked before tableau branch expansion. | Test |
| FR-114-AC-6 | Bind one immutable program to two independent contexts and verify state isolation, distinct activation/atom identity, and rejection of a foreign state or incompatible binding before reads/publication. Reuse immutable compiled structure without sharing mutable past memory. | Test |
| FR-114-AC-7 | Under opt-in independent checking, derive short-word outcomes and acceptance obligations directly from FR-044 equations, without calling production NNF compilation or progression. Compare complete ordered successor/mark sequences across all operator families and detect a substituted, omitted, extra, or reordered result. Default operation performs no qualification-only retention. | Test |
| FR-114-AC-8 | Supply cells through a source that rejects forbidden reads. Verify actual demand, scoped memoization, external slot identity, independent work after a semantic block, immediate host abort, existing limits and cancellation, and equal ordered dense and pull transitions, marks and targets on valid cells. An inactive first `Each` visit reads only demanded history. The first later active visit evaluates the root using that history. | Test |
| FR-114-AC-9 | Authenticate a checked pulled loop with the read source. Reject a foreign state, wrong binding, invalid distance or stale authorization before atom access. On success authorize the exact closing scope once and preserve the ordered target and marks. | Test |
| FR-114-AC-10 | Reach exact repeated live states on counted and positional cycles with past operators, delayed activation and terminal stutter. Preserve distinct history and acceptance under identical model rows, ordered plateau updates, shifted tails, virtual history, previous and maximum-bound expiry. Show that equal states have equal ordered successors under the same admitted letter and delta. | Test |
| FR-114-AC-11 | In an independent ultimately-periodic control, compare both polarities of mixed past/future operands with late and absent witnesses, evicted history, activation waiting, and independent blocked reads. A history assertion remains required after sample eviction. Verify typed limits and cancellation without partial successors. | Test |
| FR-114-AC-12 | Inspect the proof projection of reached states. Recover every source path and polarity, the canonical live remainders, capture-independent phase, and the distinct acceptance memberships of incoming alternatives. Export no branch transition or opaque storage identity as proof authority. | Test and inspection |

## Dependencies

[FR-043](./FR-043-prepare-the-wide-discrete-execution-plan.md) supplies the
original prepared property, atom order, binding inputs, and caller resource
boundary. [FR-044](./FR-044-evaluate-discrete-words-at-anchors.md) supplies
the discrete word semantics and ordered outcomes. C5 consumes the semantic
states, ordered successors, and acceptance obligations while retaining all
product and model authority downstream.
