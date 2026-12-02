# agents-session-explorer

`ase` builds a local, read-only index of OMP and Codex session journals. Search hits are pointers into an index snapshot, not verified evidence: reopen a hit against the same index and generation before relying on it. The normal indexing, search and reopen flow does not send journal text to a model or network service.

## Get `ase` for Windows

For `v1.0.0`, download `ase-1.0.0-win-x64.exe` and `SHA256SUMS.txt` from the
[versioned release page](https://github.com/triet4p/agents-session-explorer/releases/tag/v1.0.0).
Before running the installer, compare its SHA-256 with the checksum file using
`certutil -hashfile <installer> SHA256`. A mismatch means stop: do not run the
installer. A matching hash proves byte equality with the published reference,
not publisher identity. The installer is unsigned; Windows SmartScreen or
organization policy may warn or block it. Do not disable or bypass Windows
protection.

The installer requests machine-wide administrator approval through Windows UAC,
installs the executable under Program Files, and adds its directory to the
system PATH. Open a **new** PowerShell window after approval and check
`Get-Command ase` and `ase --version`; existing shells are not updated. Windows
10/11 x64 is the tested platform boundary. The `v1.0.0` installer embeds the
CLI and all six Agent Skills and needs no Rust, Cargo, checkout or network to
install. See the [user guide](docs/USER_GUIDE.md) for install, upgrade,
uninstall, runtime and verification details. Earlier ZIP releases remain on
their version-specific release pages and are unchanged.

## Quick start

This PowerShell example writes only into a new fixture and index directory under the current directory. It names both source roots and the index explicitly, so it does not scan your real session directories. Run it in a new PowerShell window after installing `ase`.

```powershell
$work    = Join-Path $PWD 'ase-quickstart'
$fixture = Join-Path $work 'fixture'
$index   = Join-Path $work 'ase.index'
if (Test-Path -LiteralPath $work) { throw "Choose a fresh directory; $work already exists." }
New-Item -ItemType Directory -Path $work | Out-Null

ase fixture --out $fixture
if ($LASTEXITCODE -ne 0) { throw 'fixture creation failed' }

ase index --layer all `
    --omp-root (Join-Path $fixture 'omp') `
    --codex-root (Join-Path $fixture 'codex') `
    --index $index
if ($LASTEXITCODE -ne 0) { throw 'fixture index failed' }
$published = Get-Content -LiteralPath "$index.pub.json" -Raw | ConvertFrom-Json
if ($published.status -ne 'ready' -or $published.counts.files -ne 3) {
    throw 'fixture index was not ready with the expected files'
}

$search = ase search 'SYNTHETIC USER TOKEN' --index $index --json --open-args | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or $search.hits.Count -eq 0) { throw 'fixture search returned no hit' }
$hit = $search.hits[0]

# Reuse this hit's flags: they pin the same --index and generation as the search.
$opened = ase open @($hit.open_args.flags) --json | ConvertFrom-Json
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
- [Agent skills](docs/AGENT_SKILLS.md) — install the bundled `ase` skill set with `ase skills install` and point an agent at it.
- [Participant pilot guide](docs/PARTICIPANT_PILOT_GUIDE.md) — historical `v0.6.0` source-only pilot procedure and consent gates.
- [Data contracts](docs/DATA_CONTRACTS.md) — address, generation, provenance and derived-data contracts.
- [Windows binary assessment](docs/WINDOWS_BINARY_ASSESSMENT.md) — release-specific build evidence and limitations.
- [OMP stock adapter](docs/OMP_STOCK_ADAPTER.md) — adapter observations and their evidence boundaries.

## License

This project is licensed under the [MIT License](LICENSE), with copyright held by Le Minh Triet.
