# Pattern and cohort details

Examples use synthetic fixture tokens and an explicit index.

## 1. Motif cohort

```text
ase motif "PROJECT|TASK" --index .\work\ase.index --json
ase motif "PROJECT|TASK" --tau 0.5 --k-min 1 --k-max 3 --null-permutations 200 --explain --json
```

- A `PROJECT|TASK` filter fixes the project before dispatch and admits only
  confirmed joins per attempt.
- A bare `TOKEN` stays ambiguous when two projects share it.
- Support counts contributing tasks, not raw occurrences.
- The null-permutation baseline is a hypothesis check; a correlation is not a
  cause.
- Naming, markers, paths, and claims never create membership.

## 2. Task signals

```text
ase resolve task:TASK_TOKEN --index .\work\ase.index --json --explain
```

The result reconciles naming, markers, delegation, path, and dispatch signals.
An assigned result is not motif membership and carries no sample guarantee.
Treat `--explain` output as the evidence trail.

## 3. Occurrence coordinates

```text
ase shingle --event EVENT --json
ase shingle --hash HASH --json
```

This reports indexed coordinates only: no raw span and no prose. Use it to
locate an event, then reopen the block with `ase open` on the same generation.

## 4. Adapter labels

```text
ase adapter omp-stock labels --session SESSION --index .\work\ase.index --generation GENERATION --out .\work\labels.json --json
ase adapter omp-stock labels --reopen .\work\labels.json --index .\work\ase.index --generation GENERATION --json
```

Labels require a published generation and report field observations only.
Filename matches are candidates; they never create a child link or task
identity. Reopen the same file on the same generation, not a fresh scan.

## 5. Reporting shape

```text
Cohort: <project/task filter, time range, index generation>
Result: <motif id or resolved task, support, settings>
Baseline: <null permutations, gap/band, explained assumptions>
Examples: <verified coordinates or "none verified">
Limits: <ambiguity, low support, correlation-only, fixture data>
```

Do not widen a cohort after seeing a result, count one occurrence as support,
or present fixture counts as real-corpus behavior.
