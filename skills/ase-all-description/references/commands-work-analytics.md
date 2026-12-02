# Work, analytics, and motif commands

These commands project or compare indexed work. They read the index they name
and write only an explicit `--out`/`--report` target.

### ase work

- Purpose: group projection, reopening, comparison, and delta commands.
- Use when: the question is what a session/task did, not just a single block.
- Minimal: `ase work --help`.
- Input/output: prints the five child commands.
- Scope/side effects: read-only until a child writes an `--out` path.

### ase work project

- Purpose: project selected journals into turn and episode rows.
- Use when: you need row-level activity for a scope.
- Minimal: `ase work project --index .\work\ase.index --omp-root .\fixture\omp --out .\work\rows.jsonl --json`.
- Input/output: index and narrowing roots in; JSONL rows and a summary out.
- Scope/side effects: journals come from the index; recorded publication roots
  set the scope and `--omp-root` only narrows it. `--skip-stale-files` requires
  a reopenable `--batch-report`; no environment/home source is read.

### ase work session

- Purpose: project one session leaf-aware into verified rows.
- Use when: one session's turns/episodes are needed.
- Minimal: `ase work session --session SESSION --index .\work\ase.index --generation GENERATION --out .\work\session.json --json`.
- Input/output: session/file and optional leaf in; verified projection out.
- Scope/side effects: read-only except `--out`; a stale generation exits 4.

### ase work reopen

- Purpose: re-derive a stored work projection or batch report.
- Use when: a report must be checked against its recorded digests.
- Minimal: `ase work reopen .\work\session.json --index .\work\ase.index --json`.
- Input/output: projection/batch JSON in; re-derived rows and checks out.
- Scope/side effects: read-only. It checks the pinned index; a changed source
  or generation fails instead of silently re-projecting.

### ase work compare

- Purpose: compare a projection against reference cost sources.
- Use when: stored projection cost must be compared with an explicit reference.
- Minimal: `ase work compare --projection .\work\rows.jsonl --reference .\work\sources.jsonl --out .\work\compare.json --json`.
- Input/output: projection and reference in; comparison report out.
- Scope/side effects: writes only `--out`; it does not reprice or fetch data.

### ase work delta

- Purpose: diff one task's explicit attempts before and after.
- Use when: two attempts of the same dispatch-confirmed task must be compared.
- Minimal: `ase work delta --task TOKEN --project PROJECT --before CHILD_A --after CHILD_B --out .\work\delta.json --json`.
- Input/output: task/project and two attempt session ids in; delta plus optional
  per-attempt projections out.
- Scope/side effects: writes only explicit outputs; attempts must be explicit
  and belong to one dispatch-confirmed project/task. Order follows dispatch
  time, not argument order.

### ase analytics

- Purpose: group stored cost and duration projections.
- Use when: the question is cost, duration, activity totals, or coverage.
- Minimal: `ase analytics --help`.
- Input/output: prints the four child commands.
- Scope/side effects: read-only until a child writes an output.

### ase analytics project

- Purpose: project stored cost and duration rows for a scope, or a bounded
  summary.
- Use when: you need project-wide stored cost/duration rather than one session.
- Minimal: `ase analytics project --index .\work\ase.index --omp-root .\fixture\omp --out .\work\cost.jsonl --report .\work\cost.json --json`.
- Input/output: index and narrowing roots in; rows/report or a bounded summary
  out. `--summary` omits source paths; `--summary-limit` bounds it.
- Scope/side effects: journals come from the index; recorded roots set scope
  and `--omp-root` only narrows it. `--skip-stale-files` requires a reopenable
  `--batch-report`. Stored cost is not repriced.

### ase analytics session

- Purpose: project one session's stored cost and duration.
- Use when: one session's stored measures are needed.
- Minimal: `ase analytics session --session SESSION --index .\work\ase.index --out .\work\session.json --json`.
- Input/output: session/file and optional leaf in; one row out.
- Scope/side effects: read-only except `--out`; no repricing.

### ase analytics tree

- Purpose: project a verified session tree with totals and coverage.
- Use when: a root session and its descendants need a scoped total.
- Minimal: `ase analytics tree --session ROOT --index .\work\ase.index --generation GENERATION --view scope-aware --out .\work\tree.json --json`.
- Input/output: pinned root in; root, verified descendants, totals, coverage,
  exclusions, and reopen locators out.
- Scope/side effects: read-only except `--out`. `legacy` keeps the first view;
  `scope-aware` reopens candidate headers and projects verified descendants.
  Metadata never proves membership; unresolved candidates stay conservative; a
  wrong pin exits 4.

### ase analytics reopen

- Purpose: reopen an analytics projection or batch report.
- Use when: a stored analytics result must be re-checked.
- Minimal: `ase analytics reopen .\work\tree.json --index .\work\ase.index --json`.
- Input/output: rows/batch JSON in; re-derived rows and digest checks out.
- Scope/side effects: read-only; checks the recorded digests on the pinned
  index.

### ase motif

- Purpose: find task motifs from dispatch-confirmed joins.
- Use when: estimating how far a repeated pattern reaches or finding examples.
- Minimal: `ase motif "PROJECT|TASK" --index .\work\ase.index --json`.
- Input/output: project/task/token filters and statistical flags in; motif
  cohort, support, and optional explanation out.
- Scope/side effects: read-only. A `PROJECT|TASK` filter runs before dispatch
  and admits only confirmed joins per attempt; a bare token stays ambiguous when
  projects share it. Naming, markers, paths, and claims never create
  membership. A correlation is not a cause, and fixture data is not a corpus
  measurement.
