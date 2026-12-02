# Evidence commands

These commands build the index and turn coordinates into reopenable evidence.
They are local and read-only unless an explicit `--out`/`--index` says
otherwise.

### ase index

- Purpose: build the address layer and, optionally, the prose and tool
  postings layers from selected roots.
- Use when: no index exists for the approved scope, or the source changed.
- Minimal: `ase index --layer all --omp-root .\fixture\omp --codex-root .\fixture\codex --index .\work\ase.index`.
- Input/output: roots and index path in; publication status, generation,
  counts, source selection, and tool-layer fields out.
- Scope/side effects: writes the index at `--index` and may write sidecars
  beside it. Any source flag selects explicitly; with none, environment/home
  roots apply and are reported. `--tool-layer off` is the default; `contents`
  indexes allowlisted tool fields and needs explicit roots. Discovery does not
  follow links, and an explicit missing, unreadable, or reparse root is refused.

### ase show

- Purpose: reopen one indexed block, session, or file by locator and report its
  verification plus an ordinal window.
- Use when: a verified hit or resolver result needs neighbouring events or a
  compact view.
- Minimal: `ase show span:FILE:OFF:LEN --index .\work\ase.index --json`.
- Input/output: locator and optional ordinal/role/generation in; metadata and
  verification out. `--content` adds the raw field only after verification, and
  `--max-content-chars` bounds it.
- Scope/side effects: read-only; a stale `--generation` exits 4. The ordinal
  window re-derives no neighbouring event and is not a parent-graph proof.

### ase resolve

- Purpose: resolve a session id, span, or task token to indexed metadata.
- Use when: you have an identity token but not a verified locator.
- Minimal: `ase resolve task:TOKEN --index .\work\ase.index --json`.
- Input/output: one of `session:ID`, `span:FILE:OFF:LEN`, or `task:TOKEN` in;
  match status, subject, and evidence signals out.
- Scope/side effects: read-only. Session links require an exact id inside one
  provider namespace or lexical full-path equality; ambiguous, self, and
  unsupported path forms stay unlinked. A task assignment is not motif
  membership.

### ase verify

- Purpose: re-read pinned index spans, or reopen an evidence bundle.
- Use when: you need a coverage check of the index or trust a shared bundle.
- Minimal: `ase verify --all --index .\work\ase.index` or
  `ase verify .\share\bundle --json`.
- Input/output: index sample or bundle directory in; per-span or per-bundle
  checks out.
- Scope/side effects: read-only. `--all` and `--sample N` are exclusive; a
  positional directory selects bundle mode. Bundle verification checks identity
  and digests before any import.

### ase search

- Purpose: search derived prose postings for metadata-only hits.
- Use when: the question is about prose text rather than a tool field.
- Minimal: `ase search "SYNTHETIC TOKEN" --index .\work\ase.index --json --open-args`.
- Input/output: query in; generation, hit coordinates, and optional `open_args`
  out. No prose, snippet, query text, or source path is printed.
- Scope/side effects: read-only. `--text` is a human summary and excludes
  `--json`, `--open-args`, and `--explain`. A hit is unverified until `open`.

### ase search-tool

- Purpose: search the opt-in tool postings layer for tool names, statuses, and
  (in contents mode) allowlisted command/path/result text.
- Use when: the evidence is a tool call or result, not prose.
- Minimal: `ase search-tool "SYNTHETIC_CMD" --index .\work\ase.index --json`.
- Input/output: query in; hit coordinates, effective scope, and `open_args` out.
- Scope/side effects: read-only. Metadata mode does not index command/path/free
  text; zero hits there do not prove the contents were searched. A missing or
  mismatched layer exits 4 as `layer_unavailable`, never as zero hits.

### ase open

- Purpose: reopen one block by event and selector on a pinned generation.
- Use when: a search hit or chain result must become verified evidence.
- Minimal: `ase open --event EVENT --selector "SELECTOR" --generation GENERATION --index .\work\ase.index --json`.
- Input/output: locator in; status, generation, both hash checks, and freshness
  out.
- Scope/side effects: read-only. `--content` prints a field only after full-span
  verification. `--show-args` and `--chain-args` emit follow-up commands only
  after verification. A tool selector without a published tool layer exits 4.

### ase chain

- Purpose: group commands that follow a verified hit or session header.
- Use when: you need the parent route or advisory claims after a verified
  start.
