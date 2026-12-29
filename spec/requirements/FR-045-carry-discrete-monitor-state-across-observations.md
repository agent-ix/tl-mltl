---
id: FR-045
title: Carry discrete monitor state across observations
type: FR
relationships:
  - target: ix://agent-ix/tl-mltl/MRS-001
    type: implements
  - target: ix://agent-ix/tl-mltl/FR-001
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-003
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-042
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-043
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-044
    type: depends_on
  - target: ix://agent-ix/filament-spec-language/FR-643
    type: depends_on
---

# FR-045: Carry discrete monitor state across observations

## Description

When a host opens a monitor for a prepared property and binding, `tl-mltl` SHALL
expose carried `start`, `advance`, `progress`, and `finish` operations.
The carried result after each accepted operation SHALL agree with the shared
batch semantics in FR-044 for the exact prefix, activation set, binding,
progress authority, and closure known at that point. This requirement adds no
new temporal operator, admission profile, FSL correspondence, or host authority.

The prepared formula/property remains reusable and immutable. Each carried
monitor has its own binding identity, activation identities, residuals, past
history, progress, closure, resource usage, and host-stop state. FSL continues
to own session admission, observation identity and revision, captures,
clock/correction authority, transaction journal, checkpoint bytes, and result
settlement under FR-643. The FSL `MonitorSession` remains the host-facing
lifecycle and transaction facade; it SHALL delegate discrete temporal
progression to these TL operations and SHALL NOT run a second residual/past
evaluator for the same admitted observations.

## Inputs and outputs

- `start` receives the FR-043 prepared property, one admitted binding, the
  authoritative origin, activation policy, any host-supplied ordered
  origin-activation records, and caller-supplied execution and storage limits.
  It evaluates an admitted origin activation at that origin and returns its
  ordered results with the initial monitor state. An absent origin activation
  remains absent; `start` SHALL NOT invent an observation or activation.
- `advance` receives the current state and exactly one host-admitted observed
  position with its keyed cells and ordered activation records. It returns
  ordered per-activation results, support and reason data, a next state, and
  the exact usage delta, or the original typed refusal/host stop.
- `progress` receives an explicit host-authorized progress assertion. It may
  advance an admitted completion boundary or settle an obligation, but SHALL
  NOT append an observation row, create a position, or activate a rule unless
  the host supplies that position and activation separately.
- `finish` receives an explicit admitted closure kind and returns final
  ordered results and state usage. A progress assertion, empty delivery,
  checkpoint, or silence is not closure. Open-prefix, finite-closed, and
  already-admitted lasso behavior retain their FR-001/003/031/042/044 rules.

Every state and transition is bound to the same prepared property generation,
binding identity, ordered occurrence/atom identity, profile, and host revision
admitted by the caller. A mismatched, stale, or unsupported input returns its
existing typed refusal before committing a transition. This requirement defines
no public checkpoint wire layout; FR-643 owns monitor-state emission and
resume, including the existing `/5` write and supported `/4` read behavior.

## Behavior

### Carry and activation identity

- `advance` consumes only the next admitted position. It SHALL NOT reread,
  decode, or rescan a discarded prefix. Event progress that supplies no row
  remains a `progress` operation; a fixed-sample silent row remains a position
  but does not trigger an `on each` activation.
- The host supplies activations in stable order with their source occurrence,
  binding, capture values, identity, and observation revision. TL SHALL retain
  each activation's exact identity and result. It may share residual
  computation only when prepared subformula identity, remaining temporal
  interval/count state, position/history, binding, capture values, occurrence
  semantics, and host revision are identical. Equivalent activations retain the
  earliest activation as their representative for shared work; sharing SHALL
  NOT erase later activation identities, support, captures, or breach results.
  Equal residual text with different captures, triggers, revisions, or temporal
  state is not equivalent.
- A settled activation remains addressable with its settled result and support
  until the host's declared retention policy releases it. A later activation
  with the same residual does not replace an earlier settled breach or make a
  previous report change.

### Residuals, history, and closure

- The monitor carries formula residuals and finite past history needed by its
  active states. It retains a position only while an active residual, support
  result, or admitted profile requires it. Unbounded future obligations and
  unbounded-past summaries use exact accumulators; the implementation SHALL NOT
  recompute the full formula over the full prior trace after every input.
- Retained history and all accumulators remain under the host-declared finite
  live-carry bound or explicitly permitted dynamic-growth ceiling in FR-043.
  The FR-043 cumulative usage values report positions, valuations, captures,
  evaluation steps, and visited states; peak values report formula nodes,
  instances, support, history, lineage, request bytes, result bytes, and member
  bytes. A finite carry bound does not cap total input length when the live
  carry remains within that bound.
- `progress` can settle only obligations whose required completeness boundary
  is asserted by the host. A missing progress authority, timed stamp, or
  watermark remains missing; TL SHALL NOT infer it from elapsed wall time,
  row count, silence, or timestamp order.
- `finish` applies only the supplied closure. It preserves pending results for
  an open prefix, the selected finite false-extension rule for closed finite
  words, and terminal stutter only where an already-admitted lasso supplies
  that repeated value. A complete-lasso verdict remains distinct from prefix
  evidence and from FSL model settlement.
