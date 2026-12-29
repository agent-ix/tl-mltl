---
id: TC-220
title: "Qualify Apache TL discrete transition programs"
type: TC
relationships:
  - target: ix://agent-ix/tl-mltl/FR-045
    type: verifies
---
# TC-220: Qualify Apache TL discrete transition programs

## Description

Compare the actual interpreter and supported executable lowerings with
independent direct equations and independent small-product enumeration on
standalone Apache TL fixtures. The oracles read the original graphs, words,
count markers and activation inputs without using generated code, program
instructions, memo tables, state numbering or producer marks. Record
FR-044 direct-evaluator agreement as a separate compatibility check.
Use the released shared instruction contract once TL-458 has settled it.

## Test Procedure

1. Compile one prepared property and bind two uses with equal atom
   prefixes and distinct original identities. Confirm that the interpreter,
   property traversal and the TL-458 carried path actually dispatch the
   same program instructions on their common admitted fragment. Exercise
   eviction, authenticated restore and suffix progress where carry is
   supported. Observe exact support and decisive position after restore,
   with no historical reads. Substitute a separately admitted structurally
   equal property, a foreign state, an unsupported program version and an
   unsupported lowering target separately. Require a typed refusal and
   zero host reads or newly published state for each case.
2. Enumerate short finite words, their prefixes, and stem/loop
   decompositions, including past transients before recurrence, inclusive
   endpoints, a nonzero lower guard, a counted closing edge, and an
   uncounted edge at the upper endpoint. Use `Future[1,1] p` at position
   0 on a closed three-position word. The edge from 0 to 1 is uncounted,
   the edge from 1 to 2 is counted, and `p` is true at 1 and false at
   both other positions. Positional mode is true with decisive position
   1. Counted mode is false because position 2 is the only real visit at
   distance one, and closed extension supplies no true value. Check both
   the direct oracle and executable paths, including the TL-458
   positional carry case after eviction. Separate real terminal stutter,
   synthetic false extension and the open history cutoff. Use correlated
   missing and conflicting keys, including repeated `p or not p`.
   Instrument required read order. Put a failing guard and a failing atom
   at the same real activation and require the guard's original cause and
   zero atom calls at that position. With a defined guard, require every
   original atom read. Check no activation or atom read on synthetic
   extension. Compare the complete possibilities, support, reason and
   first decisive position where exposed.
3. Enumerate small independent model products with distinct disjuncts,
   inactive and overlapping guards, deadlock, and stutter with a counted
   exit. Compare every ordered successor and mark, the first rejecting
   safety prefix, and liveness recurrence for an unmet least fixed point
   on a zero-count loop. Keep property marks, host activation and supplied
   host fairness distinct. Exercise `PastOverFuture`, 63, 64 and 65 atom
   inputs, and the bounded-lasso refusal against the checked protocol
   zero-count exception. Admit the matching host-issued eligibility for
   an all-zero counted-mode loop. On the same edges, omit eligibility,
   substitute eligibility from a distinct binding or loop, and try an
   ordinary model or observed lasso. Separately set only the closing
   edge's count bit with otherwise matching eligibility. Require the
   original typed refusal in each case. Mutate one active successor away, add an
   inactive one, change a guard bound by one, and remove, reorder or
   substitute an acceptance set. Require the independent checks to fail
   each mutation.
4. For work, guard expansion, reached states, storage, and each other
   applicable limit, determine demand independently from the ordered
   control and run immediately below, at and above it. Compare the first
   stop and original locus, setting, bound and attempted amount, and the
   admitted output prefix and committed use. Interrupt at an atom, guard
   expansion and pre-insertion checkpoint, then retry from the original
   committed state. A stopped attempt publishes no partial state or marks.
5. Inspect each supported lowering's consumed program version, property
   and instruction range. Substitute a stale program, a different property
   and an incorrect range separately and require the binding check to
   fail. Run default and upstream opt-in consumers with the same original
   TL type identities. Check the dependency graphs for absence of Filament
   and implicit solver or runtime dependencies.

## Expected Results

The original program is shared by the supported routes and matches the
independent oracles, including ordered first failures, witnesses and
property acceptance. Scope and version substitution, graph and acceptance
mutations, and mismatched lowering handoffs fail. Resource stops preserve
committed state and ordered results. A bounded-future carried control,
unsupported fallback, weaker result or timeout supplies no qualification
for the general program.
