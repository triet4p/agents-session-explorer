# `ase` user guide

This guide collects detailed usage and release notes retained from the former
product README. For the current safe entry path, see the repository
[README](../README.md). Release-specific asset availability, runtime requirements
and verification scope belong to the corresponding release page and versioned
README; this guide does not extend those claims to other builds.

`ase` is a local, read-only index over OMP and Codex session journals. It records
*where* an observation came from — file, byte span, event, selector and generation —
and answers search, navigation and evidence questions without sending your session
text anywhere. The index has two layers: an address layer over raw journal bytes and
an optional derived search layer. Every search hit can be reopened against the raw
bytes it was built from, and an edited source is reported as `unverified` instead of
silently trusted.

Resolving task identity, projecting turns/episodes, comparing attempts, motif
analysis, evidence-bundle export/verify, and the optional offline `judge` layer all
reuse the same reopenable evidence. No query path calls a model. `ase judge` and
`ase llm` are the only model-related commands, and they are explicit opt-in.

## Download (Windows x64)

* Release information: [`v0.13.1`](https://github.com/triet4p/agents-session-explorer/releases/tag/v0.13.1). The versioned release page is authoritative for release details and available assets.
* Earlier releases: [`v0.13.0`](https://github.com/triet4p/agents-session-explorer/releases/tag/v0.13.0), [`v0.12.0`](https://github.com/triet4p/agents-session-explorer/releases/tag/v0.12.0), [`v0.11.0`](https://github.com/triet4p/agents-session-explorer/releases/tag/v0.11.0), [`v0.10.1`](https://github.com/triet4p/agents-session-explorer/releases/tag/v0.10.1) (documentation and version-metadata patch) and [`v0.10.0`](https://github.com/triet4p/agents-session-explorer/releases/tag/v0.10.0), with `ase-0.10.0-windows-x64.zip`; none contains this snapshot's behavior changes.

| Asset | Contents |
|---|---|
| [`ase-0.13.1-windows-x64.zip`](https://github.com/triet4p/agents-session-explorer/releases/download/v0.13.1/ase-0.13.1-windows-x64.zip) | `ase.exe`, `README.md`, `LICENSE`, `THIRD_PARTY_NOTICES.txt` |
| [`SHA256SUMS.txt`](https://github.com/triet4p/agents-session-explorer/releases/download/v0.13.1/SHA256SUMS.txt) | SHA-256 of the archive and its members |

Use the version-matched archive and checksum from the
[v0.13.1 release page](https://github.com/triet4p/agents-session-explorer/releases/tag/v0.13.1).
Verify the archive SHA-256 before extraction; a matching digest proves byte
equality with the referenced bytes, not publisher identity. The earlier `v0.10.1`,
`v0.10.0` and `v0.7.0` archives remain on their own release pages; `v0.7.0`
predates the project `LICENSE` and the `--text` modes.

The fix changes JSON float parsing, not the report schema, serialization or
digest validation. Existing `v0.13.0` analytics batch reports are expected to
remain readable without migration: synthetic complete and partial reports
reopened successfully, but no stored real report was opened. The index schema
and version are unchanged. Runtime requirements and unsigned-status information
below are scoped to the published `v0.12.0` binary.

Requirements:

- Windows 10 or 11, x64. This is the tested platform boundary; Windows Server,
  Windows 10, ARM64 and 32-bit Windows were not tested.
- Microsoft Visual C++ 2015–2022 Redistributable (x64), which provides
  `VCRUNTIME140.dll`. It is not bundled in the archive. Install it from Microsoft's
  official `https://aka.ms/vc14/vc_redist.x64.exe` page if `ase.exe` fails to start.
- No Rust, Cargo, Git, Visual Studio, Windows SDK or source checkout is needed to
  run the binary.

**The published `v0.12.0` binary is unsigned.** Windows SmartScreen may warn on
first run. If it does, do not disable or bypass the protection; verify the
SHA-256 first, and decide for yourself whether your policy allows an unsigned
build. A hash match proves only that the bytes equal the published reference,
not who produced them.

### Verify, extract and run

```powershell
$zip = Join-Path $HOME 'Downloads\ase-0.13.1-windows-x64.zip'
$sums = Join-Path $HOME 'Downloads\SHA256SUMS.txt'   # download both assets from the v0.13.1 release page

$expected = ((Get-Content -LiteralPath $sums | Select-String 'ase-0.13.1-windows-x64.zip').Line -split '\s+')[0]
$actual   = ((certutil -hashfile $zip SHA256)[1] -replace ' ', '').ToLowerInvariant()
if ($actual -ne $expected.ToLowerInvariant()) {
    throw "STOP: archive SHA-256 mismatch. Do not extract or run."
}

$dest = Join-Path $HOME 'ase-0.13.1'
New-Item -ItemType Directory -Path $dest | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zipFile = [System.IO.Compression.ZipFile]::OpenRead($zip)
try {
    foreach ($entry in $zipFile.Entries) {
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile(
            $entry, (Join-Path $dest $entry.FullName), $false)
    }
}
finally { $zipFile.Dispose() }

$ase  = Join-Path $dest 'ase.exe'
& $ase --help
if ($LASTEXITCODE -ne 0) { throw 'ase --help failed' }
& $ase --version   # expect 0.13.1
```

There is no installer: extraction creates or changes nothing outside the destination
directory, and `ase` does not modify `PATH`, the registry or a service. The snippet
uses the .NET ZIP API because `Expand-Archive` fails on some Windows PowerShell 5.1
builds; it performs the same fresh-directory extraction with no overwrite. To remove
it, delete that directory and any index directory you created; see
[Uninstall](#uninstall).

`certutil -hashfile` is used because it ships with Windows and does not depend on
optional PowerShell modules. Compare the digest before extracting anything.

## Quick start

The commands below create a synthetic fixture and index only that fixture through
explicit roots. They do not read your real session directories.

```powershell
$work    = Join-Path $HOME 'ase-quickstart'
$fixture = Join-Path $work 'fixture'
$index   = Join-Path $work 'ase.index'
New-Item -ItemType Directory -Force -Path $work | Out-Null

# 1. Synthetic OMP + Codex journals (writes only below --out)
& $ase fixture --out $fixture

# 2. Index with BOTH roots named explicitly
& $ase index --layer all `
    --omp-root   (Join-Path $fixture 'omp') `
    --codex-root (Join-Path $fixture 'codex') `
    --index $index --json

# 3. Search returns metadata and ready-to-use open flags
$result = & $ase search 'SYNTHETIC USER TOKEN' --index $index --json --open-args | ConvertFrom-Json
$hit    = $result.hits[0]

# 4. Reopen the exact block from raw bytes
& $ase open @($hit.open_args.flags) --json
```

Expect `publication.status = "ready"`, `files = 3`, `sessions = 3`, and
`status = "verified_against_index_snapshot"` with `raw_span_hash_match` and
`block_digest_match` both `true` for `open`.

**Always pass `--omp-root` and `--codex-root` explicitly.** Once any source flag is
present, `ase index` reads only the roots you name: `--omp-root` repeats, and each
directory may be one project or a tree of projects. A missing provider flag is an
empty source, not a fallback: `ase index --omp-root X` no longer fills Codex files
from `ASE_CODEX_ROOT` or `$HOME\.codex\sessions` (and the reverse). `--codex-root`
still takes one directory; repeating it is an error. With no source flag at all,
`ase index` keeps the environment/home rule — which can index your real profile —
and reports the roots it used.

Every build reports `source_selection`, one `sources` entry per root with its file
count and status, and the number of deduplicated or skipped link/reparse entries.
An empty root or a tree with only junctions therefore reports `ready` with zero
files *and* the reason. Check the counts before indexing.

The same flow works with a build from source (`cargo build --release --locked`),
using `.\target\release\ase.exe` instead of the downloaded `$ase`.

### Daily fixture lookup

The JSON quick start above is unchanged in `v0.12.0`. The `--text` modes
described here and in the next two sections were introduced in `v0.8.0`; JSON output and
the `open_args.flags` contract stay the same for automation. Work from a fixture
in a workspace-local directory whose path contains a space, and always give the
CLI an explicit index path — never let roots default.

```powershell
$work    = Join-Path $HOME 'ase daily lookup'   # space on purpose
$fixture = Join-Path $work 'fixture'
$index   = Join-Path $work 'ase.index'
$empty   = Join-Path $work 'empty-source'
New-Item -ItemType Directory -Force -Path $work, $empty | Out-Null

# 1. Synthetic journals. Keep BOTH roots explicit. A missing provider flag is
#    now a deliberate empty source, but naming both roots keeps the file count
#    and source report unambiguous.
& $ase fixture --out $fixture

# 2. Check scope and count before searching: the base fixture is 3 files,
#    OMP 1 (synthetic.jsonl) and Codex 2 (synthetic.jsonl, synthetic.jsonl.zst).
$ompCount   = @(Get-ChildItem -LiteralPath (Join-Path $fixture 'omp') -Recurse -File).Count
$codexCount = @(Get-ChildItem -LiteralPath (Join-Path $fixture 'codex') -Recurse -File).Count
if ($ompCount + $codexCount -ne 3) { throw "unexpected fixture count: $ompCount + $codexCount" }

# 3. Index both explicit roots into the explicit (space-containing) index path.
& $ase index --layer all `
    --omp-root   (Join-Path $fixture 'omp') `
    --codex-root (Join-Path $fixture 'codex') `
    --index $index --json

# 4. Readable hit list; JSON stays available for automation.
& $ase search 'SYNTHETIC USER TOKEN' --index $index --text
$result = & $ase search 'SYNTHETIC USER TOKEN' --index $index --json --open-args | ConvertFrom-Json
$hit    = $result.hits[0]

# 5. Copy keys from that hit and reopen on the SAME index. A literal selector
#    containing '|' must be single-quoted (PowerShell reads it as a pipeline),
#    e.g. --selector 'block-v1|message.content[0]|text'
$selector = [string]$hit.selector
& $ase open --event $hit.event --selector $selector `
    --generation $result.generation --index $index --text
```

`ase index` defaults to the `address` layer, which has no postings, so search needs
`--layer all` (or `--layer postings`). `status = "ready"` alone does not prove the
index has data: an empty root also reports `ready` with zero files, so read the
per-root `sources` counts first. Pass both roots every time to make the scope
explicit; omitting every source flag re-enables the `ASE_OMP_ROOT` / `ASE_CODEX_ROOT`
and real-profile home defaults.

Copy the keys, do not rebuild them: take `generation` from the search header and
`event`/`selector` from the same hit line, and reuse the exact `--index` path. Never
feed a hit string to `Invoke-Expression` and never choose a hit by display number or
line rank — the leading number is display order only.

Read the status before calling a block evidence; `exit 0` is not a verification
verdict:

- No hits prints `0` and exits `0` — a valid empty result, not a failed search.
- `layer_unavailable` exits `4`: check `--index`; if postings were not published,
  rebuild with `--layer all` and both roots.
- `generation_mismatch` exits `4`: the hit belongs to another generation. Search
  again on the intended `--index`; do not edit the generation copied from the old hit.
- Unreadable raw, a missing block mapping or an unusable publication exits `2`: it is
  never verified, and text mode does not repeat the raw path.
- `unverified` exits `0` when raw is readable but a hash check fails: inspect the
  source, and re-index then search again only when a new snapshot is intended. Only
  `verified_against_index_snapshot` (both `raw_span_hash_match` and
  `block_digest_match` true) is verified evidence.

To read local text, reopen the same hit without `--text`, confirm the status on that
same open, then add `--content` explicitly. Default JSON output and the
`open_args.flags` splat above are unchanged. Transcripts, shell queries, metadata and
the derived index stay local data — do not copy them into an evidence dossier.

### Bounded `show` content

`ase show` remains metadata-only by default. Add `--content` to reveal indexed
event bytes after the entire span checksum matches; then add
`--max-content-chars N` to limit each event's displayed prefix by Unicode scalar
values (not bytes, graphemes, tokens, JSON-escaped length or total stdout).
`N` is a non-negative integer, including `0`, and the option requires
`--content`. A truncated event's `content_truncation` reports original and
shown scalar counts; untruncated events have no truncation marker. Invalid,
repeated or missing values are usage errors. The default and `--content`
without this option keep their previous output. Reopen a preview's `span` with
the same `--index` and `--generation` (and any applicable selector) to verify
and read the full event; a stale byte checksum or generation pin does not
reveal content. The preview is not verification evidence and its bounded prefix
does not establish that the whole event is fresh.

```powershell
$preview = & $ase show "session:$sessionId" --content --max-content-chars 120 `
    --index $index --generation $generation --json | ConvertFrom-Json
$event = $preview.events[0]
& $ase show $event.span --content --index $index --generation $generation --json
```

The second command reopens the exact full span against the same pinned
publication; use the intended event's `span` if the session returns several.

### Piping output

A consumer that stops reading, such as `ase search 'TERM' --index $index --text |
Select-Object -First 5` (or `| head` on other shells), closes the pipe. `ase` then ends
output quietly with the command's normal exit code: no panic text, backtrace or pipe
error on stderr, and a `generation_mismatch` still exits `4`. Other write failures
remain errors: they are reported on stderr and the command exits `1`, so a command is
never turned into success because stdout closed. When
the consumer reads everything, stdout bytes, stderr and exit codes are unchanged, so
filtering with a pipe never changes the status of the command itself.

### Readable search hits

`ase search <QUERY> --index FILE --text` was introduced in `v0.8.0`. It prints the
returned hit count, the full pinned generation, the explicit `--index FILE`, and
one metadata line per hit with display order, role, span, freshness, event and
selector. It never prints the query, snippets, prose, journal paths or a
ready-to-run shell command. The leading number is display order only: reopen with
the event and selector from that hit, the generation from the header, and the same
`--index FILE`.

```powershell
& $ase search 'SYNTHETIC USER TOKEN' --index $index --text
```

`--phrase` and `--top-k` still apply. `--text` cannot be combined with
`--json`, `--open-args` or `--explain` (exit `2`); default and `--json` output
stay unchanged for automation. A successful search with no hits prints a zero
count with exit `0`; a missing or mismatched postings layer prints
`layer_unavailable` with exit `4` and is not a zero-hit result.

### Readable reopen status

`ase open --event N --selector S --generation G --index FILE --text` was introduced in
`v0.8.0`. It prints the evidence status, the exact block key, the span, the
encoding and coordinate system, both verification checks and the source freshness
hint. It never prints prose, call signatures or journal paths.

```powershell
& $ase open --event $hit.event --selector $hit.selector `
    --generation $hit.open_args.generation --index $index --text
```

`status=verified_against_index_snapshot` appears only when both
`raw_span_hash_match` and `block_digest_match` are true. For zstd sources the
span stays in `decompressed_stream_bytes`, and freshness is only a metadata hint,
not a byte check. `--text` cannot be combined with `--json`, `--content` or
`--session-args` (exit `2`).

Read the status before treating a block as evidence:

- A hit from another generation stops with `status=generation_mismatch` (exit `4`)
  before any raw read. Search again on the intended `--index`; do not edit the
  generation copied from the old hit.
- Readable raw with one failed check stays `status=unverified` (exit `0`). Inspect
  the source, and only re-index then search again when a new snapshot is intended.
- A missing block mapping, an unusable publication or an unreadable raw source
  remains an error (exit `2`) and is never reported as verified.

To read local text, reopen the same hit without `--text`, confirm the status, then
add `--content` explicitly. Default JSON output and the `open_args.flags` splat
above are unchanged.

### Opt-in tool fields

Tool results are separate events; they are not part of prose search or CallSig
shingles, and no tool value is indexed by default. Publish a tool layer only
from an explicit fixture root:

```powershell
& $ase fixture-tool --out (Join-Path $work 'tool-fixture')
$toolIndex = Join-Path $work 'tool.ase.index'
& $ase index --layer all --tool-layer metadata `
    --omp-root (Join-Path $work 'tool-fixture\omp') `
    --codex-root (Join-Path $work 'tool-fixture\codex') `
    --index $toolIndex --json
```

`--tool-layer off` is the default and publishes no tool artifact. `metadata`
stores only normalized tool names and typed success/error status; `contents`
also indexes explicitly allowlisted `command`/`path` fields of supported calls
and selected `toolResult`/`function_call_output`/`custom_tool_call_output` text.
`contents` requires `--omp-root`/`--codex-root` and can leave sensitive values
in local SQLite tokens, the generation artifact and older generations. The
index report names the supported fields, per-field limits and skip/truncation
counts; it never includes values, and unknown fields (for example a `secret`
argument) are skipped rather than dumped.

A tool row keeps the same locator as prose: `--index`, `--generation`,
`--event` and a `tool-v1` `--selector`. `ase open ... --json` reports only
verification metadata; `--content` prints one allowlisted field **after** the
span checksum, selector/kind and re-derived digest all pass. Edited raw,
deleted raw, a wrong selector and a pin from another generation are never
reported as verified evidence. For a lower-data index, rebuild with
`--tool-layer off` on the same explicit roots and remove sensitive generations
deliberately; the CLI does not delete old artifacts and cannot replace
filesystem permissions.

A tool selector against an index published with `--tool-layer off` reports
`layer_unavailable` with reason `tool_layer_not_published` and exit `4` before
reading raw: reindex the same explicit roots with a tool layer instead of
treating the missing layer as zero hits.

### Query the tool layer

`ase search-tool <QUERY> --index FILE` is an explicit tool search, separate
from prose `ase search`. It queries only the validated tool postings artifact
in the pinned generation: it never scans raw sources or a directory tree,
never executes a found command and never falls back to prose or another
provider/scope. `--phrase` treats the query as one exact phrase, `--top-k`
bounds hits, and `--text` gives a metadata-only hit list.

```powershell
$hits = & $ase search-tool 'SYNTHETIC CMD ALPHA' --index $toolIndex --json | ConvertFrom-Json
& $ase open @($hits.hits[0].open_args.flags) --json
```

Every hit reports call/result kind, provider, effective scope/capability and
coordinates, plus `open_args` pinning the generation. Default JSON and `--text`
never print the query, a command, path, result text or a snippet; only
`ase open ... --content` reveals one allowlisted field after verification.
The tokenizer is unicode61 with diacritics retained: terms are quoted exact
tokens combined with AND, path separators (`\`, `/`, `:`, `.`) split tokens,
and field character limits are name 64, command 4096, path 2048 and text 8192
with over-long values truncated and counted at build time. In `metadata` mode
only tool name and typed status are searchable: command, path and free-text
error/output are absent there, and zero hits do not mean contents were
searched. A missing, mismatched or failed publication reports
`layer_unavailable` with exit `4` instead of an empty hit list. An index built
before this layer (or with `--tool-layer off`) keeps its address/prose reads
and old `open_args` flags; old readers ignore the extra `tool` field and never
claim to read the new layer.

A field longer than its cap is stored as the retained prefix and reported
`truncated` in the build report; the part past the cap is not searchable, but a
verified `open --content` can still reveal that prefix. Values that are not
allowlisted, malformed or of the wrong type are under `skipped` reasons, not
`truncated`. This is field-policy capping, not a failed build. The `truncated`
count now also covers tool names longer than 64 characters; an index built by
`v0.10.1` is still readable, but its build report undercounts over-cap names.

For a large result set from one indexed file, the command reuses that file's
freshness lookup within the invocation. Results, tie order, `--top-k`, privacy
and reopen behavior are unchanged; the measured gain was limited to a large
single-file synthetic fixture, not a general latency claim.

No in-place migration or automatic reindex occurs. Rebuild from explicit roots
only when you want a new snapshot, for example current truncation counters or a
different `--tool-layer` mode. A new generation invalidates saved `open_args`
pins, so search again for fresh flags instead of editing an old pin.

### Read the ordinal window around a hit

`ase search` and `ase search-tool` hits are unverified index coordinates. Each
hit now reports a 0-based `file_ordinal`: the retained-line position in its own
indexed file. It is not the global event index, the byte offset, a session rank,
or an `ordinal` a provider wrote into its journal. The released `open_args`
flags are unchanged; only fields were added.

```powershell
$hit = (& $ase search 'SYNTHETIC USER TOKEN' --index $index --json --open-args | ConvertFrom-Json).hits[0]
$opened = & $ase open @($hit.open_args.flags) --show-args --json | ConvertFrom-Json
& $ase show @($opened.show_args.flags)
```

`open --show-args` emits a ready-to-run `show` argv only after the block is
verified against the pinned snapshot. The flags pin the same `--index` and
`--generation` and select an inclusive `--ordinal A:B` window around the hit,
clamped to the file and to the contiguous run of events in that session, so a
multi-session file is never replayed across a session boundary. `ase show`
accepts `file:N` as well as the released `span:` and `session:` targets;
`--ordinal` always means the 0-based file ordinal and `--limit` applies after
selection. Replaying a stale pin stops with `generation_mismatch` (exit `4`)
before raw is read.

A `session:ID` target is offered only when the id is declared in a header,
still matches its indexed bytes and is unique. An edited header, a duplicate
id, a path-derived id or an unverified block reports the reason instead of a
session shortcut; an unverified block receives no `show` command at all. A
verified event/selector verifies only that one block — neighbouring events in
the window and the parent graph are not verified by that `open`.


### Follow a verified hit to a parent and advisory claims

`ase open --chain-args` adds a pinned `ase chain from-open` argv to a verified
reopen. The chain re-checks the same event and selector before it reports the
session's parent through the versioned delegation rule: status, reason, the
declaration and target header evidence, and no route when the parent is
absent, ambiguous, unsupported or its header no longer verifies. A route is
emitted only for one linked target; its `flags` replay `ase chain session
session:PARENT` with the same `--index` and `--generation`, and the parent's
`resolve`/`show` flags keep that pin for the next open. A stale pin stops with
`generation_mismatch` (exit `4`) before raw is read.

`parent.root_verification` is separate from the existing `parent.status` and
`parent.kind` link-match result. It reports `verified_root` only when the raw OMP
`session` header reopens on the pinned snapshot, its explicit id matches the
indexed session, and `parentSession` is absent. A non-empty string is
`declared_parent` even if no indexed target matches. Explicit `null`, an empty
string, a non-string value, a missing or path-derived id, an unreadable,
malformed or changed header, and providers without this parent-field schema do
not prove a root. `from-open` also refuses an unverified block; a verified block
does not verify the session header or parent graph.


```powershell
$hit = (& $ase search 'CHAIN_CHILD_PROSE' --index $index --json --open-args | ConvertFrom-Json).hits[0]
$opened = & $ase open @($hit.open_args.flags) --show-args --chain-args --json | ConvertFrom-Json
& $ase chain @($opened.chain_args.flags) --claims $claims --json
```

`--claims FILE` is opt-in. The file must come from an explicit adapter scan on
the same generation; the chain selects claims whose subject is the opened
session or its verified parent, then replays their evidence through the pinned
index. It never calls `--all`, scans a source tree, reads a sidecar, follows
`path_clues` to a repo or plan, or mixes generations. Each claim keeps its
adapter state (`candidate`, `conflict`, `multi_task`, `missing`, `stale` or
`confirmed`), rule/version, `observed`/`derived` basis, subject, predicate and
locator; the adapter emits a state rather than a numeric confidence, so no
confidence is inferred. Sidecar-only evidence is shown as `unavailable` and the
claim is not promoted. A confirmed rule is not an assigned task, a dispatch
join or motif membership: `resolve task:`, work delta, motif and export are
unchanged with or without claims. For Codex sessions, prose/tool navigation
works and stock OMP task claims are `unsupported`, not `not_found`.

### Observe OMP labels without assigning identity

`ase adapter omp-stock labels` is a separate, opt-in view of the literal `name`
fields in supported OMP `task` calls, recognized names in task-result text
blocks, and indexed filename stems. The command requires a published index
generation and an explicit `--generation`; `--session ID` and `--file N` select
one indexed OMP journal, while `--all` is limited to indexed OMP files in that
generation. It does not scan roots, expand a selected session into sidecars, or
read another provider.

```powershell
$labelWork = Join-Path $work 'labels'
$labelFixture = Join-Path $labelWork 'fixture'
$labelIndex = Join-Path $labelWork 'labels.ase.index'
$labelsPath = Join-Path $labelWork 'labels.json'
New-Item -ItemType Directory -Force -Path $labelWork | Out-Null
& $ase fixture-adapter --out $labelFixture
$published = & $ase index --layer all `
    --omp-root (Join-Path $labelFixture 'omp') `
    --index $labelIndex --json | ConvertFrom-Json
$generation = [string]$published.publication.generation
$labels = & $ase adapter omp-stock labels --all `
    --index $labelIndex --generation $generation `
    --out $labelsPath --json | ConvertFrom-Json
& $ase adapter omp-stock labels --reopen $labelsPath `
    --index $labelIndex --generation $generation --json
```

`occurrences[]` preserves each call-name and result-name occurrence separately,
including its provider, generation, journal file ID, event, call ID where
present, exact field/block selector, index checksum, raw-line SHA-256 and
selector-derived label digest. Result selectors name the exact content block
and decoded-text occurrence offset; those offsets are not raw-file byte
offsets. `indexed_filename_stem` rows are derived metadata, not raw evidence.
Repeated labels are never deduplicated. A filename match is only a candidate:
all exact matches are listed by file ID, collisions are `ambiguous`, and every
association has `linked=false`. No label, filename, `parentSession`, or adapter
claim becomes a parent/child link, session ID, project/task/attempt identity,
assignment, dispatch membership, motif membership or `work delta` input.
Failed/error, unrelated and orphan results stay visible as label observations
with a separate context reason; prose-only mentions are not task-call/result
labels. No supported task-call/result field in scope yields `missing`; an
unsupported source/capability yields `unsupported`, never a verified empty match.

Reopen the artifact with the same index and generation. A wrong pin exits `4`
with `generation_mismatch` before raw access. Reopen re-derives each selected
field/block and checks the indexed span checksum plus raw-line and label
digests; a changed, missing or mismatched source remains stale/unavailable and
is never replaced by a nearby or same-name occurrence. `reopen.status =
verified` applies to the saved raw label fields; filename-only rows remain
metadata-only checks. The command requires a published generation; address-only
index use remains supported by the existing legacy readers, not this new view.
Legacy `adapter omp-stock`, `audit naming`, default JSON and the index schema
remain unchanged. These fixture examples demonstrate reader behavior only, not
what a live OMP producer or user corpus contains.

## Build from source

Requirements:

- Rust 1.91.1 or newer with the `x86_64-pc-windows-msvc` target, plus the MSVC
  linker and Windows SDK from Visual Studio Build Tools (Windows), or the platform
  C toolchain for other targets.
- Git, to fetch tagged source when the tag exists; otherwise build from this source snapshot.

```bash
git clone https://github.com/triet4p/agents-session-explorer.git
cd agents-session-explorer
cargo build --release --locked --target x86_64-pc-windows-msvc
# Windows output: target\x86_64-pc-windows-msvc\release\ase.exe
```

On other platforms, drop `--target` and the MSVC requirement; only Windows x64 has
release evidence. `zstd` and SQLite C sources are compiled into the binary, so the
C toolchain is required at build time but no extra DLLs are needed at runtime
beyond the Windows system components and `VCRUNTIME140.dll`.

A Windows x64 release archive is prepared from its tagged source snapshot with path remapping
(`--remap-path-prefix` for Rust; `/pathmap` for the MSVC C compiler) so the image
does not embed the build host's source paths. The build is repeatable in procedure
but not byte-for-byte reproducible: PE timestamps and PDB identity differ between
runs, so rebuilding will not reproduce the release digest.

## Command map

`ase --help` lists the top-level commands with a one-line description; each
group lists its own commands, and `ase <command> --help` explains that command's
scope and options. The main areas are:

| Area | Commands and purpose |
|---|---|
| Index | `ase index` builds the address layer and optional postings layer; `--omp-root` repeats over project roots or trees, any source flag reads only named roots, and every build reports the effective roots and file counts. `--tool-layer off|metadata|contents` is off by default and publishes an optional versioned tool artifact with explicit roots. One generation is published atomically behind `<index>.pub.json`. |
| Search and evidence | `ase search` (JSON by default, `--text` for a metadata-only hit list), `ase search-tool` (tool-postings only, metadata-only output, no raw scan and no command execution), `ase open` (JSON by default, `--text` for a metadata-only reopen status), `ase show`, `ase shingle`, `ase verify` return metadata and reopen exact spans; `--content` is the only way to print source text, including one verified allowlisted tool field for a `tool-v1` selector. |
| Navigation | `ase search --open-args` and `ase open --session-args` emit exact `open`/`show`/`resolve`/`work` flags for a verified block; `ase open --show-args` adds a generation-pinned `show --ordinal` window clamped to the hit's session, and `ase open --chain-args` adds a pinned `ase chain from-open` route. `ase chain` re-verifies the hit, reports the parent with reopened header evidence and only emits a parent route for one linked, verified target; its opt-in `--claims FILE` replays same-generation advisory OMP stock claims without changing membership. Locators keep the logical `--index FILE` and pin the generation; a republished path stops with `generation_mismatch` (exit `4`). |
| Work and analytics | `ase work project\|session\|reopen\|compare\|delta` projects turns/episodes; `ase analytics` reports stored cost, duration and clock unions. `work project` and `analytics project` read journals only from the pinned index: recorded publication roots set the scope, `--omp-root` repeats to narrow it, and neither command falls back to `ASE_OMP_ROOT` or the home directory. Both recognize a collection tree (`<project>/<journal>.jsonl` plus children under `<project>/<journal-stem>/`) and a direct project (`<journal>.jsonl` at the root plus children under `<journal-stem>/`). |
| Project summary | `ase analytics project --summary` returns a separate, bounded overview of recent sessions, nominal stored cost, supported active-leaf failures and observed task labels without source paths. The default report is unchanged; ready locators retain the logical `--index` and exact `--generation`. |
| Session tree | `ase analytics tree --session ID [--index FILE] [--generation G] [--view legacy|scope-aware]` returns a pinned report; v1 remains the default and preserves its published output. In v2, pinned-index metadata only narrows candidate edges; raw headers are reopened before a link is used and full journals are projected only for the root and verified descendants. Disconnected components are counted without raw reads; uncertain edges remain conservative. |
| Patterns | `ase motif`, `ase shingle`, and `ase adapter omp-stock` produce advisory, evidence-pinned claims; adapter `--limit` bounds parent journals, not claims, and adapter claims never write membership. |
| Evidence exchange | `ase export motif:<id>` (repeatable `--address 'PROJECT\|TASK'`, JSON `--addresses FILE`), `ase verify <bundle>`, `ase import verdicts`, `ase join skill-gap` move path-free evidence bundles without shipping source paths. |
| Optional model layer | `ase judge`, `ase llm` run offline evaluation against a local runner or an explicitly configured API profile. |
| Fixtures | `ase fixture`, `ase fixture-*` write synthetic journals for every layer; they contain no real transcript text. |
| Agent skills | `ase skills install` writes the embedded skill set (`ase-session-evidence`, `ase-work-trace`, `ase-scope-reporting`, `ase-pattern-cohort`, `ase-evidence-sharing`, `ase-all-description`) below `.agents/skills` in the current directory. The payload is embedded, reinstall is a no-op, a known earlier install upgrades in place, and user, edited, case-conflicting, or unverifiable data is refused rather than overwritten. See [Agent skills](AGENT_SKILLS.md). |

Run any subcommand with `--help` for its exact flags, for example
`ase work --help` or `ase judge --help`.

`--help` and `-h` are read-only at every level: the root command, each top-level
command, and every group and leaf (including `audit`, `adapter`, `work`,
`analytics`, `import verdicts`, `join skill-gap`, `judge`, `llm` and the
`fixture-*` / `bench-*` commands) print that command's usage to stdout with
empty stderr and exit `0`. They need no positional argument and open no index,
config, credential store or network connection, and never prompt or write an
output file. Help is recognized only where a flag is expected: a value that
looks like help (for example `--event --help`) is still parsed as a value and
keeps its normal error, and an unknown command or leaf still exits `2`.

`ase --version` prints the crate build version as one stdout line and exits `0`
with empty stderr. It needs no index, root, config or network access. It is
recognized only as the bare top-level flag: a `--version` token after a command
name is not a version request and keeps that command's normal error.

## Identity queries and motif cohorts

`ase resolve task:TOKEN` and `ase motif TOKEN` answer different questions even
when both print the same token. `resolve` reconciles a bare token through the
name grammar, `task_id=` markers, delegation declarations, literal path
matches and native OMP dispatch records; one project-scoped key can make it
`assigned` without any dispatch join. `motif TOKEN` sends the same bare token
only through the dispatch-backed membership validator, so a naming-only
assignment yields no admitted attempt. `motif 'PROJECT|TOKEN'` applies the
project scope before that validator and admits only attempts of the exact
`(project, task)` key, without falling back to another project.

When two projects share a token, a bare query stays ambiguous and their keys
are never merged. Quote the scoped address in PowerShell so the pipe stays in
one argument:

```powershell
ase resolve task:4 --index .\ase.index --json
ase motif 4 --index .\ase.index --json
ase motif 'Four4Alpha|4' 'Four4Beta|4' --index .\ase.index --json
```

`ase resolve session:<ID>` and `ase audit delegation` share one versioned
parent rule (`parent-session-delegation` / `delegation-v2`). A plain declared
value links only when exactly one indexed session in the same provider
namespace has that id. A value that carries a separator or a drive prefix is
read as a file path and links only when one indexed file path matches it after
documented lexical normalization: Windows drive and UNC spellings fold both
separators and case, POSIX paths stay case-sensitive, and basenames or UUID
fragments never select a target. Relative, drive-relative, verbatim/device and
ambiguous `//` forms stay `unlinked_unsupported` and are never retried as ids.
Duplicate ids or paths keep every candidate as `unlinked_ambiguous`, a self
reference stays `unlinked_self`, and reverse `child_session` relations exist
only for linked declarations. A target locator is emitted only after both
header spans reopen and match the pinned index. Project keys follow the same
layout rule as the work reports: a direct root is named once by its recorded
root path, while a collection root keeps its project directory under that root;
same-basename roots stay separate. The `delegated_from` contract
is in [DATA_CONTRACTS.md](DATA_CONTRACTS.md#task).

With `--filename-candidates`, `audit delegation`, `resolve session:<ID>` and
`chain session` or `chain from-open` can also include an opt-in
`filename_diagnostic` for bare OMP `parentSession` values. It compares the exact
token only with OMP filenames already present in the selected index and preserves
every file/session candidate.
`candidate`, `ambiguous_candidate`, `insufficient_evidence` and `no_candidate`
describe metadata candidates only: they never change `delegation-v2` status or
produce a target locator, parent route, reverse edge or task membership. The
diagnostic reports indexed-only evidence, performs no filesystem lookup and
does not appear in legacy output when the flag is omitted.

```powershell
ase audit delegation --index .\ase.index --filename-candidates --json
ase resolve session:child-id --index .\ase.index --filename-candidates --json
ase chain session session:child-id --index .\ase.index --filename-candidates --json
```


The example uses the synthetic fixtures (`ase fixture-resolve`,
`ase fixture-motif`, `ase fixture-dispatch`), not a user's corpus. Each task
key is one support unit: three attempts on two keys give `support.exact = 2`,
not 3. An assigned resolver token is not a promise of a motif sample, and a
marker, path, suffix, prompt or adapter claim cannot create membership. The
identity contract is in [DATA_CONTRACTS.md](DATA_CONTRACTS.md#task).

## Project analytics summary (opt-in)

`ase analytics project --summary` selects a separate `project-analytics-summary-v1`
view; the default project report and detailed-row format stay unchanged. Each
list is capped at five items by default. Use `--summary-limit N` (1–20) to choose
one cap for all four lists; `ranked_count` (or `candidate_count` for labels), `shown`, `truncated` and `notice`
make omitted entries explicit. Summary mode does not accept `--limit` or
`--out`, which would narrow the result or write detailed rows.

The recent-session list uses the verified session-header timestamp and is
independent of the runtime window. Cost and failure lists use
`message.timestamp` in the optional half-open `--start` / `--end` window.
Cost is the producer-stored nominal USD amount across all branches: missing
amounts remain missing and appear in coverage, while an observed zero remains
rankable as zero. Failures are active-leaf assistant usage turns whose supported
`message.stopReason` is `error`, `aborted` or `length`; `stop` and `toolUse` are
completed, and other or missing outcomes are unknown. Text is never searched
for failure terms.

Label entries are observations from the structured task-call name and supported
task-result label fields. Their occurrence ids, event, selector and generation
preserve provenance; repeated strings remain separate occurrences. A filename
candidate or ambiguous association does not create a child, role, identity or
membership. Ready session locators require a unique, reverified header; label
locators reopen the exact indexed file and occurrence, never a guessed child.
Stale, ambiguous or unavailable session identities receive no session flags.
Address-only indexes can still produce the summary but lack generation-pinned
navigation and label observations.

The summary omits source paths, titles, transcripts, prompts, tool arguments and
tool-result text. It reads only the pinned index scope and never searches the
filesystem, environment roots or home directory.

```powershell
$fixture = Join-Path ".\\.tmp" "project summary fixture"
$runtime = Join-Path $fixture "runtime"
$labels = Join-Path $fixture "labels"
ase fixture-analytics --out $runtime
ase fixture-adapter --out $labels
$index = Join-Path $fixture "summary.ase.index"
$publish = ase index --layer all `
  --omp-root (Join-Path $runtime "omp") `
  --omp-root (Join-Path $labels "omp") `
  --index $index --json | ConvertFrom-Json
$summary = ase analytics project --index $index `
  --generation $publish.publication.generation `
  --summary --summary-limit 5 --json | ConvertFrom-Json
$summary.latest_sessions.items
$summary.highest_cost_sessions.items
$summary.failed_sessions.items
$summary.subagent_labels.items
```

These fixtures are synthetic. A `navigation.flags` array is a command tail for
`ase`; pass it unchanged to retain the logical index and exact generation.


## Live indexed project batches (opt-in)

`ase work project` and `ase analytics project` remain fail-closed by default.
For a deliberately partial view, pass `--skip-stale-files` with
`--batch-report REPORT.json`. The batch report is required: it records the exact index pin,
source scope, selected file set, per-file disposition and accepted projections
needed for reopen. Only an indexed size, event-span or digest/count mismatch
can be skipped; modification time is not used. I/O, access, path/isolation,
index, layout, parser/schema and internal errors still fail the command.

Projection and aggregation are atomic per file. Coverage counts the files
selected after the pinned scope and project filters as eligible, accepted or
skipped. Any skipped file makes the status `partial` and exit code `3`, even if
no file was accepted; totals then describe only the accepted files, never a
verified zero for the whole project. New files outside the index are not
considered. The default output and exit behavior is unchanged.

Reopen the saved artifact with the matching command:

```powershell
$fixture = Join-Path ".\\.tmp" "project batch fixture"
ase fixture-analytics --out $fixture
$index = Join-Path $fixture "published index.ase"
$journal = Join-Path $fixture "omp/p-parallel/parallel.jsonl"
$publish = ase index --layer all --omp-root (Join-Path $fixture "omp") `
  --index $index --json | ConvertFrom-Json
[IO.File]::AppendAllText($journal, "`n")
$workBatch = Join-Path $fixture "work-batch.json"
$analyticsBatch = Join-Path $fixture "analytics-batch.json"
ase work project --index $index --generation $publish.publication.generation `
  --skip-stale-files --batch-report $workBatch
ase analytics project --index $index --generation $publish.publication.generation `
  --skip-stale-files --batch-report $analyticsBatch
ase work reopen $workBatch
ase analytics reopen $analyticsBatch
```

Both reopen commands revalidate only accepted files on the original index,
generation, scope and selected file set; skipped files remain skipped and are
not reread. A changed accepted file yields `reopen_status=stale`; a partial
source report remains partial and exits `3`. Generation mismatch exits `4`
before raw reads. The batch artifact digest detects accidental report changes;
it is not an authenticity signature. All inputs in this example are synthetic.

See the [project-batch contract](DATA_CONTRACTS.md#project-batches) for
status, coverage, error classification and reopen details.

## Session-tree analytics (opt-in)

`ase analytics tree` takes one already-reopened session id from a hit or a
`chain` report and the same `--index` / `--generation` pin. The default view is
`legacy` (`session-tree-analytics-v1`), whose status and exclusion payload keep
their published meaning. Use `--view scope-aware` for the separate
`session-tree-analytics-v2` view; it reports the selected indexed scope and
counts exclusions by reason without listing every unrelated index session.

The root must be an OMP header that reopens with the exact indexed id and no
`parentSession` field. A descendant edge must come from `delegation-v2` with
both header endpoints reopened on the pinned generation. A bare filename
candidate, claim, directory, proximity or shared entry id never creates an edge.
V2 uses the pinned index's delegation candidate graph only to narrow raw work;
metadata alone never establishes membership. The root header and headers for
candidate edge declarations and indexed targets are reopened; full journal
projection is limited to the root and descendants with verified edges.
Components excluded by that candidate graph contribute reason counts without
raw reads or projection. Unresolved/unsupported edges and ambiguous edges that
may intersect the candidate tree remain uncertain. Bytes in an excluded
component are not freshness-checked, so `verified` applies to the accepted
subtree and checked candidate edges, not every journal in the index.

Both views report `leaf`, `all` and outside-leaf totals, duration and shared
clock union, coverage, reconciliation, reopen and generation-pinned evidence
locators. They contain no transcript text, credentials, individual journal
paths or task membership; the scope section names the selected roots and filters.
In v2, locators are emitted only for verified headers; pass the returned flags
unchanged to `ase show` to reopen with the same logical index and generation.

`root_unverified` never claims a verified tree. A changed byte affecting an
included or potentially relevant source returns `stale` (exit `3`) without
totals; a wrong `--generation` returns `generation_mismatch` (exit `4`) before
any raw read. Scope filters only narrow the selected index; an absent
destination is not searched outside the index or filesystem, and if the
contract cannot distinguish an out-of-scope target from missing evidence, the
result stays uncertain. Totals are producer-stored nominal facts over the
selected snapshot, not an invoice.

```powershell
$fixture = ".\.tmp\session tree-fixture"
$mainRoot = Join-Path $fixture "roots\main"
$canaryRoot = Join-Path $fixture "roots\canary"
$cleanRoot = Join-Path $canaryRoot "clean"
ase fixture-tree --out $fixture
$index = Join-Path $fixture "tree scope.ase.index"
$publish = ase index --layer all `
  --omp-root $mainRoot --omp-root $canaryRoot `
  --index $index --json | ConvertFrom-Json
$gen = $publish.publication.generation

# Include the main tree and an unrelated component from the second project,
# while excluding its canary branch and uncertain edges.
$tree = ase analytics tree --session tree-root --index $index `
  --generation $gen --view scope-aware `
  --omp-root $mainRoot --omp-root $cleanRoot --json | ConvertFrom-Json
$tree.status
$tree.scope.sessions
$tree.exclusions.edge_counts_by_reason

# Reopen only a verified locator; it carries the same index and generation.
$flags = $tree.evidence_locators[0].flags
ase @flags
```

The fixture's scoped oracle is `leaf=16`, `all=23`, outside-leaf `7` and
clock union `20`. Widening the scope includes the canary child; the unresolved
edge remains uncertain. These values and scenarios are synthetic only.

## Advisory adapter claims

`ase adapter omp-stock` scans stock OMP journals and emits advisory `parent_child`,
`repo` and `task` claims. They carry reopenable evidence but are never resolver
assignments or motif membership, and they do not raise an evidence status.

`--limit N` bounds the number of **parent journals** selected after sorting by
path, not the number of files read, child journals or emitted claims. One parent
can produce several claims, so `scan.parent_files` is the parent count while
`claims` (also saved to `--out`) is a different number; `scan.files` includes
children. The limit truncates only the parent list: no claim is capped and no
report is truncated.

```powershell
ase fixture-adapter --out .\limit-fixture --parents 12
ase index --layer all --omp-root .\limit-fixture\omp --codex-root .\empty --index .\limit-fixture\ase.index
ase adapter omp-stock --all --limit 10 --index .\limit-fixture\ase.index --out .\limit-fixture\limited.json
ase adapter omp-stock --reopen .\limit-fixture\limited.json --index .\limit-fixture\ase.index
```

This example is synthetic (`fixture-adapter`), not a user's corpus. Compare with
an unlimited `--all` run: `scan.parent_files` changes while the claims stay
advisory.


## Exporting a cohort as a path-free bundle

`ase export motif:<id>` re-runs one pinned motif query over the selected cohort
on the current publication. The `motif:<id>` value must appear in that re-run:
it is not a general occurrence id that can be used to fetch arbitrary evidence.
No verdict, model, network or gate measurement is involved.

`--address 'PROJECT|TASK'` is repeatable for inline keys. `--addresses FILE`
reads a JSON array of strings, or an object whose `addresses` field is an array
of strings; it does not accept an inline or comma-separated list. Both forms
can be combined: addresses are merged and duplicates removed before membership
is resolved, and every entry still needs a non-empty project and task key.

Quote the pipe in PowerShell, use quoted paths when a directory or file name
contains a space, and keep the private alias map outside the bundle directory:

```powershell
ase fixture-motif --out .\export-fixture
ase index --layer all --omp-root .\export-fixture\omp --codex-root .\export-fixture\codex --index .\export-fixture\ase.index
@('MotifAlpha|1', 'MotifAlpha|2') | ConvertTo-Json | Set-Content -LiteralPath '.\export-fixture\address file.json'
ase export motif:<id> --out '.\export-fixture\bundle' --local-map '.\export-fixture\private map.json' --address 'MotifAlpha|1' --addresses '.\export-fixture\address file.json' --index .\export-fixture\ase.index --json
ase verify '.\export-fixture\bundle' --local-map '.\export-fixture\private map.json' --json
```

The example uses synthetic fixture data, not a user's corpus. Obtain `<id>`
from the same cohort on the same publication; an id from another snapshot or
address set is refused. The bundle contains no source paths and the local map
is required to reopen its evidence.

## How data is stored

- JSONL spans are addressed as `(file, off, len)` in raw file bytes. A
  `.jsonl.zst` file is addressed by its **decompressed** stream, never by compressed
  offsets.
- `ase index --layer address` writes address data only. `--layer postings` adds the
  derived search layer; `--layer all` derives both in one decode pass.
- `--omp-root DIR` repeats (each directory may be one project or a tree of projects).
  Any source flag selects explicit-only roots; no source flag uses and reports the
  environment/home roots. Every build prints `source_selection`, per-root `sources`
  (provider, root, status, found, files, duplicates, skipped reparse entries) and the
  totals `duplicates_removed` / `skipped_reparse`; every `postings`/`all` publication
  also records the same roots in the generation manifest. Reading an index never
  rescans a root.
- Source file paths are stored canonical and absolute. Overlapping or aliased roots
  are deduplicated per provider by full normalized path identity (case-insensitive on
  Windows, separators unified), never by string prefix. Child links, junctions and
  other reparse points are skipped and counted, never followed; an explicit root that
  is missing, unreadable, not a directory or a link/reparse path is refused before
  publication, and a file claimed by both providers is refused. A failed discovery or
  build leaves the previous active generation unchanged.
- Each successful publication writes an immutable generation directory and replaces
  one sidecar pointer atomically. A mismatched or missing sidecar returns
  `layer_unavailable` for search while address-based commands keep working.
- `--index FILE` is one logical path for every command that reads the index,
  including `audit`, `work`, `analytics`, `verify` and `bench-*`. When a usable
  publication exists, readers open its pinned generation address even if `FILE`
  itself has no address bytes; without one, address-based commands use `FILE`
  only when it is itself a usable address, and derived-layer commands refuse
  rather than report an empty result. Pass a direct `generations/<G>/address.bin`
  path for an address-only read.
- `work project` and `analytics project` never discover sources: the pinned index file list is their only journal set. When the publication records source roots, those roots are the default scope and each `--omp-root DIR` only narrows the indexed list; a near-prefix or new file under an indexed root is not a match. A publication without recorded roots requires an explicit root that is checked against indexed file paths first. Both reports show `source_scope`, `index_scope`, counts and the reason each root was excluded. An unreadable source path or one now replaced by a link/junction fails the command before any raw read; a stale `--generation` pin stops with `generation_mismatch` (exit `4`).
  A filter may name a project directory below a recorded root; it selects the indexed journals under that directory only and discovers no new files.
- Both project reports classify layout from the recorded paths: a collection tree keeps the project directory as the project label; a direct project uses its source root as the label and never the child directory. Trees with the same name under different roots stay separate. A single clear layout in the index is used automatically; mixed or insufficient evidence requires `--layout collection|direct` or fails with `layout_mixed` / `layout_insufficient` instead of dropping journals. Child journals without a root journal are listed as `orphan_child` and are never attached to a nearby tree. `work project` still selects roots by header time; `analytics project` still keeps full branch context and filters the period on `message.timestamp`.
- `search` returns coordinates, ranking metadata and generation — no stored prose or
  snippet. `open` re-reads the raw span, re-derives the block and reports
  `verified_against_index_snapshot` only when the span checksum and block digest
  both match.

- `open --session-args` locators keep the logical `--index FILE` and add an
  explicit `--generation` to their `show`, `resolve` and `work session` flags.
  Reusing a locator after a republish stops with `generation_mismatch` (exit `4`)
  before raw is read; search again on the intended `--index` for a new locator
  instead of editing the old pin. Saved flag arrays that point straight at an
  address still open only that address while it exists.

## Agent skills

The executable carries a set of Agent Skills packages for agents that query an
`ase` index. They cover evidence lookup, work tracing, scope reporting, pattern
cohorts, evidence sharing, and a complete CLI command map. Install them from
the project directory where the agent should find them:

```text
ase skills install
```

It writes only `.agents/skills/<name>` below the current working directory; no
parent repository, home directory, profile, session, index or network is read.
Re-running against the same payload reports `already_installed` and writes
nothing. A recognized earlier install upgrades in place only when every owned
file matches a known release; obsolete bundled files and skills are removed.
User skills, edited files, extra entries, type and case conflicts, unverifiable
directories, and symlink/junction destinations fail with a nonzero exit before
any write and are left untouched. `--json` reports the whole set and each
skill. See [Agent skills](AGENT_SKILLS.md) for the discovery caveat, upgrade
rules, removal steps and path rules.

## Safety and privacy defaults

- Session roots are never discovered implicitly when you pass any `--omp-root` or
  `--codex-root` flag; explicit roots are the documented path for any real corpus.
- Query, search, resolve, work, motif and analytics paths do not call a model or the
  network. `ase judge` makes a model call only for an explicit runner or configured
  profile; remote session-data egress requires `--allow-remote-session-data`.
- No telemetry is collected or sent.
- Bundles contain path-free observations and opaque aliases; the alias map stays in a
  file outside the bundle.
- `ase fixture*` output is synthetic and contains no real transcript text.

## Limitations

- The Windows x64 binary is **unsigned** and accepted on the owner's approval of
  fixture and build-host evidence. It has not been run on a clean or freshly
  installed Windows machine, a restored VM, or a new user profile, so a missing
  VC++ runtime, SmartScreen reputation and enterprise policy behavior are untested.
- Only Windows 11 x64 was exercised. Windows 10, Windows Server, ARM64 and 32-bit
  Windows are untested, as are PowerShell 7-specific behavior and long-running use.
- The `--text` modes were exercised on synthetic fixtures and the build host only.
- The build embeds no build-host source paths after remapping, but it is not
  byte-reproducible: PE timestamps and PDB identity change per build.
- No real-user pilot or real corpus was run for this release. Counts quoted in
  older design records are fixture measurements and are not product claims.
- No tool-layer build-time or storage improvement is claimed: a measured SQLite
  page-size candidate showed no `contents` benefit and was reverted. Truncation
  counts and tool-search timing are synthetic-fixture observations, not corpus
  conclusions.

## Uninstall

Delete the extraction directory and the directory that contains your index. If you
used `--index DIR\ase.index`, the derived data lives beside it as `ase.index.pub.json`
and a `generations` directory; delete those with the index directory. Never delete a
source session root or a shared runtime such as the VC++ Redistributable when
removing `ase`.

## Documentation

- [Scope and gates](SCOPE.md) — supported behavior, non-goals, layer boundaries.
- [Data contracts](DATA_CONTRACTS.md) — provenance, coordinates, derived data.
- [Static architecture](STATIC_ARCHITECTURE.md) — components and data flow.
- [Agent skills](AGENT_SKILLS.md) — embedded skill discovery, install, conflicts and removal.
- [Use cases and requirements](USE_CASE.md) — user workflows and acceptance criteria.
- [Windows binary assessment](WINDOWS_BINARY_ASSESSMENT.md) — build provenance,
  runtime inventory, verification record and known untested limits.

## License

This project is licensed under the [MIT License](../LICENSE), with copyright held by
Le Minh Triet (2026). This source tree carries that `LICENSE`. Older tags and
archives retain the files and license status published with each version; consult
the relevant release's own README and release notes.

Third-party components keep their own licenses. `THIRD_PARTY_NOTICES.txt` lists
the crates and C sources included in the binary. The separately installed
Microsoft VC++ Redistributable is governed by Microsoft's own terms.
