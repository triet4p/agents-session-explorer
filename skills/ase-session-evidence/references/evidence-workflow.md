# Evidence workflow details

Every example uses synthetic tokens and an explicit index. Replace paths only
with ones the user approved for this task.

## 1. Choose the index and scope

- Pass `--index FILE` explicitly. A published generation pins its own address;
  do not rename, copy, or rebuild the index between search and reopen.
- Scope comes from the roots recorded at index time. `--omp-root` and
  `--codex-root` narrow a new build; they do not silently add other providers.
- Do not point `ase` at a home directory, a parent repository, or another
  project to "find more". If the expected scope is missing, report that.

## 2. Search metadata-only

Prose hits:

```text
ase search "SEARCH_TOKEN" --index INDEX --json --top-k 20
```

Tool-call hits on an opt-in tool layer:

```text
ase search-tool "SEARCH_TOKEN" --index INDEX --json --top-k 20
```

The JSON carries `generation` and, per hit, `event`, `selector`, `role`,
`span`, and `open_args`. A hit is unverified index metadata. A missing or
mismatched postings layer exits 4 (`layer_unavailable`): it is not zero hits.

## 3. Reopen the exact locator

Use the hit's own arguments, not a reconstructed guess:

```text
ase open --event EVENT --selector "SELECTOR" --generation GENERATION --index INDEX --json
```

Check all of the following before calling it evidence:

- `status` is `verified_against_index_snapshot`;
- `evidence.raw_span_hash_match` is true;
- `evidence.block_digest_match` is true;
- `generation` equals the searched generation.

Only then is the block verified against the raw bytes. `--content` adds the
requested tool field after verification; without it the output stays
metadata-only. `--show-args` and `--chain-args` emit pinned follow-up commands.

## 4. Follow a chain or a parent route

```text
ase chain from-open --event EVENT --selector "SELECTOR" --generation GENERATION --index INDEX --json
ase chain session <session:ID> --index INDEX --generation GENERATION --json
```

`chain` verifies one pinned block, not the whole session or the parent graph.
A parent route needs a unique, header-verified locator on the same generation.
Claims are advisory and never create identity, assignment, or membership.

## 5. Refuse to overclaim

Report "not evidence" when:

- the generation is stale or missing (exit 4, `generation_mismatch`);
- the index, sidecar, or postings layer is unavailable;
- the locator is ambiguous, points to another snapshot, or the raw bytes no
  longer match;
- only a hit, a label, a claim, a resolver result, or a motif was observed.

Ambiguity and missing data are findings about the query, not proof that an
event does not exist.

## 6. Privacy

- Keep reports to locators, generations, status, and counts unless the user
  asked for content.
- Never copy transcripts, raw commands, absolute paths, or credentials into a
  shared artifact.
- Run everything locally; do not upload journals or index files.
