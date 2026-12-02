# Fixture and benchmark commands

Everything here is synthetic or a bounded read-only measurement. Fixture
commands write only below `--out`; benchmark commands read the index they name
and write nothing. Measurements do not represent a real corpus.

### ase fixture

- Purpose: write synthetic OMP and Codex journals.
- Use when: a workflow must be reproduced without real sessions.
- Minimal: `ase fixture --out .\work\fixture`.
- Input/output: output directory in; synthetic OMP/Codex journals out.
- Scope/side effects: writes only below `--out`; no real journal is read.

### ase fixture-address

- Purpose: write synthetic address-layer journals.
- Use when: index/address behavior needs a synthetic source.
- Minimal: `ase fixture-address --out .\work\fixture`.
- Input/output: synthetic address-layer journals out.
- Scope/side effects: writes only below `--out`.

### ase fixture-roots

- Purpose: write synthetic multi-root layouts for explicit root selection.
- Use when: testing that `--omp-root`/`--codex-root` selection is explicit.
- Minimal: `ase fixture-roots --out .\work\fixture`.
- Input/output: multiple synthetic roots out.
- Scope/side effects: writes only below `--out`; no environment roots are read.

### ase fixture-tool

- Purpose: write synthetic tool calls and results.
- Use when: exercising tool postings, `search-tool`, or tool selectors.
- Minimal: `ase fixture-tool --out .\work\fixture`.
- Input/output: synthetic tool-call journals out.
- Scope/side effects: writes only below `--out`.

### ase fixture-ordinal

- Purpose: write synthetic journals for ordinal navigation windows.
- Use when: testing `show`/`open` ordinal behavior.
- Minimal: `ase fixture-ordinal --out .\work\fixture`.
- Input/output: synthetic journals out.
- Scope/side effects: writes only below `--out`.

### ase fixture-naming

- Purpose: write synthetic naming cases.
- Use when: testing `audit naming`/resolution signals.
- Minimal: `ase fixture-naming --out .\work\fixture`.
- Input/output: synthetic cases out.
- Scope/side effects: writes only below `--out`; no real journal.

### ase fixture-delegation

- Purpose: write synthetic delegation cases.
- Use when: testing exact-id and path-form delegation links.
- Minimal: `ase fixture-delegation --out .\work\fixture`.
- Input/output: synthetic delegation cases out.
- Scope/side effects: writes only below `--out`.

### ase fixture-markers

- Purpose: write synthetic marker cases.
- Use when: testing `audit markers`.
- Minimal: `ase fixture-markers --out .\work\fixture`.
- Input/output: synthetic marker cases out.
- Scope/side effects: writes only below `--out`.

### ase fixture-resolve

- Purpose: write synthetic resolver cases.
- Use when: testing `resolve` outcomes and ambiguity.
- Minimal: `ase fixture-resolve --out .\work\fixture`.
- Input/output: synthetic resolver cases out.
- Scope/side effects: writes only below `--out`.

### ase fixture-dispatch

- Purpose: write synthetic dispatch cases.
- Use when: testing task dispatch/join evidence and ambiguity.
- Minimal: `ase fixture-dispatch --out .\work\fixture`.
- Input/output: synthetic dispatch cases out.
- Scope/side effects: writes only below `--out`.

### ase fixture-delta

- Purpose: write synthetic work-delta cases.
- Use when: testing `work delta` attempt comparison.
- Minimal: `ase fixture-delta --out .\work\fixture`.
- Input/output: synthetic delta cases out.
- Scope/side effects: writes only below `--out`.

### ase fixture-analytics

- Purpose: write synthetic analytics fixtures with stored cost, duration/clock
  union, and coverage.
- Use when: testing `analytics` or reopen behavior.
- Minimal: `ase fixture-analytics --out .\work\fixture`.
- Input/output: synthetic analytics journals out.
- Scope/side effects: writes only below `--out`; no repricing and no `stats.db`
  dependency.

### ase fixture-adapter

- Purpose: write synthetic adapter fixtures.
- Use when: testing advisory claims and label views.
- Minimal: `ase fixture-adapter --out .\work\fixture --parents 2`.
- Input/output: synthetic parent/child journals out; `--parents` defaults to 1.
- Scope/side effects: writes only below `--out`; claims stay advisory and do not
  change resolver or motif membership.

### ase fixture-motif

- Purpose: write synthetic motif fixtures.
- Use when: testing `motif` cohorts offline.
- Minimal: `ase fixture-motif --out .\work\fixture`.
- Input/output: synthetic motif journals out.
- Scope/side effects: writes only below `--out`.

### ase fixture-chain

- Purpose: write two explicit OMP roots plus one Codex chain fixture.
- Use when: testing verified hit → parent → claim routes.
- Minimal: `ase fixture-chain --out .\work\fixture`.
- Input/output: synthetic roots with tool/prose tokens, parent/child links, and
  conflicting claims out.
- Scope/side effects: writes only below `--out`; all identifiers are synthetic.

### ase fixture-tree

- Purpose: write synthetic session-tree fixtures.
- Use when: testing `analytics tree` totals, coverage, and unresolved edges.
- Minimal: `ase fixture-tree --out .\work\fixture`.
- Input/output: synthetic trees with scoped/unresolved branches, ambiguous
  edges, self/cycle cases, and canaries out.
- Scope/side effects: writes only below `--out`.

### ase bench-show

- Purpose: time indexed block reopening on synthetic selections.
- Use when: a read-only reopen timing check is explicitly requested.
- Minimal: `ase bench-show --n 100 --seed 1 --index .\work\ase.index --json`.
- Input/output: timing samples out; no source write.
- Scope/side effects: read-only. Numbers are a synthetic measurement, not a
  corpus performance claim.

### ase bench-search

- Purpose: time derived search over fixed synthetic probes.
- Use when: a read-only search timing check is explicitly requested.
- Minimal: `ase bench-search --n 100 --top-k 10 --index .\work\ase.index --json`.
- Input/output: timing samples out; no source write.
- Scope/side effects: read-only. `--source` selects the probe source; numbers
  are synthetic.
