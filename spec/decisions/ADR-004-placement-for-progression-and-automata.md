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
  - target: ix://agent-ix/tl-mltl/FR-045
    type: realizes_requirement
---
# ADR-004: Choose placement for progression and automata

## Status

The 2026-12-28 decision selected AGPL host integration. The subsequent
TL-458 and TL-459 authority split places the executable discrete semantics
in Apache-licensed TL. The public program and shared carried-execution
interface are pending implementation and qualification.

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

The Apache-available `tl-mltl` package owns compilation from the original
prepared property, the versioned transition instructions, their interpreter
and their executable lowering. TL-458 and TL-459 share that instruction
contract and temporal reductions. TL-458 carries and reverses a live
binding's logical continuation. TL-459 adds property-machine traversal and
property acceptance through the same program. FR-043 and FR-044 specify
preparation and direct evaluation. [FR-045](../requirements/FR-045-execute-versioned-discrete-transition-programs.md)
specifies executable property programs. The TL-458 public instruction and
residual interface must settle before the shared program implementation is
released. A bounded-future residual alone qualifies only its admitted
fragment.

QSL owns the AGPL bridge's opt-in `progression` and `automata` host
bindings in `filament-mltl`. The bridge and its callers supply the original
activation, clock, capture, observation and resource authority. They own
checkpoint encoding, transaction scheduling, model product exploration,
host fairness, evidence and verdict settlement. They consume TL's released
public ports. TL reviews their compatibility and imports no Filament
types or fixtures. Backend layout and vector specializations preserve the
TL instruction semantics. Independent reconstruction remains a separate
check of the original inputs.

## Consequences

Release shared TL ports before the bridge binds them. TL's default build
and its named infinite-trace opt-in retain their current dependency
boundary. The bridge checks its default, progression-only, automata-only
and combined configurations under its isolated execution surface. No
configuration adds an implicit solver or runtime. Preserve outcomes, first
witnesses, resource stops and proof strength through migration. The project
owning consumer adoption validates actual generated-program consumption.
The placement authorizes no source or fixture transfer.

## Alternatives Considered

- **All executable reductions in the bridge.** This would leave standalone
  Apache consumers without the same executable semantics.
- **Move host bindings and product algorithms into TL.** These require
  authority held by the bridge and original consumers.
- **Independent executable representations for residuals and property
  traversal.** This would duplicate reductions and risk divergent ordered
  observations and stops.
