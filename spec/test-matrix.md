---
id: TM-001
title: tl-mltl v0.1 test matrix
type: TestMatrix
relationships:
  - target: ix://agent-ix/tl-mltl/MRS-001
    type: covers
---

# tl-mltl v0.1 Test Matrix

## Verification Classification

Each acceptance criterion's `Verification` cell names its method from the Quoin
verification catalog, and the method is the classification:

- `property-based-testing`: a tagged test asserts the criterion over generated
  inputs (`proptest`) or over a systematically enumerated bounded domain (every
  trace up to a stated length, every window, every Boolean completion) against
  an independent oracle or direct semantics. Hand-picked input lists, however
  long, and tables that merely claim completeness are not property tests.
- `unit-testing`, `integration-testing`, `fuzzing`: example-only. Fixed inputs
  with expected outputs, or a bounded fuzz run, assert the criterion; no tagged
  property test does.
- `Inspection`: excluded from property testing. No active criterion uses it.
- Rows still `Test` with no tagged test (FR-008 through FR-010, FR-021 through
  FR-023, NFR-004, NFR-005, FR-020-AC-5) are planned, unbacked rows. They carry
  no classification until a test exists to classify. FR-020-AC-1, AC-2 and AC-4
  are property, backed by `tests/temporal_laws.rs` (seeded generated laws),
  `tests/finite_oracle.rs` (exhaustive and sampled sweeps against the oracle) and
  `tests/boundary_corpus.rs`; FR-020-AC-3 is example-only (seeded-fault
  controls).
- `Withdrawn`: FR-019-AC-1 and AC-2, FR-009-AC-6, FR-023-AC-5, and FR-029-AC-1 and AC-3.

The Measurement and Evaluation rows (`NFR-*-M-*`) are derived counts over the
criteria above and carry no classification of their own. Unit and property
tests that exist but are not yet tagged to a criterion (`tests/finite_oracle.rs`,
the `once`/`historically` properties in `tests/past_history.rs`) do not count
until tagged.

## Functional Requirement Coverage

| Functional Req | Acceptance Criteria | Test Cases | Status |
|---|---|---|---|
| FR-001 | FR-001-AC-1 through FR-001-AC-3 | TC-001 through TC-004 | ✅ covered |
| FR-002 | FR-002-AC-1 through FR-002-AC-3 | TC-005 through TC-008 | ✅ covered |
| FR-003 | FR-003-AC-1 through FR-003-AC-3 | TC-008 through TC-010, TC-032 | ✅ covered |
| FR-004 | FR-004-AC-1 through FR-004-AC-3 | TC-011 through TC-013 | ✅ covered |
| FR-005 | FR-005-AC-1 through FR-005-AC-4 | TC-014 through TC-016, TC-187 | ✅ covered |
| FR-007 | FR-007-AC-1 through FR-007-AC-5, FR-007-AC-7 through FR-007-AC-9 | TC-025 through TC-029, TC-031, TC-034, TC-035 | ✅ covered |
| FR-016 | FR-016-AC-1 through FR-016-AC-6 | TC-076 through TC-080 | ✅ covered |
| FR-017 | FR-017-AC-1 through FR-017-AC-3 | TC-081 through TC-083 | ✅ covered |
| FR-018 | FR-018-AC-1 through FR-018-AC-3 | TC-090 | ✅ implemented |
| FR-019 | FR-019-AC-1, FR-019-AC-2 | TC-085 | ⛔ retired — superseded by filament-mltl FR-002 (TL-180); TL-179 removed TC-085's backing test with `wire::observation` |
| FR-027 | FR-027-AC-1 through FR-027-AC-3 | TC-086, TC-138 | ✅ implemented |
| FR-028 | FR-028-AC-1 through FR-028-AC-3 | TC-087, TC-138, TC-139 | ✅ implemented |
| FR-029 | FR-029-AC-2 (FR-029-AC-1 and FR-029-AC-3 withdrawn) | TC-089, TC-140 | ✅ implemented |
| FR-044 | FR-044-AC-1 through FR-044-AC-11 | TC-188 through TC-206 | 🚧 planned |
| FR-045 | FR-045-AC-1 through FR-045-AC-10 | TC-207 through TC-216 | 🚧 planned |

FR-027 through FR-034 and TC-138 through TC-159 are detailed in
[TM-004](infinite-trace-test-matrix.md), the accepted TL-13 provider matrix.

## Stakeholder Requirement Coverage

