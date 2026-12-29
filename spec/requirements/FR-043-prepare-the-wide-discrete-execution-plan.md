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
profile, stable caller-owned prepared formula/subformula identities, atom read
order, root, lookahead, past reach, capabilities, and scratch requirements.
The plan SHALL borrow graph data and use only limits and storage reservations
supplied by the host. Immutable formula structure and per-binding/per-monitor
execution state SHALL be separate so consumers can reuse prepared structure
without rescanning prior history.

## Inputs

- A validated `tl-syntax.discrete-graph/v1` view.
- Its opaque prepared formula identity, subformula identities, occurrence
  rows, and atom-slot equivalence mapping, retained from the host's one checked
  preparation walk.
- Per-binding closed/open end, origin or cutoff, optional nonempty loop,
  ordered positions, progress events, and per-edge count mask. Extent comes
  from the validated graph view; callers do not supply a second extent.
- Per-binding activation mode and keyed known, missing, or conflicting atom
  cells.
- Host callbacks for position/atom reads, cancellation, work accounting, and
  fallible scratch reservation.
- A host-declared carried-state storage policy for each binding: either a
  finite live-carry position/byte bound independent of cumulative input length,
  or explicitly permitted dynamic growth with a finite byte ceiling and
  pre-allocation accounting.

## Outputs

- An immutable reusable prepared plan with exact identity mappings, root,
  deterministic read order, lookahead, reverse past reach, supported
  capabilities, and checked scratch requirements.
- An immutable `PreparedProperty` handle, keyed by host registry identity,
  prepared formula identity, and admitted profile, that can be shared by
  eligible bindings without sharing their product or monitor state.
- A distinct execution-state handle for each binding's carried history,
  residual state, stream shape, progress, count mask, and keyed atom cells. It
  can be advanced or resumed against the same prepared property without
  replaying or rescanning the discarded prefix; state creation and growth stay
  charged to the host-declared storage policy.
- A typed `ExecutionUsage` snapshot reporting cumulative positions,
  valuations, captures, evaluation steps, and visited states, plus peak formula
  nodes, instances, support, history, lineage, and request/result/member bytes.
- A typed `HostStop` preserving the original cancellation, storage refusal,
  unavailable value, read failure, or host-specific payload.

## Behavior

Preparation SHALL validate the graph and its supplied identity map before
returning a plan. It SHALL consume the identity map once and preserve every
source occurrence in canonical graph order. Shared atom-slot or read-equivalence
identities MAY reuse an authorized read.

The property root and any caller-declared auxiliary roots (including fairness
premises) SHALL be prepared as one reachability set. Atom slots used only by an
auxiliary root SHALL be included once in the same deterministic read order, so
each execution step reads one shared word for the property and its premises.
An evaluator SHALL not discover a fairness-only atom after the execution state
has already been advanced.

Distinct occurrence identities SHALL
NOT be collapsed, merged, or renumbered. Equivalent subformula sharing is
authorized only by caller-owned identities; occurrence-specific reads,
captures, bindings, fairness, and product identity remain separate. No evaluator
call SHALL rebuild equivalence by recursively walking the full formula.

The API SHALL expose the opaque `PreparedFormulaIdentity` and
`PreparedSubformulaIdentity` carried by the plan, a distinct immutable
`PreparedProperty` keyed by host registry identity, prepared identity, and
admitted profile, and an opaque `ExecutionState` handle for each binding or
monitor. The host registry MUST assign one prepared identity only to a matching
canonical graph/profile cohort and MUST scope its identity namespace to that
registry. The execution state SHALL use the extent from the validated graph
view. TL SHALL refuse a contradictory duplicate extent before evaluation.
Binding-specific end shape, origin or cutoff, activation mode, positions,
progress, count mask, and keyed cell completions belong to `ExecutionState`,
not the reusable property. A prepared property handle SHALL
be reusable across eligible bindings while all dynamic state remains per
binding.

An execution state SHALL preserve the graph-admitted extent, closed/open ends,
finite/lasso shape,
origin/cutoff, activation, silent progress positions, and each counted edge
including the lasso-closing edge. Each missing or conflicting cell SHALL remain
keyed within that binding's state so repeated reads and loop revisits share the
same completion without sharing values across bindings. State admission SHALL
require either a finite live-carry position/byte bound independent of total
consumed positions or a host-approved dynamic growth policy with a finite byte
ceiling. Every growth reservation and work
receipt SHALL occur before allocation. Exceeding the declared limit SHALL
return the original host stop without changing prior state or usage counts.
Appending an observation advances one state from its cursor and reports the
exact usage delta; the evaluator SHALL NOT require the caller to resubmit prior
positions.

For a closed trace, each post-end atom occurrence SHALL resolve to semantic
false without a host atom-read callback or a keyed cell completion. Its
occurrence identity remains present in the admitted plan. For an open end, an
unavailable future position SHALL remain a boundary. Such a position SHALL NOT
be supplied as a fabricated observation or semantic false. Infinite or lasso
execution APIs SHALL require the existing `infinite-trace` opt-in feature; the default
feature set SHALL expose only the finite execution surface. Opting in SHALL NOT
change FSL route admission or widen the closed-past lasso exception.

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

