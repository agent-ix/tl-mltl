---
id: ADR-004
title: "Choose placement for progression and automata"
type: ADR
owner: kreneskyp
relationships:
  - target: ix://agent-ix/tl-mltl/TL-460
    type: relates_to
  - target: ix://agent-ix/tl-mltl/ADR-003
    type: relates_to
---
# ADR-004: Choose placement for progression and automata

## Status

**Accepted — 2026-12-28.** Progression and property automata live in the AGPL
bridge layer in `agent-ix/filament-mltl`, package `filament-mltl`. QSL owns the
implementations for TL-458 and TL-459, with TL reviewing compatibility with its
public execution ports. This placement decision does not authorize source
transfer or copying between repositories.

## Context

TL-458 needs progression, past buffers, activations, closure and resume for
carried monitoring. TL-459 needs tableau construction, past memory, safety and
generalized Büchi property machines. Both expose behavior through the existing
public execution ports. Their placement decides which repository owns each
implementation and which release must precede its consumers.

The production TL crate family must retain Apache-2.0 availability and its
existing dual terms. TL repositories must not gain Filament dependencies or
fixtures. The bridge must not gain an implicit solver or runtime. A placement
decision does not grant permission to copy code; source transfer requires its
own authorization.

## Decision

The selected placement is option B:

### A. Optional permissive modules in `tl-mltl` — rejected

- **Repository:** `agent-ix/tl-mltl`.
- **Package:** the existing `tl-mltl` package.
- **Features:** progression and automata are separately named, non-default
  Cargo features with public modules under `tl_mltl`. Exact feature and module
  names are frozen with the owner’s selection.
- **Owner:** TL maintainers own both implementations and their public ports.
- **Dependency direction:** the bridge and other consumers depend on the
  released TL package. TL remains independent of Filament.
- **Release order:** publish the TL package containing both opt-in features;
  then release consumers that enable them.
- **Feature checks:** default build remains unchanged; each feature builds
  independently and together; the resolved dependency graph contains no
  Filament crate; the bridge consumes one producer for each feature.

This option keeps the mechanics available to independent permissive consumers.

### B. Separate AGPL layer above TL on the bridge side — selected

- **Repository:** `agent-ix/filament-mltl`.
- **Package:** the existing bridge package `filament-mltl`, with progression
  and automata modules owned there. A new AGPL repository is allowed only if a
  concrete fit review shows that one of these capabilities cannot live in this
  package; that finding requires an ADR amendment before implementation moves.
- **Features:** the bridge exposes non-default Cargo features `progression` and
  `automata`, with corresponding modules under `filament_mltl`. Each feature
  builds independently and both build together.
- **Owner:** QSL owns both implementations. TL reviews compatibility with its
  public execution ports.
- **Dependency direction:** the AGPL bridge layer depends on released TL
  ports. No TL package depends on or imports from the bridge.
- **Release order:** release TL port changes first, then the AGPL bridge
  package and its consumers.
- **Feature checks:** the bridge default build enables neither feature; each
  feature builds independently and both build together. The resolved feature
  tree shows only the explicit TL ports and no unrequested solver or runtime.
  TL’s default build and independent public ports remain available, and one
  downstream producer handles each capability.

This option keeps specialist machinery downstream and limits standalone reuse.

### Shared constraints for either selection

Both options preserve the same public execution semantics: identical answers,
first witnesses, resource stops and proof strength. A timeout, fallback or
weaker result is not parity. Neither option changes TL word evaluation, adds a
solver or runtime implicitly, or duplicates the downstream producer. Apache-2.0
availability and existing dual terms remain available throughout production
TL. No Filament dependency or fixture is added to a TL repository.

The accepted decision names the repository, implementation owner and package
for both features, and freezes dependency direction, release order and feature
checks. TL-458 and TL-459 implementation ownership moves to QSL with TL port
review. The code transfer question remains separate from placement and requires
explicit permission.

## Consequences

The existing `filament-mltl` package is the single home for progression and
automata; it consumes released TL public ports. A different AGPL repository is
permitted only after a concrete fit review shows a capability cannot fit in
that package, with an ADR amendment before implementation moves. Existing TL
and bridge semantics remain the parity reference through migration. TL word
evaluation stays in TL. The production TL crate family remains Apache-2.0
available under its existing dual terms and does not depend on `filament-mltl`.

## Alternatives Considered

- **Optional permissive modules in `tl-mltl`.** Rejected because the owner chose
  to keep specialist machinery downstream, accepting the resulting limit on
  standalone reuse.
- **A separate AGPL bridge layer.** Selected by Peter on 2026-12-28; QSL owns
  the implementations and TL reviews the public-port compatibility.
- **Implement both layers independently.** Rejected because it would create two
  producers and allow answers, witnesses, resource stops or proof strength to
  diverge.
