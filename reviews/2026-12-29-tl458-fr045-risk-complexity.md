---
id: SR-641
title: Risk and complexity review of FR-045
type: SpecReview
analysis: risk-complexity
scope: "FR-045"
review_set: all
---

## Summary

The requirement bounds retained state and names cumulative and peak usage,
while leaving policy limits and transaction rollback with their existing owners.

### Review selection

- Scope: large (a persistent monitor can retain concurrent activations and state across arbitrary input length)
- Methods: base, ears-conformance, integrity, dependency, evidence, risk-complexity, scope-boundary, failure-domain, spec-object-review (direct)
- Reason: state growth, residual equivalence and checkpoint/replay boundaries can change behavior or resource stops.
- Skipped: security analysis (no new adversary or security mode); criterion-strength (the resource outcomes have exact owners and bounds).

The risk is bounded by FR-043 host-declared finite carry or explicit dynamic-growth ceiling. Equivalent residual sharing includes position, remaining intervals, binding, captures, occurrence and revision identity. The test matrix covers long prefixes, cancellation and resource stops without requiring a universal storage or speed number.

## Findings

| ID | Severity | Summary | Refs |
|---|---|---|---|
| FND-001 | low | No issues found | FR-045, FR-043, TC-210/211/215 |