The preparation work ceiling SHALL cover the complete preparation walk,
including operand accounting, root reachability, reach derivation, capability
discovery, and atom-slot seen-table initialization. TL SHALL check a
conservative worst-case aggregate from the row and slot counts before scanning
operand rows or reserving preparation scratch.
A stop on a later stream append
SHALL preserve all previously committed carry rows and usage; the owner can
resume by retrying that same next input. The host MAY report lineage entries
through the usage delta, and TL SHALL retain their maximum as peak lineage.

### Authenticated carry and host transaction handoff

An execution state SHALL lend its logical carry as a header and oldest-first
rows in prepared atom-read order, including an absent cell for each synthetic
false slot. The header SHALL carry the logical shape version and retain the caller-owned formula identity,
profile, binding stream, fixed ring capacity, exact cumulative and peak
usage, and any explicit closure. TL SHALL expose neither storage handles nor
runtime registry keys as carried data. The host SHALL own encoding,
authentication and all durable identities outside this logical carry. TL
SHALL refuse an unsupported logical shape version before host authentication.

To restore, TL SHALL first compare the current prepared formula/profile and
expected stream, poll cancellation, and call the host's authentication
operation on the complete carried data for that prepared owner and binding.
The host SHALL meter its own authentication before traversing the complete
payload, and authenticate the saved data and exact live binding in the
current registry before TL accepts it. TL SHALL check shape, cursor and
position order, row/cell relationships, count and closure invariants, and
the caller's capacity and storage limits. For a saved open stream the
valuation count SHALL equal the total committed positions times the atom-slot
count, excluding the retained final lasso-closing revisit if present.
For saved closed streams, observed positions cannot exceed either the number
of committed positions less retained synthetic rows and the final closing
revisit, or the number of positions from the admitted origin through the
closed end clipped by the binding cutoff. Sparse observations remain valid.
TL SHALL precharge one unit per row and cell for validation and one per row and
cell for installation. For a lasso-closing row TL SHALL precharge one unit per
preceding retained row before its source lookup and one per slot before
comparing a retained source with its closing row. These charges cover TL work
separately from host authentication and ring initialization. TL SHALL poll
cancellation at these checks and reserve storage before allocating restored
state. A refusal
SHALL return its typed cause without publishing state, reading an observation
or running the evaluator. Successful restore SHALL retain the exact usage and
last cursor, so the next input follows the same path as uninterrupted execution.

For a host transaction, TL SHALL make one successful append, usage update or
explicit close reversible using an opaque handle associated with the live
state and that mutation. Appending SHALL retain only the displaced row and
the metadata needed to undo the mutation. Before a reversible append performs
a host position or atom read, reservation or allocation, TL SHALL add one
unit for the row and one per atom slot for the eventual undo. If the append
displaces a row, TL SHALL add the same tariff for saving it. Both tariffs
apply to synthetic-false appends. A host applies its own transaction policy
if the proposed visit does not commit. The host SHALL own the handles and
the transaction over them. TL SHALL accept rollback only against the handle's
original state and in reverse mutation order. A newer mutation prevents an
older undo until the newer mutation is undone; a new branch after rollback
SHALL NOT make a stale handle valid. Dropping a handle releases its reserved
storage. Rollback SHALL restore logical state and TL usage without reads,
additional resource checks or allocation. Host meter effects SHALL remain
under the host's transaction policy.

A host MAY explicitly close an admitted finite open stream at its current
cursor and position (or while empty). TL SHALL check the boundary and host
limits before installing it, without changing the original graph extent,
adding an observation or invoking an atom read. Closing an already closed
stream or an infinite profile SHALL return a typed refusal. Once explicitly
closed, a stream SHALL refuse further appends unless that closure is undone.

An opt-in [FR-044](FR-044-evaluate-discrete-words-at-anchors.md) continuation
SHALL compose its bounded undo with that same live execution handle. The
host SHALL keep the composed handle in the original transaction. Installing
the continuation SHALL keep the original observation path and its debits.