- Minimal: `ase chain --help`.
- Input/output: prints the two child commands and their grammar.
- Scope/side effects: read-only; children carry the actual behavior.

### ase chain from-open

- Purpose: re-verify one pinned block and replay opt-in claims.
- Use when: you have a verified open locator and need the parent route/claims.
- Minimal: `ase chain from-open --event EVENT --selector "SELECTOR" --generation GENERATION --index .\work\ase.index --json`.
- Input/output: pinned locator and optional `--claims` file in; verification,
  parent route, and advisory claims out.
- Scope/side effects: read-only. It re-verifies the block, not session headers
  or the graph. Claims must come from the same generation and never create an
  assignment, dispatch, cohort, or work-delta membership.

### ase chain session

- Purpose: reopen a session header and report its parent route.
- Use when: the question starts from a session id rather than a block.
- Minimal: `ase chain session session:CHILD --index .\work\ase.index --generation GENERATION --json`.
- Input/output: session id in; header verification, `verified_root`, link
  status, and an emitted parent command out.
- Scope/side effects: read-only. Root verification is separate from link
  status; null, empty, or malformed parent values are not roots.

### ase shingle

- Purpose: locate indexed events by content hash or event number.
- Use when: you already have a hash/event and need its coordinates.
- Minimal: `ase shingle --event EVENT --index .\work\ase.index --json`.
- Input/output: hash or event in; indexed coordinates out, with no raw span or
  prose. `--index FILE` selects the publication; otherwise the active index
  applies.
- Scope/side effects: read-only; reports the pinned generation.

### ase audit

- Purpose: group read-only naming, delegation, and marker audits.
- Use when: you need metadata observations about recorded task signals.
- Minimal: `ase audit --help`.
- Input/output: prints the three child commands.
- Scope/side effects: read-only; the children are metadata-only.

### ase audit naming

- Purpose: audit recorded naming rules and their evidence.
- Use when: a task name may be supported by indexed naming rules.
- Minimal: `ase audit naming --index .\work\ase.index --project PROJECT --json`.
- Input/output: index and project filter in; naming observations out.
- Scope/side effects: metadata-only; no raw span, postings, or model call.

### ase audit delegation

- Purpose: audit recorded `parentSession` delegation links.
- Use when: checking whether recorded delegation supports a parent edge.
- Minimal: `ase audit delegation --index .\work\ase.index --filename-candidates --json`.
- Input/output: index in; linked/unlinked delegation observations and optional
  basename candidates out.
- Scope/side effects: metadata-only. Exact id or lexical full-path equality is
  required; relative, drive-relative, verbatim, and ambiguous `//` forms stay
  unlinked. Candidates never create a link.

### ase audit markers

- Purpose: audit verified prose markers without assigning identity.
- Use when: a marker may support a task, but membership must stay separate.
- Minimal: `ase audit markers --index .\work\ase.index --json`.
- Input/output: verified marker observations out.
- Scope/side effects: metadata-only; no task identity or membership is
  assigned.

### ase adapter

- Purpose: group OMP stock adapter claim and label commands.
- Use when: you need advisory OMP stock observations.
- Minimal: `ase adapter --help`.
- Input/output: prints `omp-stock` and its grammar.
- Scope/side effects: read-only; claims and labels remain advisory.

### ase adapter omp-stock

- Purpose: scan or reopen advisory OMP stock claims.
- Use when: an external claim file may describe a session.
- Minimal: `ase adapter omp-stock --session SESSION --index .\work\ase.index --out .\work\claims.json --json`.
- Input/output: session/file/all selection in; claims or reopened claim records
  out. `--reopen` reads a prior claims file.
- Scope/side effects: writes only the optional `--out`; `--no-sidecars` skips
  sidecar scans. Claims never become an assignment, link, or membership.
  `labels` adds published field observations.

### ase adapter omp-stock labels

- Purpose: observe published OMP label fields without linking.
- Use when: labels may be relevant but no identity or child link may be
  inferred.
- Minimal: `ase adapter omp-stock labels --session SESSION --index .\work\ase.index --generation GENERATION --json`.
- Input/output: published generation and selection in; field observations or a
  reopened label file out.
- Scope/side effects: read-only; requires a published generation. Filename
  matches are candidates and never create links or task identity.
