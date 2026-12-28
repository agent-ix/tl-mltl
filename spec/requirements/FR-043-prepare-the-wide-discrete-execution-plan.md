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
profile, extent, activation, atom read order, root, lookahead, past reach,
capabilities, and scratch requirements. The plan SHALL borrow graph data and
use only limits and storage reservations supplied by the host.

## Inputs

- A validated `tl-syntax.discrete-graph/v1` view.
- Explicit closed/open end, origin or cutoff, optional nonempty loop, ordered
  positions, progress events, and per-edge count mask.
- Activation mode and keyed known, missing, or conflicting atom cells.
- Host callbacks for position/atom reads, cancellation, work accounting, and
  fallible scratch reservation.

## Outputs

- An immutable prepared plan with root, deterministic read order, lookahead,
  reverse past reach, supported capabilities, and checked scratch/storage needs.
- A typed `HostStop` preserving the original cancellation, storage refusal,
  unavailable value, read failure, or host-specific payload.

## Behavior

Preparation SHALL validate the graph and execution inputs before returning a
plan. The plan SHALL distinguish closed and open ends, finite and lasso shapes,
origin and cutoff, activation mode, silent progress positions, and each counted
edge including the lasso-closing edge. It SHALL keep each missing or conflicting
cell keyed so repeated reads and loop revisits share the same completion.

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
| FR-043-AC-2 | Source and package forms with equivalent explicit atom-slot, binding-order, and capture inputs produce equal prepared plans; reused checked nodes at distinct occurrences remain distinct unless the supplied equivalence map joins their reads. | Test |
| FR-043-AC-3 | Closed/open end, origin/cutoff, activation, progress, finite/lasso loop, and count-mask inputs remain distinguishable, including a silent sample and the loop-closing edge. | Test |
| FR-043-AC-4 | Known, keyed missing, and keyed conflicting cells preserve exact key identity across repeated reads and loop revisits; a missing cell is never coerced to false. | Test |
| FR-043-AC-5 | A deterministic cancellation, work ceiling, or storage ceiling returns the original typed host stop before commit; a visit refused at the ceiling changes no count, and no default TL limit is added when the host supplied none. | Test |
| FR-043-AC-6 | On a closed trace, an absent post-end position reads synthetic false without invoking the host callback; on an open end, an unavailable future is a boundary and no fabricated position is read. | Test |

## Dependencies

Preparation consumes the borrowed graph in
[`tl-syntax` FR-292](ix://agent-ix/tl-syntax/FR-292) and preserves the existing
bounded evaluator semantics in
[FR-001](./FR-001-closed-evaluation.md). Host-side occurrence, binding,
capture, and observation authority remain outside this crate.
