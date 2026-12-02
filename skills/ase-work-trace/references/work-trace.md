# Work trace details

Synthetic examples use explicit indexes and fixture roots only.

## 1. Reopen the starting point

```text
ase open --event EVENT --selector "SELECTOR" --generation GENERATION --index .\work\ase.index --json --chain-args
ase chain session session:CHILD --index .\work\ase.index --generation GENERATION --json
```

`open --chain-args` emits `from-open` only after the block verifies. `chain
session` reports `root_verification` separately from link status. A parent flag
array appears only for one linked, header-verified target.

## 2. Resolve identities

```text
ase resolve session:CHILD --index .\work\ase.index --generation GENERATION --json
ase resolve task:TASK_TOKEN --index .\work\ase.index --json
```

- `session:` accepts an exact id inside one provider namespace or a lexical
  full-path equality. Ambiguous, self, relative, drive-relative, verbatim, and
  `//` forms stay `unlinked`.
- `--filename-candidates` adds basename candidates; it never creates a link.
- `task:` combines naming, markers, delegation, path, and dispatch signals.
  The result is not motif membership and carries no sample guarantee.

## 3. Project and compare work

```text
ase work project --index .\work\ase.index --omp-root .\fixture\omp --out .\work\rows.jsonl --json
ase work session --session CHILD --index .\work\ase.index --out .\work\session.json --json
ase work reopen .\work\session.json --index .\work\ase.index --json
ase work compare --projection .\work\rows.jsonl --reference .\work\sources.jsonl --out .\work\compare.json --json
ase work delta --task TASK_TOKEN --project PROJECT --before CHILD_A --after CHILD_B --out .\work\delta.json --json
```

`work project` uses the recorded publication roots; `--omp-root` only narrows
them. `--skip-stale-files` requires a reopenable `--batch-report`. `work
session` is leaf-aware and pins `--generation`. `work reopen` re-derives rows
and checks recorded digests. `work delta` accepts explicit attempts of one
dispatch-confirmed project/task and orders them by dispatch time.

## 4. Audit metadata

```text
ase audit naming --index .\work\ase.index --project PROJECT --json
ase audit delegation --index .\work\ase.index --filename-candidates --json
ase audit markers --index .\work\ase.index --json
```

These are metadata-only and read no raw prose. Markers are verified marker
observations, not task membership. Delegation links follow the same exact-id or
lexical-path rule as `resolve session:`.

## 5. Adapter observations

```text
ase adapter omp-stock --session CHILD --index .\work\ase.index --out .\work\claims.json --json
ase adapter omp-stock --reopen .\work\claims.json --json
ase adapter omp-stock labels --session CHILD --index .\work\ase.index --generation GENERATION --out .\work\labels.json --json
```

Claims stay advisory. Labels require a published generation and report fields
only; filename matches remain candidates. Reopen the same file on the same
generation instead of re-scanning to "confirm" an old observation.

## 6. Reporting shape

```text
Observed: <verified block/header or projected row>
Route: <verified parent edge, or unlinked reason>
Attempts: <task key, attempt ids, delta status>
Checks: generation, hashes, digest/reopen status
Limits: <ambiguous, unresolved, partial, or advisory-only observations>
```

Never upgrade an advisory claim into an assignment. Never infer membership from
a label, basename, directory name, or prose mention.