- Past buffers preserve origin/cutoff behavior, counted and positional reach,
  tied stamps, and distinct logical visits through a lasso's past transient
  until the periodic recurrence settles. A repeated stored loop row does not
  collapse a distinct transient visit.

### Atomicity, stops, and accounting

- Each lifecycle call is one transition. TL reserves scratch, polls
  cancellation, performs required reads, and charges work before the related
  allocation or operation under FR-043/044. A completed call publishes its
  whole next state and ordered results. A refusal, unavailable value,
  interruption, cancellation, or resource stop publishes no next state,
  result suffix, or denied charge; the caller's prior state remains usable.
- A stop identifies the exact lifecycle call, activation/position when
  applicable, stop class, and original host payload. It cannot be converted to
  false, pending, success, or a later stop. FSL owns transaction-level undo
  across clauses and retained session data; TL SHALL expose transition results
  so the FSL journal can commit or reject the entire corresponding call.
- FSL FR-523 named counters, diagnostic cancellation polling, TL evaluation
  work, model-state counts, reached automaton-state counts, completion counts,
  and retained/peak storage remain distinct owner-reported quantities. FR-045
  adds no default limit and does not translate one counter into another.
- The FR-043 cumulative usage fields remain authoritative: positions,
  valuations, captures, evaluation steps, and visited states accumulate only
  for accepted transitions; peak formula nodes, instances, support, history,
  lineage, request bytes, result bytes, and member bytes report the maximum
  simultaneously retained footprint. A denied transition changes neither
  cumulative usage nor the prior peaks.
- A correction or changed helper revision is not an in-place rewrite of a
  committed TL position. FSL applies its authenticated correction/rollback
  policy and presents the resulting admitted suffix from the correct retained
  state. TL refuses stale revisions and SHALL NOT reread an input that the
  host has discarded.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-045-AC-1 | `start`, `advance`, `progress`, and `finish` preserve their separate lifecycle effects: one `advance` consumes exactly one admitted position; progress-only and silence add no row or activation; only explicit admitted closure settles closed behavior. | property-based-testing |
| FR-045-AC-2 | After each observation, silent position, progress assertion, finish/closure, interruption, and resume, carried results match FR-044 batch evaluation on that exact admitted prefix for every activation, result, support, reason, first/later breach, and closure state. | integration-testing |
| FR-045-AC-3 | For overlapping A and B activations with windows `[1,2]`, acknowledgment for B before A, and distinct captures, the ordered results retain each binding/capture, first and later breach positions, support-position records, and the earliest equivalent representative; equal residuals with unequal captures or trigger identity never alias. | property-based-testing |
| FR-045-AC-4 | Long input with bounded live past reach does not require retaining or rereading the discarded prefix; finite history buffers and exact unbounded accumulators stay within the host-declared FR-043 bounds, and cumulative positions/valuations/captures/evaluation_steps/visited plus peak formula_nodes/instances/support/history/lineage/request_bytes/result_bytes/member_bytes match the retained state exactly. | property-based-testing |
| FR-045-AC-5 | At start, advance, progress, and finish, injected cancellation, unavailable input, corrupt identity, stale observation revision, and exact-bound/one-over-bound resource refusal leave the prior state, earlier results, cumulative usage, and peak storage unchanged and preserve the first typed stop. | property-based-testing |
| FR-045-AC-6 | FSL checkpoint/resume preserves session identity, active and settled residuals, activation order/captures, past carry, progress authority, closure, usage, first breach, and all later breaches. FSL FR-643-AC-4 owns rejection of another package/clause-list checkpoint fork, and FR-643-AC-17 owns changed-helper/formula rejection; TL does not redefine those refusals or the `/5` emission and `/4` read contract. | integration-testing |
| FR-045-AC-7 | Tied stamps, missing/conflicting values, and authenticated correction chains use the existing host authority and transaction policy; TL does not infer progress, revise committed input in place, or read discarded input. | integration-testing |
| FR-045-AC-8 | Window and timed adapters retain their existing separate semantics; carried discrete evaluation does not admit dense-time guards, invent exact timestamps, or change timed/refusal outcomes. | integration-testing |
| FR-045-AC-9 | The production adapter records preparation, per-event/progress/finish latency, live retained carry, peak scratch/history/instances/support, cumulative usage, rollback and resume cost separately. Any batch/carry mismatch or resource-stop mismatch blocks promotion; this criterion sets no universal speedup. | performance-benchmarking |
| FR-045-AC-10 | For every discrete FSL session call, the `MonitorSession` delegates formula progression to the TL carried evaluator and applies only FSL-owned admission, capture, transaction, checkpoint, and settlement behavior; the same input is not evaluated by a second FSL residual/past engine. | integration-testing |

## Dependencies

FR-043 supplies the prepared property, per-binding execution state, explicit
host limits, retained-carry policy, and typed host stops. FR-044 supplies the
single-anchor and batch reference semantics for each carried prefix. FR-001,
FR-003, and FR-042 retain the selected finite/prefix/origin semantics; FR-031
owns infinite trace and lasso behavior. FSL FR-643 owns session admission,
transactional observation/capture/progress authority, checkpoint serialization,
resume, and settlement. FR-045 defines the TL carry contract only; it does not
duplicate the FSL transaction journal or take ownership of its wire formats.
