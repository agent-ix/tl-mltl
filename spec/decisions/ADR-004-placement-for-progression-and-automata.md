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

**Proposed — owner choice pending.** This draft records both complete placement
options and their binding constraints. It does not authorize an implementation,
source transfer, or copying between repositories. Peter must choose one option
before this ADR can be accepted and before TL-458 or TL-459 changes ownership.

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

The owner must select one of these options:

### A. Optional permissive modules in `tl-mltl` — recommended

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

### B. Separate AGPL layer above TL on the bridge side

- **Repository:** `agent-ix/filament-mltl`.
- **Package:** the existing bridge package `filament-mltl`, with progression
  and automata modules owned there.
- **Features:** the bridge exposes explicit feature gates for the two
  capabilities; exact names are frozen with the owner’s selection.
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

The accepted revision must name the repository, implementation owner and
package for progression and for automata, and must freeze dependency direction,
release order and feature checks. If option B is selected, TL-458 and TL-459
implementation ownership moves to QSL with TL port review. If option A is
selected, those tickets remain TL-owned. The code transfer question remains
separate from placement and requires explicit permission.

## Consequences

No implementation ownership changes until the owner selects A or B. The
selected option becomes the single home for each feature; the other layer
consumes its released public port. Existing TL and bridge semantics remain the
parity reference through migration.

## Alternatives Considered

- **Optional permissive modules in `tl-mltl`.** Recommended because they allow
  standalone reuse while preserving the existing TL-to-bridge dependency
  direction.
- **A separate AGPL bridge layer.** Viable when keeping specialist machinery
  downstream is more important than standalone reuse; implementation ownership
  then moves to QSL, with TL retaining port review.
- **Implement both layers independently.** Rejected because it would create two
  producers and allow answers, witnesses, resource stops or proof strength to
  diverge.
