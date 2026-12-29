---
id: FR-045
title: "Execute versioned discrete transition programs"
type: FR
relationships:
  - target: ix://agent-ix/tl-mltl/FR-043
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-044
    type: depends_on
---
# FR-045: Execute versioned discrete transition programs

## Description

When a caller supplies an admitted discrete property and an eligible
machine class, the TL compiler SHALL compile a versioned executable
transition program. The TL execution layer SHALL supply interpretation and
executable lowering for each declared supported target. The program is the
temporal authority for both carried evaluation and property traversal.
The caller owns its transition system,
activation scheduling, product traversal, evidence and settlement.

## Inputs

- The original registry-scoped `PreparedProperty`, including its admitted
  profile, root, ordered occurrences, atom equivalence and typed extent.
- The selected machine class and the original binding, activation,
  positional or counted distance mode, clock, origin and explicitly
  admitted cutoff, closure or loop.
- The generic host-issued eligibility for the bounded zero-count protocol
  exception, when present, from the original checked loop admission.
- Ordered inputs from the caller's admitted atom source, including
  keyed missing or conflicting cells where the profile permits them.
- Caller-owned limits, resource and cancellation hooks, and the requested
  supported lowering target when applicable.

## Outputs

- One immutable executable program with version and property identity, and
  separate bound state for each use.
- Ordered observations, initial and successor states with structural views,
  and property acceptance marks carrying signed occurrence identity.
- Evaluation possibilities, reasons, ordered support and decisive positions
  where the admitted interface reports them.
- Executable lowering for supported targets, and a binding to the exact
  program and its consumed instructions. An unsupported target, class,
  profile, version or foreign owner yields a typed refusal.

## Behavior

### Program ownership

The compiler SHALL derive ordered instructions from the original checked
occurrence graph. The contract SHALL name the instructions governing atom
reads, temporal slots, clock and count operations, obligation creation and
retirement, past state, acceptance and keyed unknown propagation. TL-458
carry and TL-459 traversal SHALL share those instruction semantics and the
factored reductions of FR-044. A carried binding retains logical
continuation separately from the immutable program. An authenticated restore
retains its original ordered evidence and does not read evicted inputs.

Program reuse SHALL require matching version, admitted property owner,
profile, machine class and any distance mode fixed by compilation. Each
binding retains its original admitted distance mode. Distinct bindings retain their own activation,
position, state, evidence references and resource owner. TL SHALL refuse a
foreign program, state, or unsupported program version before reading atoms
or publishing state. Local state numbering is assigned on first reach
within the binding. It is distinct from structural state identity and
external evidence order.

### Discrete semantics

The program SHALL preserve signed occurrence identity through Boolean and
temporal duality, inclusive interval bounds and shifts, past transients,
and admitted origin and end rules. In positional mode each adjacent visit
contributes one unit. In counted mode an edge contributes its original
count bit. Both rules account for the closing edge, and the selected rule
also governs the TL-458 common fragment. A real visit at unchanged
distance retains its own position and reads. A synthetic closed position
uses false extension where admitted and invokes no host atom or activation
callback. An open cutoff gains no synthetic facts. The caller supplies the
original activation and learns the first typed stop before any later read.
Where a guarded activation and atoms occur at the same position, the
program SHALL request the guard first, then every required atom in original
order after a defined guard. It SHALL preserve correlated keyed unknowns
through all alternatives and supported lowerings.

The program SHALL expose the admitted bounded finite, viable-subset
safety and negated generalized Büchi behaviors. Guard expansion SHALL
offer ordered alternatives lazily. A contradictory guard offers no
binding, inactive alternatives contribute no successor, and overlapping
active guards retain all distinct valid state and mark combinations in
stable order. Viable-subset safety reports the first prefix without an
accepting continuation. Generalized Büchi exposes property recurrence
membership in order, including the distinction between an undischarged
least fixed point and a discharged one on a zero-count loop. Host
activation sets, enabledness, taken transitions, deadlock and scheduler
fairness remain caller contributions. Preserve the 64-atom ceiling,
`PastOverFuture` refusal and the bounded-lasso refusal. The bounded
zero-count protocol exception requires the generic eligibility lent by
the host from its original checked admission, bound to the exact
property, profile, binding and loop. The caller authenticates those facts
without exposing its protocol types to TL. TL SHALL require counted mode
and verify that every original loop edge, including the closing edge,
contributes zero. The edge count alone does not supply eligibility.
Observed and ordinary lassos under a bounded profile retain their typed
refusal even if their submitted count bits are all zero.

### Resource and lowering contract

The interpreter and supported executable lowerings SHALL retain the same
ordered reads, first witness, property acceptance, resource checks and
typed stops. A lowering may specialize representation without changing
these observations. Before growth or state insertion, TL SHALL poll and
reserve under the original caller's limits. A denied operation SHALL
publish only the previously admitted prefix and preserve the original
cause, locus, bound and committed use. The backend handoff SHALL identify
the consumed program version, property and instruction range for matching
against its source program. That local handoff does not establish
evidence or qualify a downstream product.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-045-AC-1 | Compile the original property once and bind two independent states. Show actual use of the same versioned TL instruction authority by carried evaluation and property traversal for their common supported fragment. A foreign but structurally equal property or state, unsupported version, or unsupported lowering target refuses before the first host read or state publication. | Test |
| FR-045-AC-2 | On accepted finite, lasso and past cases, interpreter and every supported lowering agree with a direct oracle on ordered reads, outcome, support and first witness. An uncounted first edge distinguishes positional from counted `Future[1,1]`. The guard-first competing-fault control, keyed unknown correlation, counted closing edge, cutoff, real stutter, past transient and synthetic closure controls preserve their distinct observations. | Test |
| FR-045-AC-3 | Compare the complete ordered safety and generalized Büchi successors and mark sets with an independent small enumerator. Removing or adding an edge, treating an inactive guard as active, or altering, reordering or removing a recurrence mark fails the comparison. An admitted protocol zero-count lasso passes the bounded exception. A missing or substituted eligibility, a zero-count ordinary or observed lasso, or an otherwise zero-count loop with a counted closing edge retains the typed refusal. | Test |
| FR-045-AC-4 | With each applicable work or capacity bound immediately below, at and above the independently determined demand, interpreter and each supported lowering have the same first typed stop, admitted prefix and committed resource use. Cancellation at ordered read and insertion checkpoints publishes no refused insertion. | Test |
| FR-045-AC-5 | A supported lowering consumes the original TL instruction program and exposes the matching version, property and instruction range. Stale or substituted program provenance and a mismatched consumed range fail the binding check. Default and opt-in upstream builds retain their dependency boundary without Filament or an implicit solver or runtime. | Test |

## Dependencies

The TL-458 public instruction and residual interface is a pending
implementation gate for the shared executable program. Its bounded-future
residual control does not qualify general property traversal or acceptance.
[TC-220](../test-cases/TC-220-qualify-discrete-transition-programs.md) is the
standalone qualification. Downstream product adoption, receipt coverage and
disconnected-provider checks are owned by the adopting product.