| Stakeholder Req | Trace to US/FR | Test/Validation | Status |
|---|---|---|---|
| StR-001 | FR-001, FR-005, FR-016, FR-044 | TC-001, TC-002, TC-015, TC-076, TC-188 through TC-206 | 🚧 FR-044 planned |
| StR-002 | FR-002, FR-003, FR-004, FR-017 | TC-006, TC-009, TC-011, TC-081 | ✅ covered |
| StR-003 | FR-007 | TC-025 through TC-028, TC-031, TC-034 | ✅ covered |

## Non-Functional Requirement Coverage

| Non-Functional Req | Verification Method | Evidence/Test Cases | Status |
|---|---|---|---|
| NFR-001 | deterministic, digest, resource-limit, limit-edge, error-variant, and Miri tests | TC-003, TC-004, TC-006, TC-013, TC-025, TC-028, TC-029, TC-034, TC-175, TC-176, TC-177 | ✅ covered |
| NFR-002 | schema-negative tests and contextual identity checks | TC-012, TC-014, TC-016, TC-025, TC-028, TC-031, TC-034, TC-035, TC-082 | ✅ covered |
| NFR-006 | static Makefile/environment inspection, per-gate completion records, and declared/executed reconciliation | TC-130 through TC-137 | ✅ implemented |

## Test Case Summary

