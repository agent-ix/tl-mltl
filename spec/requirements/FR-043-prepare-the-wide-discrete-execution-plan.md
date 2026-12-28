---
id: FR-043
title: "Prepare a host-bounded discrete execution plan"
type: FR
relationships:
  - target: ix://agent-ix/tl-mltl/MRS-001
    type: implements
  - target: ix://agent-ix/tl-mltl/FR-001
    type: depends_on
  - target: ix://agent-ix/tl-syntax/FR-292
    type: depends_on
---

# FR-043: Prepare a host-bounded discrete execution plan

## Description

When a host prepares a `tl-syntax.discrete-graph/v1`, `tl-mltl` SHALL validate
it once and return an immutable prepared discrete plan containing the admitted
profile, stable caller-owned prepared formula/subformula identities, extent,
activation, atom read order, root, lookahead, past reach, capabilities, and
scratch requirements. The plan SHALL borrow graph data and use only limits and
storage reservations supplied by the host. Immutable formula structure and
per-binding/per-monitor execution state SHALL be separate so consumers can
reuse prepared structure without rescanning prior history.

## Inputs

- A validated `tl-syntax.discrete-graph/v1` view.
- Its opaque prepared formula identity, subformula identities, occurrence
  rows, and atom-slot equivalence mapping, retained from the host's one checked
  preparation walk.
- Explicit closed/open end, origin or cutoff, optional nonempty loop, ordered
  positions, progress events, and per-edge count mask.
- Activation mode and keyed known, missing, or conflicting atom cells.
- Host callbacks for position/atom reads, cancellation, work accounting, and
  fallible scratch reservation.

## Outputs

- An immutable reusable prepared plan with exact identity mappings, root,
  deterministic read order, lookahead, reverse past reach, supported
  capabilities, and checked scratch/storage needs.
- An immutable `PreparedProperty` handle, keyed by prepared formula identity
  and profile, that can be shared by eligible bindings without sharing their
  product or monitor state.
- A distinct execution-state handle for carried history/residual state. It can
  be advanced or resumed against the same prepared plan without replaying or
  rescanning the discarded prefix; state creation and growth remain charged to
  explicit host-provided limits.
- A typed `ExecutionUsage` snapshot reporting cumulative positions,
  valuations, captures, evaluation steps, and visited states, plus peak formula
  nodes, instances, support, history, lineage, and request/result/member bytes.
- A typed `HostStop` preserving the original cancellation, storage refusal,
  unavailable value, read failure, or host-specific payload.

## Behavior

Preparation SHALL validate the graph and execution inputs before returning a
plan. The plan SHALL distinguish closed and open ends, finite and lasso shapes,
origin and cutoff, activation mode, silent progress positions, and each counted
edge including the lasso-closing edge. It SHALL keep each missing or conflicting
cell keyed so repeated reads and loop revisits share the same completion.
Preparation SHALL consume the supplied identity map once and preserve it in the
plan. Equivalent subformula sharing is authorized only by those caller-owned
identities; occurrence-specific reads, captures, bindings, fairness, and product
identity remain separate. A prepared property handle SHALL be reusable across
eligible bindings while dynamic state remains per binding. No evaluator call may rebuild equivalence by recursively
walking the full formula or by rescanning previously consumed word history.
The API SHALL expose the opaque `PreparedFormulaIdentity` and
`PreparedSubformulaIdentity` carried by the plan, a distinct immutable
`PreparedProperty` keyed by the prepared identity and admitted profile, and an
opaque `ExecutionState` handle for each binding/monitor. Reuse keys include the
prepared identity and admitted profile; the host registry MUST assign one
prepared identity only to a matching canonical graph/profile cohort. Appending
an observation advances one state from its cursor and reports the exact usage
delta; the evaluator SHALL NOT require the caller to resubmit prior positions.

The host SHALL own claim and occurrence authentication, profile/clock admission,
predicate evaluation, capture and binding tables, exact observation authority,
logical and physical limits, and settlement of host stops. TL SHALL not infer
elapsed time from an array index, fabricate an observation beyond an open end,
coerce an absent cell to false, add a default FSL limit, or turn a host stop into
a verdict. A synthetic false position SHALL not invoke the host read callback.

Plan preparation and subsequent reads SHALL use explicit stacks and fallible
scratch. Each reservation, cancellation poll, and work receipt SHALL be
performed before the corresponding allocation or operation. If a visit is
refused by a host limit, the evaluator SHALL NOT commit a logical count for
that visit. Existing public evaluator APIs remain adapters to the same
preparation semantics; they do not silently select new defaults.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-043-AC-1 | Preparation of an admitted graph reports the exact root, deterministic read order, lookahead, past reach, capabilities, and checked scratch requirement; overflow and unsupported profiles return typed refusals. | Test |
| FR-043-AC-2 | Source and package forms with equivalent explicit prepared identities, atom-slot, binding-order, and capture inputs produce equal prepared plans; reused checked nodes at distinct occurrences remain distinct unless the supplied equivalence map joins their reads. | Test |
| FR-043-AC-3 | Closed/open end, origin/cutoff, activation, progress, finite/lasso loop, and count-mask inputs remain distinguishable, including a silent sample and the loop-closing edge. | Test |
| FR-043-AC-4 | Known, keyed missing, and keyed conflicting cells preserve exact key identity across repeated reads and loop revisits; a missing cell is never coerced to false. | Test |
| FR-043-AC-5 | A deterministic cancellation, work ceiling, or storage ceiling returns the original typed host stop before commit; a visit refused at the ceiling changes no count, and no default TL limit is added when the host supplied none. | Test |
| FR-043-AC-6 | On a closed trace, an absent post-end position reads synthetic false without invoking the host callback; on an open end, an unavailable future is a boundary and no fabricated position is read. | Test |
| FR-043-AC-7 | Reusing one prepared formula identity across two bindings reuses the same immutable prepared formula/property structure while occurrence, valuation, capture, fairness, product, and execution-state identities remain distinct; an identity from another admitted profile cannot select this prepared plan. | Test |
| FR-043-AC-8 | Repeated append/advance/resume consumes only the next observation, retains declared carried state, and reports exact cumulative/peak usage under host limits; evaluation does not reread the discarded prefix, and refusal leaves the prior state unchanged. | Test |

## Dependencies

Preparation consumes the borrowed graph in
[`tl-syntax` FR-292](ix://agent-ix/tl-syntax/FR-292) and preserves the existing
bounded evaluator semantics in
[FR-001](./FR-001-closed-evaluation.md). Host-side occurrence, binding,
capture, and observation authority remain outside this crate.
