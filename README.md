# agents-session-explorer

`ase` builds a local, read-only index of OMP and Codex session journals. Search hits are pointers into an index snapshot, not verified evidence: reopen a hit against the same index and generation before relying on it. The normal indexing, search and reopen flow does not send journal text to a model or network service.

## Get `ase` for Windows

Use the version-matched Windows x64 ZIP and `SHA256SUMS.txt` linked from the [latest release page](https://github.com/triet4p/agents-session-explorer/releases/latest). The release page is authoritative for the version, available assets and that version's runtime and platform notes; do not infer those properties for one release from another. Verify the archive digest before extracting or running it. A matching SHA-256 proves byte equality with the published reference, not publisher identity.

For the published `v0.13.1` archive, follow its [version-specific README](https://github.com/triet4p/agents-session-explorer/blob/v0.13.1/README.md) for the verified download, checksum, extraction, runtime and removal instructions. The archive contains its own README and does not contain this repository's `docs/` directory; that old release asset is unchanged. Source builds and extended usage are in the [user guide](docs/USER_GUIDE.md).

## Quick start

This PowerShell example writes only into a new fixture and index directory under the current directory. It names both source roots and the index explicitly, so it does not scan your real session directories. Set `$ase` to the path of the extracted `ase.exe` first.

```powershell
$work    = Join-Path $PWD 'ase-quickstart'
$fixture = Join-Path $work 'fixture'
$index   = Join-Path $work 'ase.index'
if (Test-Path -LiteralPath $work) { throw "Choose a fresh directory; $work already exists." }
New-Item -ItemType Directory -Path $work | Out-Null

& $ase fixture --out $fixture
if ($LASTEXITCODE -ne 0) { throw 'fixture creation failed' }

$published = & $ase index --layer all `
    --omp-root (Join-Path $fixture 'omp') `
    --codex-root (Join-Path $fixture 'codex') `
    --index $index --json | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or $published.publication.status -ne 'ready' -or $published.files -ne 3) {
    throw 'fixture index was not ready with the expected files'
}

$search = & $ase search 'SYNTHETIC USER TOKEN' --index $index --json --open-args | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or $search.hits.Count -eq 0) { throw 'fixture search returned no hit' }
$hit = $search.hits[0]

# Reuse this hit's flags: they pin the same --index and generation as the search.
$opened = & $ase open @($hit.open_args.flags) --json | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or
    $opened.status -ne 'verified_against_index_snapshot' -or
    $opened.generation -ne $search.generation -or
    -not $opened.evidence.raw_span_hash_match -or
    -not $opened.evidence.block_digest_match) {
    throw 'hit did not reopen as verified against the searched snapshot'
}
$opened | Select-Object status, generation, evidence
```

A search hit alone is unverified. Treat it as verified only when `open` reports `verified_against_index_snapshot` for the same generation and both `raw_span_hash_match` and `block_digest_match` are true. This fixture demonstrates the CLI behavior on synthetic data only, not on a real journal or corpus.

## Further reading

- [User guide](docs/USER_GUIDE.md) — installation and source builds, detailed examples, command overview, identity and analytics, evidence exchange, and privacy boundaries.
- [Agent skills](docs/AGENT_SKILLS.md) — install the bundled `ase` workflow skill with `ase skills install` and point an agent at it.
- [Participant pilot guide](docs/PARTICIPANT_PILOT_GUIDE.md) — historical `v0.6.0` source-only pilot procedure and consent gates.
- [Data contracts](docs/DATA_CONTRACTS.md) — address, generation, provenance and derived-data contracts.
- [Windows binary assessment](docs/WINDOWS_BINARY_ASSESSMENT.md) — release-specific build evidence and limitations.
- [OMP stock adapter](docs/OMP_STOCK_ADAPTER.md) — adapter observations and their evidence boundaries.

## License

This project is licensed under the [MIT License](LICENSE), with copyright held by Le Minh Triet.