The checkpoint for the bounded positional future continuation SHALL include
the base carry, the TL program version and instruction, the original anchor,
the saturated count of unknown cells, the first missing or conflicting reason,
both completion extremes' first decisive keys, and the ordered support keys.
The host SHALL encode the checkpoint and authenticate the entire payload in
one operation against the current prepared owner, binding, admitted stream
and clock, and opaque activation. TL SHALL refuse a legacy row-only
checkpoint or an unsupported checkpoint version with a typed version
refusal. TL SHALL reject incompatible instructions and, before allocation,
validate the base carry, anchor and support ordering against the retained
rows and current limits. The restored position and cursor spans SHALL admit
the committed visit ordinals, including sparse positions. The saturated
unknown count SHALL admit an allocation across retained cells, evicted
noncandidates and the evicted support consistent with the saved first reason
and decisive keys. TL SHALL precharge one unit for the continuation
plus one per retained cell and support key for validation, and one per
support key for installation, separately from host authentication and
base restore work.
TL SHALL reserve restored storage under the current owner and install a
fresh undo identity. Restoration SHALL preserve the exact continuation
facts and SHALL perform no historical observation read or evaluation.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-043-AC-1 | Preparation of an admitted graph reports the exact root, deterministic read order, lookahead, past reach, capabilities, and checked scratch requirement; overflow and unsupported profiles return typed refusals. | Test |
| FR-043-AC-2 | Source and package forms with equivalent explicit prepared identities, atom-slot, binding-order, and capture inputs produce equal prepared properties and preserve the same ordered occurrence multiset; reused checked nodes at distinct occurrences remain distinct even when a supplied read-equivalence map permits reusing their atom read. | Test |
| FR-043-AC-3 | The graph-admitted extent, per-binding closed/open end, origin/cutoff, activation, progress, finite/lasso loop, and count-mask inputs remain distinguishable, including a silent sample and the loop-closing edge; different bindings retain independent stream shape and count state while sharing one prepared property. A contradictory duplicate extent is refused before evaluation. | Test |
| FR-043-AC-4 | Known, keyed missing, and keyed conflicting cells preserve exact key identity within each binding across repeated reads and loop revisits; bindings never share cell completions, and a missing cell is never coerced to false. | Test |
| FR-043-AC-5 | A deterministic cancellation, aggregate preparation or stream work ceiling, or storage ceiling returns the original typed host stop before commit; a visit refused at the ceiling changes no count, and no default TL limit is added when the host supplied none. | Test |
| FR-043-AC-6 | On a closed trace, each post-end atom occurrence resolves to semantic false without a host callback or cell completion, while retaining its occurrence identity; on an open end, an unavailable future is a boundary and no fabricated position or false value is read. | Test |
| FR-043-AC-7 | Reusing one prepared formula identity within one host registry across two bindings reuses the same immutable prepared formula/property structure while occurrence, valuation, capture, fairness, product, stream, and execution-state identities remain distinct; registry or profile mismatch cannot select this prepared property. | Test |
| FR-043-AC-8 | Repeated append/advance/resume consumes only the next observation, retains declared carried state across a refused append, and reports exact cumulative/peak usage including host-reported lineage under either the finite live-carry bound or an explicitly permitted metered dynamic-growth ceiling; a long prefix whose total input exceeds the live-carry bound succeeds when live carry stays within it, evaluation does not reread the discarded prefix, and refusal leaves the prior state unchanged. | Test |
| FR-043-AC-9 | Infinite and lasso execution APIs are unavailable unless the existing `infinite-trace` feature is explicitly enabled; enabling it does not change FSL route admission or widen the closed-past lasso exception. | Test |
| FR-043-AC-10 | Export and restore a wrapped ring with known, missing and conflicting cells, then compare logical carry, usage and next-input results with uninterrupted execution. An unsupported version, foreign owner or binding, changed cell or header with the same shape, malformed row, impossible usage, cancellation or one-short restore storage or work bound refuses before any observation read or state publication. Restore a sparse closed carry with only synthetic rows retained and reject totals above its possible observed range or its committed nonsynthetic row bound. At exact work, restore the finite carry and a feature-enabled lasso whose closing row refers to a retained position. | Test |
| FR-043-AC-11 | In a full ring, accept an ordinary or synthetic append under a reversible handle at its exact work bound. A one-short bound refuses before host position/atom reads and reservation. Reverse two successful overwrites and a usage update to recover identical retained rows, cursor and usage without more work, reads or allocation. A foreign, out-of-order or stale handle leaves state unchanged. A refused operation publishes no handle or state. | Test |
| FR-043-AC-12 | An explicitly closed finite open state retains the original prepared identity and shared graph extent. Closure adds no position, valuation or atom read. Invalid boundary, cancellation, repeated closure and a later append return typed refusals. Reversing closure restores the original open state. | Test |
| FR-043-AC-13 | Restore the bounded positional future continuation with an evicted origin and first decisive row. Compare subsequent ordered evidence, first reason, closure outcome and usage with uninterrupted execution, including empty, false and unknown windows and sparse positions. A legacy version, foreign owner or activation, altered historical evidence, an impossible evicted ordinal or unknown count allocation, cancellation and one-short restore work or storage refuse before any historical read or state publication. The successful restore authenticates once and accepts undo handles only from the new live state. | Test |
| FR-043-AC-14 | On the three-word, twelve-visit sparse `Future[2,8]` recovery corpus, authenticate and resume from independent checkpoints after visits 3, 6 and 9 using a one-row carry. Match uninterrupted usage, exact ordered settlement evidence and first resource stops after repeated eviction. Read only the new suffix, preserving the frozen pre-close state when settlement stops or closure is undone. | Test |

## Dependencies

Preparation consumes the borrowed graph in
[`tl-syntax` FR-292](ix://agent-ix/tl-syntax/FR-292) and preserves the existing
bounded evaluator semantics in
[FR-001](./FR-001-closed-evaluation.md). Host-side occurrence, binding,
capture, and observation authority remain outside this crate.
