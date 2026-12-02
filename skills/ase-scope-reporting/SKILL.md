---
name: ase-scope-reporting
description: Use when reporting stored cost, duration, activity, errors, or coverage for a project, session, or session tree with ase. Covers analytics project/session/tree/reopen, work project rows, and reopening the pinned locators behind a report while separating stored cost from duration and clock union, partial coverage from zero, and verified tree edges from unresolved candidates.
---

# Report activity by scope

Reports are projections over one published index. A total is meaningful only
with its scope, stored basis, coverage, and the pins needed to reopen it.

## Workflow

1. **Fix the scope.** Use one explicit `--index`. For `project` commands the
   recorded publication roots set the scope; repeat `--omp-root` only to narrow
   it. No environment or home scope is filled in implicitly.
2. **Choose the projection.**
   - `analytics project` for stored cost/duration rows or a bounded `--summary`;
   - `analytics session` for one session leaf;
   - `analytics tree` for a verified root plus descendants and totals;
   - `work project` for turn and episode rows when the question is activity,
     not cost.
3. **Keep the report's pins.** Read the generation and digest from the report
   and reuse them. `analytics reopen` and `work reopen` re-derive stored rows
   and check those digests; do not substitute a fresh scan.
4. **Open before concluding.** When a row cites a block, reopen it with the
   emitted locator and accept it only as verified evidence.
5. **Separate the measures.** Stored cost is recorded data, not a repriced
   estimate. Duration and clock union are different measures. Do not add,
   convert, or extrapolate them unless the command already reports that total.
6. **State coverage.** `partial`, skipped files, unresolved branches, and
   unverified edges are gaps. A zero row with missing coverage is not zero
   activity. A batch report is required whenever files were skipped.
7. **Report conservatively.** Name the source index, generation, scope, and
   coverage. Do not include source paths, prose, or credentials by default.

## Stop conditions

- No published index for the approved scope: stop; do not fall back to a home
  or environment root.
- Stale generation, failed digest, or exit 4: the report is not current
  evidence.
- Unresolved tree candidates or ambiguous edges: keep them conservative; do
  not count them as verified descendants.

Command forms and report fields:
[activity reporting](references/activity-reporting.md).