| Test ID | Title | Type | Priority | Traces To | Status |
|---|---|---|---|---|---|
| TC-001 | Evaluate Boolean and unary temporal primitives | Unit | P0 | FR-001-AC-1 | ✅ implemented |
| TC-002 | Evaluate Until, Release, nesting, and closed boundaries | Unit | P0 | FR-001-AC-1 | ✅ implemented |
| TC-003 | Preserve result identities and deterministic outcomes | Unit | P0 | FR-001-AC-2, NFR-001-AC-1 | ✅ implemented |
| TC-004 | Reject profile mismatch and work-limit exhaustion | Unit | P0 | FR-001-AC-3, NFR-001-AC-2 | ✅ implemented |
| TC-005 | Match shared-corpus horizon oracles | Integration | P0 | FR-002-AC-1 | ✅ implemented |
| TC-006 | Detect checked arithmetic/resource overflow | Unit | P0 | FR-002-AC-2, NFR-001-AC-2 | ✅ implemented |
| TC-007 | Retain horizon identities and units | Unit | P1 | FR-002-AC-3 | ✅ implemented |
| TC-008 | Match prefix decision deadlines | Unit | P0 | FR-002-AC-1, FR-003-AC-1 | ✅ implemented |
| TC-009 | Preserve pending and early decisive verdicts | Unit | P0 | FR-003-AC-1, FR-003-AC-3 | ✅ implemented |
| TC-010 | Make closed prefixes equal closed evaluation | Unit | P0 | FR-003-AC-2 | ✅ implemented |
| TC-011 | Emit stable supported monitor mapping | Unit | P0 | FR-004-AC-1 | ✅ implemented |
| TC-012 | Reject unsupported adapter inputs | Unit | P0 | FR-004-AC-2, NFR-002-AC-1 | ✅ implemented |
| TC-013 | Verify mapping identities and digests | Unit | P0 | FR-004-AC-3, NFR-001-AC-1 | ✅ implemented |
| TC-014 | Exercise deterministic CLI schemas | Integration | P0 | FR-005-AC-1, NFR-001-AC-1, NFR-002-AC-1 | ✅ implemented |
| TC-015 | Compare supported and non-conclusive differential cases | Integration | P0 | FR-005-AC-2, StR-001-VC-2 | ✅ implemented |
| TC-016 | Verify retained differential inputs and non-conclusive cases are complete | Integration | P0 | FR-005-AC-3, NFR-002-AC-2 | ✅ implemented |
| TC-025 | Bind shared signal/context identity and exact tl-mltl revision into contextual closed/prefix evaluation and horizon records | Integration | P0 | FR-007-AC-1, StR-003-VC-1, NFR-001-AC-1, NFR-002-AC-4 | ✅ implemented |
| TC-026 | Render exact valid non-reserved Boolean signal names in C2PO expressions and refuse every lexical, reserved, or unresolved name case without output | Unit | P0 | FR-007-AC-2, StR-003-VC-2 | ✅ implemented |
| TC-027 | Compare contextual external verdicts without executing a monitor and keep context/version mismatch, semantic mismatch, and non-conclusive states distinct | Integration | P0 | FR-007-AC-3, StR-003-VC-2 | ✅ implemented |
| TC-028 | Detect every independent catalog, context, semantic input, revision, expression, external identity, and outcome mutation through native digests or typed refusal | Unit | P0 | FR-007-AC-4, StR-003-VC-1, NFR-001-AC-1, NFR-002-AC-4 | ✅ implemented |
| TC-029 | Preserve existing context-free API/CLI behavior and exact v1 bytes while strictly round-tripping all contextual v2 native record families | Snapshot | P0 | FR-007-AC-5, NFR-001-AC-1 | ✅ implemented |
| TC-031 | Exercise the bounded overlay-response example with one shared named-signal catalog and requirement context across every contextual operation | Integration | P0 | FR-007-AC-7, StR-003-VC-1, NFR-002-AC-4 | ✅ implemented |
| TC-032 | Generate 512 bounded closed/prefix formula and trace inputs; closing the prefix agrees with closed evaluation | Property | P0 | FR-003-AC-2 | ✅ implemented |
| TC-034 | With all other inputs fixed, keep every contextual request and result identity invariant across absent, empty, and distinct valid diagnostic formula spans; retain those structural span differences and keep exact mapping formula bytes bound | Integration | P0 | FR-007-AC-8, StR-003-VC-1, NFR-001-AC-1, NFR-002-AC-4 | ✅ implemented |
| TC-035 | Refuse a structurally valid borrowed formula above the canonical tl-syntax document node limit with a typed contextual identity failure before operation work | Integration | P0 | FR-007-AC-9, NFR-002-AC-1 | ✅ implemented |
| TC-076 | For W and M over every window within [0,3], every two-proposition trace up to length 5, and verdict times 0 through 2, closed-trace verdicts of the tl-syntax-lowered graph equal an independent first-occurrence direct reference for plain, constant, repeated, nested, negated, and correlated operands | Integration | P0 | FR-016-AC-1 | ✅ implemented |
| TC-077 | Open-prefix verdicts of lowered W/M equal the exact continuation verdict and exercise pending, closed prefixes equal the closed direct reference, and progress along longer traces never retracts and decides at the horizon | Integration | P0 | FR-016-AC-2 | ✅ implemented |
| TC-078 | Lowered and directly constructed W/M horizon reports are equal under both profiles and match the direct lookahead at [0,0], [0,u32::MAX], [u32::MAX,u32::MAX], and nested maximum windows without wrapping | Integration | P0 | FR-016-AC-3 | ✅ implemented |
| TC-079 | Lowered W/M nodes, spans, and reports equal direct construction, share exact work, recursion, temporal-span, and time-overflow outcomes under both profiles, and respect the formula-v1 node budget boundary | Integration | P0 | FR-016-AC-4 | ✅ implemented |
| TC-080 | Eight wrong W/M expansions each disagree with the direct reference while the real lowering disagrees nowhere, and the evaluator source and lowered graphs contain no derived future vocabulary | Integration | P0 | FR-016-AC-5, FR-016-AC-6 | ✅ implemented |
| TC-081 | Every W/M corpus case lowers to its canonical document, and each online-prefix lowered graph yields a C2PO manifest identical to its direct canonical pair with no W or M token | Integration | P0 | FR-017-AC-1 | ✅ implemented |
| TC-082 | Every closed-trace W/M corpus case, lowered or direct, is refused for C2PO with no manifest, and every refused lowering yields its declared refusal code and no graph | Integration | P0 | FR-017-AC-2, NFR-002-AC-1 | ✅ implemented |
| TC-083 | tl-parse is not a dependency, exported manifests name no external tool and carry the non-qualification limitation, and no source names FRETish | Integration | P0 | FR-017-AC-3 | ✅ implemented |
| TC-085 | Bind QObs C00 and preserve temporal dispatch while refusing repair and query semantics | Integration | P0 | FR-019-AC-1, FR-019-AC-2 | ⛔ retired — FR-019 is superseded by filament-mltl FR-002 (TL-180); its test was removed with `tests/tc_084_temporal_owner_wire.rs` (TL-179) |
| TC-086 | Compare existing bounded API and golden bytes in default and feature-enabled builds | Integration | P0 | FR-027-AC-1, FR-027-AC-3 | ✅ implemented |
| TC-087 | Check feature-off capability absence and bounded result/CLI byte stability | Integration | P0 | FR-028-AC-1, FR-028-AC-3 | ✅ implemented |
| TC-088 | Inspect Linear dependency order and TL-215 acceptance gate before implementation or qualification | Inspection | P1 | FR-029-AC-1, FR-029-AC-3 | ⛔ retired — obsolete process gate: the dependency route it inspected is complete, and the feature-off `unsupported` behavior is covered by FR-028 (TC-087) |
| TC-089 | Bind infinite evidence to the exact provider, TL profile, graph and clock identities | Integration | P0 | FR-029-AC-2 | ✅ implemented |
| TC-090 | Confirm every retained TL-owned wire contract (`trace/v1`, `command/v1`, `position-history/v1`, `history-requirement/v1`, `past-evaluation/v1`) publishes immutable schema bytes/digest, strictly rejects malformed/noncanonical input under enforced `OwnerLimits`, and that removing the QObs-coupled request/result/mapping layer (TL-179) leaves existing future/past/CLI/legacy-mapping behavior unchanged | Integration | P1 | FR-018-AC-1, FR-018-AC-2, FR-018-AC-3 | ✅ implemented |
| TC-130 | Static inspector rejects each of `SHELL`, `.SHELLFLAGS`, `MAKEFLAGS`, `.ONESHELL:`, `.DEFAULT:`, `.IGNORE:`, `.SILENT:`, a `-`-prefixed recipe line, `\|\| true`/`\|\| :`, a stderr-to-`/dev/null` redirect, `$(eval`, a bare `;` command separator (including a quoted-value/trailing-comment MAKEFLAGS variation and a check-and-record chain), and a surface inside a recursively scanned `include`d file; a clean control and `for`/`while`/`if`/`case` control-flow semicolons are accepted without a false positive | Unit | P0 | NFR-006-AC-1 | ✅ implemented |
| TC-131 | Entry point invoked with `MAKEFLAGS` set to an `-i`/`-k`/`-S`-equivalent value, including a bundled short-flag token in both `ik` and `-ik` form, in the environment is refused before Make starts; a clean environment is not; `\|\| true` is detected wherever it appears on a recipe line, including immediately before a trailing `;` and further commands | Unit | P0 | NFR-006-AC-2 | ✅ implemented |
| TC-132 | Running each of the `ci` prerequisites individually against its real recipe writes exactly one completion record naming that gate and its exit status; a recipe forced to fail writes no record for that gate | Integration | P0 | NFR-006-AC-3 | ✅ implemented |
| TC-133 | Given a completion-record set missing one declared gate and carrying one record for an undeclared gate, the entry point reports both mismatches by name; given an exact match, it reports none | Integration | P0 | NFR-006-AC-4 | ✅ implemented |
| TC-134 | A completion record deleted after being written, and one rewritten with a run-id preceding the evaluated run, are each treated as absent by reconciliation | Integration | P0 | NFR-006-AC-5 | ✅ implemented |
| TC-135 | The entry point run against a `.IGNORE:`-prepended copy of the real Makefile, a skeleton Makefile with every recipe replaced by a failing stub, and a recipe line joining a failing check and the completion-record call with a bare `;`, each exits non-zero with a named violation — the direct reproduction of the tracked measurement in TL-65/`agent-ix/tl-mltl#14` | Integration | P0 | NFR-006-AC-6 | ✅ implemented |
| TC-136 | The entry point run against an unmodified fixture Makefile with a clean environment and every gate passing, including ordinary shell control-flow semicolons, exits zero with no violation reported | Integration | P0 | NFR-006-AC-7 | ✅ implemented |
| TC-137 | Inspect README, CLAUDE.md, and `.github/workflows/*.yml` for every reference to running the full local gate set; each names the entry point (`make guarded-ci`), not a bare `make ci` | Integration | P1 | NFR-006-AC-8 | ✅ implemented |
| TC-175 | For every limit in the NFR-001 Limit Register, a value equal to the limit is accepted and a value one past it is refused with the typed error named in the register; the native run uses the production value, private and `pub(crate)` limits are tested in their defining module | Unit | P0 | NFR-001-AC-3 | ✅ implemented |
| TC-176 | Produce every variant of every public error and error-code enumeration by at least one test that matches the variant; a variant no reachable input produces is removed in the same change | Unit | P0 | NFR-001-AC-4 | ✅ implemented |
| TC-177 | Run the unit and property suites under Miri on the pinned nightly named in the Makefile with the recorded flags and reduced property case counts, heavy limits lowered as the Limit Register states, and observe no undefined-behavior report | Unit | P0 | NFR-001-AC-5 | ✅ implemented |
| TC-187 | Emit evaluation records for the true, false and pending fixtures and compare them to the evaluator, the request file and the checked-in record schema; a removed or renamed field fails | Integration | P0 | FR-005-AC-4 | ✅ implemented |
| TC-188 | Compare one-anchor and ordered multi-anchor evaluation at origin and interior anchors against an independent direct word evaluator; cover repeated/empty anchor lists, exact result order, shared-limit stop-prefix attribution, retained completed results, whole-sequence invalid-anchor prevalidation, and an invalid interior anchor after an earlier would-stop anchor | Property | P0 | FR-044-AC-1 | 🚧 planned |
| TC-189 | Enumerate nested future, past and mixed formulas over inclusive intervals, checking nonzero guards, origin extension, cutoff refusal, Y at origin, and exact W/M lowering against independent definitions | Property | P0 | FR-044-AC-2 | 🚧 planned |
| TC-190 | Compare closed/open event and sample words through silent positions, progress without event rows, origin/each activation, unknown future, false-extension closure, first-failure ordering, and `F[0,) p` at origin with `p` true at the first observed position, without liveness settlement; with exactly one stored row and `p=true` in all modes, check `G[1,1]p` as false for closed false extension, pending on the open prefix, and true only on an already-admitted true-stutter lasso | Property | P0 | FR-044-AC-3 | 🚧 planned |
| TC-191 | Compare positional and counted interval evaluation with independent edge-distance vectors, including uncounted positions, zero-count loops, counted loops, and the closing edge | Property | P0 | FR-044-AC-4 | 🚧 planned |
| TC-192 | Compare profile-bound infinite-prefix outcomes, FR-033 settlement, lasso past transients/fixed points, common partial-cell completions including correlated `p or not p`, and fair projections with independent semantics | Property | P0 | FR-044-AC-5 | 🚧 planned |
| TC-193 | Check every activation and first failure across 120 finite words and 102 lasso decompositions by comparing production `evaluate_at` and `evaluate_all` separately to both independent native and development-only oracles; use `evaluate_closed_trace_v1` and `evaluate_origin_complete` instead of legacy clipping; require constructor-independent vectors and zero-guard/clipping mutations to fail | Property | P0 | FR-044-AC-6 | 🚧 planned |
| TC-194 | Compare the two `mltl_differential.rs` suites for TC-2604/3024 and verify mixed export remains refused under FR-932 | Integration | P0 | FR-044-AC-7 | 🚧 planned |
| TC-195 | Exercise all existing finite, prefix, past, and infinite entry points through the shared evaluator and compare profile, result, and refusal behavior to their prior contracts | Integration | P0 | FR-044-AC-8 | 🚧 planned |
| TC-196 | Submit anchors outside each admitted binding domain, including an invalid interior anchor after an earlier would-stop anchor, and observe first-invalid typed refusal before any atom read or partial result | Unit | P0 | FR-044-AC-9 | 🚧 planned |
| TC-197 | Compare TL and current FSL on their same supported semantics and outputs including cold preparation; measure cold/warm scaling across word length, formula DAG size, repeated subformulas, ambiguous cells, and anchor count; reconcile charged work, decoding, materialization, cancellation, and peak scratch, and disposition each reported phase regression before promotion | Benchmark | P0 | FR-044-AC-10 | 🚧 planned |
| TC-198 | On a one-row self-loop with p=true, evaluate `O[2,2]p` at logical visits 0, 1, and 2 and assert false, false, true; retain distinct transient visit identities until the past value reaches its periodic recurrence | Property | P0 | FR-044-AC-5 | 🚧 planned |
| TC-199 | Use zero-count edges with distinct positions tied at one counted distance; verify U and S guard ranges and earliest witness by traversal order, then verify R/T Boolean duals on the same vectors | Property | P0 | FR-044-AC-2 | 🚧 planned |
| TC-200 | For FR-327-corresponding reads, record the complete required callback order against the FR-043 prepared atom order for an all-Boolean fast-shortcut case and a case where a later Undefined has FR-327 precedence; assert synthetic positions invoke no callback and no shortcut skips required reads | Unit | P0 | FR-044-AC-11 | 🚧 planned |
| TC-201 | Bind only the route-owned diagnostic-poll, direct word-evaluation work, and completion-enumeration limits independently at exact-bound and one-over-bound values; verify each typed stop names its own limit, does not charge the denied operation, and preserves earlier batch results. Do not map explored model-state or reached automaton-state counts onto these evaluator budgets. | Property | P0 | FR-044-AC-10 | 🚧 planned |
| TC-202 | With one shared batch allowance, exhaust each stop class at an interior anchor and verify exact stop identity, no later evaluation, and retained completed-prefix results; compare to serial `evaluate_at` using one preparation, the identical batch-local memo/cache state and lifetime, canonical charge-before-lookup checkpoints, and the same poll sequence | Property | P0 | FR-044-AC-1 | 🚧 planned |
| TC-203 | Verify the ordered tie rule on distinct same-distance future and past positions with an earlier and later U/S witness and intervening false left guard; assert the first candidate's outcome and its R/T dual | Property | P0 | FR-044-AC-2 | 🚧 planned |
| TC-204 | For origin-complete past, check primitive Y at origin equals FR-042's `Once[1,1]` including pre-origin false extension; compare Boolean nests and both positional and counted clocks | Property | P0 | FR-044-AC-2 | 🚧 planned |
| TC-205 | On each lasso prefix/stem/loop shape, compare first loop visits with their settled periodic values for O/H/S/T; assert no loop-row deduplication erases a distinct transient before recurrence | Property | P0 | FR-044-AC-5 | 🚧 planned |
| TC-206 | Compare `evaluate_all` with serial `evaluate_at` dispatch against the same prepared plan and batch-local memo state in both cold and warm cache states; place the work ceiling at successive canonical checkpoints and require identical exact stop anchor, charged prefix, and retained results regardless of cache hits | Property | P0 | FR-044-AC-1 | 🚧 planned |
| TC-207 | Exercise `start` with and without host-supplied origin activation, one-row `advance`, progress-only `progress`, and explicit closed/open/lasso `finish`; assert each operation's row, activation, and settlement effects are distinct | Property | P0 | FR-045-AC-1 | 🚧 planned |
| TC-208 | After every accepted observation, silent row, progress assertion, closure, interruption, and resume, compare carried results to FR-044 batch evaluation on that exact prefix, including ordered activations, support, reasons, first/later breach, and closure state | Integration | P0 | FR-045-AC-2 | 🚧 planned |
| TC-209 | Run overlapping A and B windows `[1,2]` with distinct captures, acknowledge B before A, and verify per-activation support/results and first/later breach; equal residual text with unequal captures or trigger identity stays separate, while truly equal residuals share work with the earliest representative retained | Property | P0 | FR-045-AC-3 | 🚧 planned |
| TC-210 | Feed a long prefix whose input length exceeds the live past-carry bound while active history stays within the declared finite bound; verify unbounded obligations use exact accumulators, discarded positions are not read again, every FR-043 cumulative usage field is exact, and each peak footprint matches retained state | Property | P0 | FR-045-AC-4 | 🚧 planned |
| TC-211 | Inject cancellation, unavailable values, corrupt identity, stale observation revision, and each resource refusal into start, advance, progress, and finish; verify prior state, earlier results, cumulative counters, and peak storage are unchanged and the first typed stop is retained | Property | P0 | FR-045-AC-5 | 🚧 planned |
| TC-212 | Emit and resume the FSL-owned `filament.monitor-state/5` checkpoint and read a supported `/4` checkpoint; compare carried results, identity, capture state, past buffers, progress, closure, usage, and settled breaches. Verify invalid package/clause-list forks and changed helper/formula refusals under FSL FR-643-AC-4/17 without changing those wire contracts | Integration | P0 | FR-045-AC-6 | 🚧 planned |
| TC-213 | Exercise tied timestamps, missing/conflicting cells, and authenticated correction chains; verify host authority, required rollback/replay, stale-input refusal, and no TL reread of discarded input | Integration | P0 | FR-045-AC-7 | 🚧 planned |
| TC-214 | Compare existing window and timed adapter controls to their pre-carried results; ensure discrete carry adds no dense-time guard, inferred timestamp, or changed timed refusal | Integration | P0 | FR-045-AC-8 | 🚧 planned |
| TC-215 | Through the production adapter, record preparation separately from advance/progress/finish latency, all named cumulative and peak usage fields, retained carry and storage, rollback and resume cost; report mismatches and resource-stop deltas without asserting a universal speedup | Benchmark | P0 | FR-045-AC-9 | 🚧 planned |
| TC-216 | Trace a discrete `MonitorSession` observation through the FSL adapter and verify one TL carried-evaluation call supplies formula progression while FSL owns admission, captures, transaction, checkpoint, and settlement; reject evidence of a second FSL residual/past evaluation for the same input | Integration | P0 | FR-045-AC-10 | 🚧 planned |
