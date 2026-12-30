---
id: FR-114
title: Own prepared discrete property machines
type: FR
relationships:
  - target: ix://agent-ix/tl-mltl/StR-001
    type: implements
  - target: ix://agent-ix/tl-mltl/FR-043
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-044
    type: depends_on
---

# FR-114: Own prepared discrete property machines

## Description

Apache TL owns the immutable machine description and semantic transitions for
the first supported property classes. A carried evaluation and an ordered
successor consumer SHALL bind the same original FR-043 prepared property and
use the existing TL reductions. The first lowering covers a single direct
atom at the original origin with positional distance. It extends the existing
carried semantics to ordered successors without creating a separate evaluator.

## Admission

| Selector | Supported binding |
| --- | --- |
| Bounded `Future[a,b] atom` | An admitted bounded-future profile with a representable inclusive finite interval, an observed open input that may be explicitly closed, and the original origin. |
| Open safety `Globally[0,∞) atom` | An admitted `InfiniteTraceV1` open prefix with the infinite-trace capability enabled, the original origin, and no history cutoff. |

When selecting a machine, TL SHALL refuse an incompatible profile, illegal
interval, unsupported selector, or foreign property or binding before a host
atom read or successor publication. The first selectors exclude each
activation, counted distance, lasso, shifted or bounded safety, unbounded
existential future, past and mixed temporal nesting, and compound operands.
Existing profile admission continues to apply to direct evaluation, including
its lasso and past rules. Acceptance in a direct evaluator does not supply
authority for an unsupported machine selector.

## Behavior

- Preparation SHALL retain the original admitted property, root, single slot,
  interval, profile and positional mode. Compatible uses may share its
  immutable machine description. Each bound use SHALL retain its own cursor,
  atom keys, opaque activation identity and residual state. Independently
  admitted equal graphs SHALL remain distinct owners.
- A real adjacent visit increments positional distance by one, including a
  visit whose host count marker is zero. Progress without an admitted visit
  SHALL create neither a position nor an activation. TL SHALL use the supplied
  origin and retain unavailable history as such.
- Bounded future SHALL reduce the inclusive window in visit order and
  preserve the first decisive witness and original atom reason. Open
  evaluation SHALL preserve pending or unknown results. Explicit finite
  closure uses the admitted synthetic false extension without a host read
  or new activation. For open safety, each successfully committed visit
  whose observed atom is known false SHALL report that visit's concrete
  breach under its original position and atom key. A true, unavailable or
  conflicting cell conveys no concrete breach for that visit. Open
  settlement SHALL retain the first concrete false witness; a later
  concrete breach does not replace it. A passing prefix never certifies
  an unclosed suffix. A nonvisit or rolled-back operation publishes no
  concrete breach or successor. A retry of an identical rolled-back visit
  evaluates against the restored state.
- The ordered successor view SHALL expose the same reduction's resulting
  structural state and semantic marks in admitted traversal order. A single
  admitted next visit has at most one successful continuation for these
  selectors. Any optional support SHALL identify original keys in their
  original order. TL SHALL retain detailed support only when explicit
  checking requests it. An opt-in qualification check SHALL derive the
  languages, shortest rejecting prefixes and complete ordered sequence of
  successors, structural states and marks independently from the profile
  equations and original admitted inputs. Qualification SHALL compare
  semantic outcomes, decisive witnesses and requested support against that
  independent result without using the production reduction as the oracle.
- Each route SHALL enforce its own real state, scratch and retention ceilings
  before publishing a continuation that needs them. A local refusal or
  interruption retains its typed cause and the previous committed state.
  Matching another route's resource charges, poll counts or interruption
  position is outside the semantic equivalence contract.

TL receives only admitted generic property data, positions, atom cells and
opaque binding and activation identities. FSL owns model and protocol
transitions, predicate and capture admission, product exploration, fairness,
canonical witnesses and evidence, and settlement. The TL structural view does
not confer any of those authorities.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-114-AC-1 | Carry and ordered successors share one machine description from an original prepared property. Two compatible bindings preserve distinct original atoms and activation identities. A structurally equal foreign property or foreign use is refused before a host read or publication. | Test |
| FR-114-AC-2 | For origin-anchored bounded unary future, carry and ordered successors retain the same truth, ordered decisive witness and typed atom reason on inclusive endpoints, a zero-count real visit, an open prefix and explicit finite closure. Closure introduces no host read. Progress without a visit introduces no position. | Test |
| FR-114-AC-3 | For admitted open unary safety, run false, true, missing and later false at four distinct original positions. The first and last successful advances each report their own concrete breach; true and missing advance without a concrete breach. Open settlement retains the first breach. A passing or unknown prefix does not certify the suffix. Insert progress without a visit and stage then roll back the later false visit: neither publishes a successor or breach, and settlement retains the first. Retry the same later false visit and obtain its original key once on commit. | Test |
| FR-114-AC-4 | Unsupported profile and selector controls include counted distance, each activation, lasso and compound operand. Selector refusal reads no atom and publishes no successor. An admitted bounded-future use that needs unavailable history produces its typed non-verdict rather than a synthetic false cell. | Test |
| FR-114-AC-5 | Exact-fit local capacity permits the continuation. A short local bound or interruption publishes nothing and leaves the previous state usable. Default evaluation retains no detailed support. An explicitly requested independent check compares ordered original support and detects a substituted or reordered key. | Test |
| FR-114-AC-6 | Under opt-in qualification, independently enumerate short words and their prefixes for both supported selectors from the admitted equations. Compare accepted languages, shortest rejecting prefixes and complete ordered successor sequences including structural states and marks, using an oracle that does not call the production reduction. Separate controls remove one eligible successor, insert an extra successor, and reorder two distinct visit/state/mark records. The oracle comparison rejects all three mutations. | Test |

## Dependencies

[FR-043](./FR-043-prepare-the-wide-discrete-execution-plan.md) supplies the
original prepared property, binding inputs and caller resource boundary.
[FR-044](./FR-044-evaluate-discrete-words-at-anchors.md) supplies the discrete
evaluation semantics and original ordered outcomes. The bridge and FSL
apply their existing caller authority to the TL result.
