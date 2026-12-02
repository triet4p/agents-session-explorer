# Lookup and verification details

All examples use synthetic tokens and an explicit index and roots. Replace
them only with values the user approved for this task.

## 1. Build or check the index

If no published index exists for the approved roots, build one explicitly:

```text
ase index --layer all --omp-root .\fixture\omp --codex-root .\fixture\codex --index .\work\ase.index
ase verify --all --index .\work\ase.index
```

`index` writes only the index path you name. Without source flags it falls back
to environment and home roots and reports that choice, so pass roots whenever
the scope matters. `verify --all` re-reads every pinned span; `--sample N`
checks a bounded sample.

## 2. Search metadata-only

```text
ase search "SYNTHETIC TOKEN" --index .\work\ase.index --json --open-args
ase search-tool "SYNTHETIC_CMD" --index .\work\ase.index --json
```

- `search` reads derived prose postings.
- `search-tool` reads only the published tool postings layer. With
  `--tool-layer metadata`, command/path/error text is not searchable; a zero
  result there does not mean the contents were searched. A missing layer exits
  4 as `layer_unavailable`.
- `--open-args` adds the exact reopen flags. Copy them unchanged.

## 3. Reopen the pinned hit

```text
ase open --event EVENT --selector "SELECTOR" --generation GENERATION --index .\work\ase.index --json
```

A verified result carries:

```json
{
  "status": "verified_against_index_snapshot",
  "generation": "GENERATION",
  "evidence": {
    "raw_span_hash_match": true,
    "block_digest_match": true,
    "source_freshness": "fresh"
  }
}
```

The reopen must use the same `--generation` as the search. If the source file
changed since publication, the reopen reports `unverified` instead of silently
trusting the old bytes.

`open --show-args` emits a pinned `show` command after verification. Use that
for a small ordinal window; a neighbouring event is not itself verified. Only
`open --content` (optionally with `--max-content-chars`) prints the raw field,
and only after the full span verifies.

## 4. Follow a chain only from a verified start

```text
ase chain from-open --event EVENT --selector "SELECTOR" --generation GENERATION --index .\work\ase.index --json
ase chain session session:ID --index .\work\ase.index --generation GENERATION --json
```

`chain` re-verifies one pinned block and may report a parent route. Claims are
advisory. `verified_root` is reported separately from a link; a null, empty, or
malformed parent is not a root.

## 5. Refusal matrix

| Observation | Meaning | Action |
|---|---|---|
| `status: generation_mismatch`, exit 4 | The hit belongs to another publication. | Re-search the current index; do not claim the old hit. |
| `status: unverified` or hash false | Raw bytes no longer match the index. | Report unverified; do not use the old span as proof. |
| Exit 4 `layer_unavailable` | The tool layer was never published. | Report missing coverage, not zero hits. |
| Zero hits | The selected layer had no match. | State the scope searched; it is not negative proof outside that scope. |
| Ambiguous or unresolved locator | No unique evidence edge exists. | Keep it unlinked; ask for a narrower scope. |
| Bundle verify fails | The bundle bytes or identity changed. | Reject the bundle; do not import or join it. |

## 6. Reporting template

```text
Claim: <what was asked>
Evidence: <event/selector> in <index> generation <generation>
Checks: verified_against_index_snapshot; raw_span_hash_match=true; block_digest_match=true
Scope: <roots and layer searched>
Limits: <stale, partial, or ambiguous observations; do not include raw prose>
```

## 7. Privacy

Do not print journal prose, absolute source paths, credentials, or identifiers
the user did not approve. Do not upload, paste into a provider, or export a
bundle unless the user explicitly asks. `judge` and `llm` are opt-in model
layers; see the sharing skill if the task requires them.
