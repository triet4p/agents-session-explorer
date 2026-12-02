# Activity reporting details

All examples use a synthetic fixture index and explicit paths.

## 1. Project scope rows

```text
ase work project --index .\work\ase.index --omp-root .\fixture\omp --out .\work\rows.jsonl --json
ase analytics project --index .\work\ase.index --omp-root .\fixture\omp --out .\work\cost.jsonl --report .\work\cost.json --json
ase analytics project --summary --summary-limit 10 --index .\work\ase.index --json
```

`--omp-root` repeats and only narrows the recorded publication scope. When
files are skipped, pass `--skip-stale-files --batch-report REPORT.json`; keep
the report so a later reopen can account for the gaps. The summary form is
bounded and omits source paths; the default report shape is unchanged.

## 2. One session

```text
ase analytics session --session CHILD --index .\work\ase.index --out .\work\session.json --json
ase work session --session CHILD --leaf ENTRY_ID --index .\work\ase.index --generation GENERATION --out .\work\projection.json --json
```

Both are leaf-aware. Pin `--generation` when the caller already has one; a
stale locator exits 4.

## 3. Tree totals

```text
ase analytics tree --session ROOT --index .\work\ase.index --generation GENERATION --view scope-aware --out .\work\tree.json --json
```

The report composes the verified root and parent headers with totals, coverage,
exclusions, and reopen locators. `legacy` keeps the first view; `scope-aware`
reopens candidate headers and projects only verified descendants. Metadata
never proves membership, and unresolved candidates remain conservative.

## 4. Reopen the stored projection

```text
ase analytics reopen .\work\tree.json --index .\work\ase.index --json
ase work reopen .\work\projection.json --index .\work\ase.index --json
```

Reopen re-derives stored rows and checks the recorded digests on the pinned
index. A failed digest or missing generation means the report is not current
evidence; do not edit the JSON to make it pass.

## 5. Open a cited row

Rows and reports may carry locators. Reopen them with the same flags:

```text
ase open --event EVENT --selector "SELECTOR" --generation GENERATION --index .\work\ase.index --json
```

Only `verified_against_index_snapshot` with both hash checks is evidence.

## 6. Reporting shape

```text
Scope: <index, roots, time range, session or tree root>
Report: <command, output path, generation, digest>
Measures: stored cost / duration / clock union as reported, never repriced
Coverage: <complete, partial, skipped count, unresolved count>
Evidence: <verified opens for cited rows>
Limits: <gaps and unverified edges>
```

Do not merge a partial report with another scope to hide missing coverage, and
do not present fixture measurements as corpus behavior.
