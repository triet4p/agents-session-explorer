---
name: ase-pattern-cohort
description: Use when estimating how far a repeated operation or pattern reaches, finding concrete examples, or comparing cohorts with ase. Covers resolve, shingle, motif, adapter omp-stock labels, and opening each occurrence while reporting cohort, support, baseline assumptions, and the difference between correlation, advisory claims, and dispatch-confirmed membership.
---

# Check patterns and cohorts

A motif or cohort result describes a bounded sample. It does not prove a task
identity, a cause, or that every matching occurrence was found.

## Workflow

1. **Define the cohort.** State the index, project scope, task key, and query
   filters. Use a full `PROJECT|TASK` filter when two projects could share a
   token; quote `|` in PowerShell.
2. **Run the scan.**
   - `ase motif` for dispatch-confirmed task motifs;
   - `ase resolve task:` for one task token's signals;
   - `ase shingle` to locate an indexed event by content hash or event number;
   - `ase adapter omp-stock labels` for field observations on one generation.
3. **Read support and assumptions.** Report the number of contributing tasks,
   gap and substitution settings, null-permutation baseline, and any `--explain`
   detail. A low support count or a missing baseline is a limit, not a finding.
4. **Open occurrences before quoting them.** Keep each occurrence's pin. A
   motif sample is a set of verified coordinates only after reopening.
5. **Keep categories separate.** Correlation is not cause. Claims and labels
   are observations. Only dispatch-confirmed joins create motif membership;
   naming, markers, paths, and claims never do.
6. **Report bounded conclusions.** State the cohort, support, baseline, and
   what the result cannot establish.

## Stop conditions

- Stale generation or exit 4: re-run the query on the current publication; do
  not mix generations.
- A bare token that two projects share: stay ambiguous; ask for the project.
- Adapter output without a published generation, or unverified occurrences:
  report the gap instead of a count.
- A cohort drawn from synthetic fixtures: label the measurement as fixture
  data, not corpus behavior.

Command forms:
[pattern and cohort details](references/pattern-cohort.md).
