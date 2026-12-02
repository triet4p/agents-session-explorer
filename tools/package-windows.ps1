$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$target = 'x86_64-pc-windows-msvc'
$version = (Select-String -LiteralPath (Join-Path $root 'Cargo.toml') -Pattern '^version = "([0-9.]+)"' | Select-Object -First 1).Matches.Groups[1].Value
if ($version -ne '1.0.0') { throw "Expected release version 1.0.0, found $version" }
$out = Join-Path $root ".tmp\release-windows-$((Get-Date).ToString('yyyyMMdd-HHmmss'))-$([Guid]::NewGuid().ToString('N'))"
$state = & git -C $root status --porcelain --untracked-files=all
if ($LASTEXITCODE -ne 0) { throw 'Cannot inspect release worktree status.' }
if ($state) { throw 'Release build requires a clean worktree, including untracked files.' }
$head = (& git -C $root rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0) { throw 'Cannot resolve release source commit.' }
$tag = (& git -C $root rev-parse "v$version^{commit}").Trim()
if ($LASTEXITCODE -ne 0 -or $head -ne $tag) { throw "Release tag v$version must point at the clean source commit." }
if (Test-Path -LiteralPath $out) { throw "Output path already exists; refusing to overwrite: $out" }
New-Item -ItemType Directory -Path $out | Out-Null
function Get-Sha256([string]$path) {
    $algorithm = [Security.Cryptography.SHA256]::Create()
    try {
        $stream = [IO.File]::OpenRead($path)
        try { return ([BitConverter]::ToString($algorithm.ComputeHash($stream))).Replace('-', '').ToLowerInvariant() }
        finally { $stream.Dispose() }
    }
    finally { $algorithm.Dispose() }
}

function Get-PeInfo([string]$path) {
    $stream = [IO.File]::OpenRead($path)
    $reader = [IO.BinaryReader]::new($stream)
    try {
        $stream.Position = 0x3c
        $peOffset = [long]$reader.ReadUInt32()
        $stream.Position = $peOffset
        if ([Text.Encoding]::ASCII.GetString($reader.ReadBytes(4)) -ne "PE`0`0") { throw "Invalid PE signature: $path" }
        $machine = $reader.ReadUInt16()
        $sectionCount = $reader.ReadUInt16()
        $stream.Position = $peOffset + 20
        $optionalSize = $reader.ReadUInt16()
        $optionalOffset = $peOffset + 24
        $stream.Position = $optionalOffset
        if ($reader.ReadUInt16() -ne 0x20b) { throw "Expected PE32+ image: $path" }
        $directoryOffset = $optionalOffset + 112
        $stream.Position = $directoryOffset + 8
        $importRva = $reader.ReadUInt32()
        $importSize = $reader.ReadUInt32()
        $stream.Position = $directoryOffset + 32
        $certificateOffset = $reader.ReadUInt32()
        $certificateSize = $reader.ReadUInt32()
        $sections = [Collections.Generic.List[object]]::new()
        $sectionOffset = $optionalOffset + $optionalSize
        for ($i = 0; $i -lt $sectionCount; $i++) {
            $stream.Position = $sectionOffset + (40 * $i) + 8
            $virtualSize = $reader.ReadUInt32()
            $virtualAddress = $reader.ReadUInt32()
            $rawSize = $reader.ReadUInt32()
            $rawOffset = $reader.ReadUInt32()
            $sections.Add([PSCustomObject]@{ VirtualSize = [long]$virtualSize; VirtualAddress = [long]$virtualAddress; RawSize = [long]$rawSize; RawOffset = [long]$rawOffset })
        }
        $mapRva = {
            param([long]$rva)
            foreach ($section in $sections) {
                $relative = $rva - $section.VirtualAddress
                if ($relative -ge 0 -and $relative -lt $section.RawSize) { return $section.RawOffset + $relative }
            }
            throw "Unmapped PE RVA $rva in $path"
        }
        $imports = [Collections.Generic.List[string]]::new()
        if ($importRva -ne 0) {
            $descriptorOffset = & $mapRva $importRva
            for ($i = 0; $i -lt 1024; $i++) {
                $stream.Position = $descriptorOffset + (20 * $i)
                $descriptor = $reader.ReadBytes(20)
                if ($descriptor.Length -ne 20 -or [BitConverter]::ToUInt32($descriptor, 12) -eq 0) { break }
                $nameOffset = & $mapRva ([BitConverter]::ToUInt32($descriptor, 12))
                $stream.Position = $nameOffset
                $nameBytes = [Collections.Generic.List[byte]]::new()
                while ($stream.Position -lt $stream.Length) {
                    $byte = $reader.ReadByte()
                    if ($byte -eq 0) { break }
                    $nameBytes.Add($byte)
                }
                $imports.Add([Text.Encoding]::ASCII.GetString($nameBytes.ToArray()))
            }
        }
        return [PSCustomObject]@{ Machine = $machine; Imports = @($imports); CertificateOffset = $certificateOffset; CertificateSize = $certificateSize; ImportSize = $importSize }
    }
    finally { $reader.Dispose(); $stream.Dispose() }
}

$sourcePrefix = "$root=/ase-src"
$buildHome = $env:USERPROFILE
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $buildHome '.cargo' }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $buildHome '.rustup' }
$remaps = @("$sourcePrefix", "$buildHome=/build-home", "$cargoHome=/cargo", "$rustupHome=/rustup")
$env:RUSTFLAGS = "-C target-feature=+crt-static " + (($remaps | ForEach-Object { "--remap-path-prefix=$_" }) -join ' ')
$env:CFLAGS_x86_64_pc_windows_msvc = "/MT /pathmap:$root=/ase-src /pathmap:$buildHome=/build-home"
$env:CARGO_TARGET_DIR = Join-Path $out 'cargo-target'
& cargo build --release --locked --target $target -p ase-cli
if ($LASTEXITCODE -ne 0) { throw 'locked CLI build failed' }
$cli = Join-Path $env:CARGO_TARGET_DIR "$target\release\ase.exe"
if (!(Test-Path -LiteralPath $cli -PathType Leaf)) { throw 'release CLI was not produced' }

$smoke = Join-Path $out 'smoke'
New-Item -ItemType Directory -Path $smoke | Out-Null
$fixture = Join-Path $smoke 'fixture'
$index = Join-Path $smoke 'fixture.index'
& $cli fixture --out $fixture
if ($LASTEXITCODE -ne 0) { throw 'fixture generation failed' }
$indexOutput = & $cli index --layer all --omp-root (Join-Path $fixture 'omp') --codex-root (Join-Path $fixture 'codex') --index $index
if ($LASTEXITCODE -ne 0) { throw 'fixture index smoke failed' }
$published = Get-Content -LiteralPath "$index.pub.json" -Raw | ConvertFrom-Json
if ($published.status -ne 'ready' -or $published.counts.files -ne 3) { throw 'fixture index smoke failed' }
$search = & $cli search 'SYNTHETIC USER TOKEN' --index $index --json --open-args | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or $search.hits.Count -eq 0) { throw 'fixture search smoke failed' }
$opened = & $cli open @($search.hits[0].open_args.flags) --json | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or $opened.status -ne 'verified_against_index_snapshot' -or $opened.generation -ne $search.generation -or !$opened.evidence.raw_span_hash_match -or !$opened.evidence.block_digest_match) { throw 'fixture open smoke failed' }
$skillCwd = Join-Path $smoke 'skill-install'
New-Item -ItemType Directory -Path $skillCwd | Out-Null
$oldLocation = Get-Location
try {
    Set-Location -LiteralPath $skillCwd
    $skillResult = & $cli skills install --json | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $skillResult.status -ne 'installed') { throw 'bundled skills install smoke failed' }
}
finally { Set-Location $oldLocation }
$sourceSkills = Join-Path $root 'skills'
$installedSkills = Join-Path $skillCwd '.agents\skills'
$sourcePrefixPath = $sourceSkills.TrimEnd('\') + '\'
$installedPrefixPath = $installedSkills.TrimEnd('\') + '\'
$sourceFiles = @(Get-ChildItem -LiteralPath $sourceSkills -File -Recurse | ForEach-Object { $_.FullName.Substring($sourcePrefixPath.Length) } | Sort-Object)
$installedFiles = @(Get-ChildItem -LiteralPath $installedSkills -File -Recurse | ForEach-Object { $_.FullName.Substring($installedPrefixPath.Length) } | Sort-Object)
if (($sourceFiles -join "`n") -cne ($installedFiles -join "`n")) { throw 'installed skill file names differ from source' }
foreach ($relative in $sourceFiles) {
    $sourceHash = Get-Sha256 (Join-Path $sourceSkills $relative)
    $installedHash = Get-Sha256 (Join-Path $installedSkills $relative)
    if ($sourceHash -cne $installedHash) { throw "installed skill bytes differ: $relative" }
}

$env:ASE_PAYLOAD_PATH = $cli
& cargo build --release --locked --target $target -p ase-installer
if ($LASTEXITCODE -ne 0) { throw 'locked installer build failed' }
$installer = Join-Path $env:CARGO_TARGET_DIR "$target\release\ase-installer.exe"
$asset = Join-Path $out "ase-$version-win-x64.exe"
Copy-Item -LiteralPath $installer -Destination $asset
$inventory = Join-Path $out 'build-inventory.txt'
@("Source commit: $head", "Cargo.lock SHA-256: $(Get-Sha256 (Join-Path $root 'Cargo.lock'))", "Rust: $(& rustc --version)", "Cargo: $(& cargo --version)", "Target: $target") | Set-Content -LiteralPath $inventory -Encoding utf8
$markers = @($root, $env:CARGO_TARGET_DIR, $env:USERPROFILE)
if ($env:USERPROFILE) { $markers += @((Join-Path $env:USERPROFILE '.cargo'), (Join-Path $env:USERPROFILE '.rustup')) }
foreach ($binary in @($cli, $asset)) {
    $info = Get-PeInfo $binary
    if ($info.Machine -ne 0x8664) { throw "PE is not x86-64: $binary" }
    "PE machine=0x$($info.Machine.ToString('x4')); imports=$($info.Imports -join ', ')" | Add-Content -LiteralPath $inventory
    if ($info.Imports -match '^(VCRUNTIME140|MSVCP[0-9]+)\.dll$') { throw "Unexpected Visual C++ runtime dependency in $binary; do not release without a lawful offline runtime plan." }
    if ($info.CertificateSize -eq 0) {
        "Authenticode: unsigned (PE certificate table absent): $binary" | Add-Content -LiteralPath $inventory
    } else {
        $signature = Get-AuthenticodeSignature -LiteralPath $binary
        "Authenticode: $($signature.Status): $binary" | Add-Content -LiteralPath $inventory
        if ($signature.Status -ne 'Valid') { throw "PE certificate exists but Authenticode verification is not Valid: $binary" }
    }
    $bytes = [IO.File]::ReadAllBytes($binary)
    $ascii = [Text.Encoding]::ASCII.GetString($bytes)
    $unicode = [Text.Encoding]::Unicode.GetString($bytes)
    foreach ($marker in $markers) {
        if ($marker -and ($ascii.IndexOf($marker, [StringComparison]::OrdinalIgnoreCase) -ge 0 -or $unicode.IndexOf($marker, [StringComparison]::OrdinalIgnoreCase) -ge 0)) { throw "Build path marker found in $binary" }
    }
}
$sum = [Security.Cryptography.SHA256]::Create()
try {
    $stream = [IO.File]::OpenRead($asset)
    try { $digest = ([BitConverter]::ToString($sum.ComputeHash($stream))).Replace('-', '').ToLowerInvariant() }
    finally { $stream.Dispose() }
}
finally { $sum.Dispose() }
Set-Content -LiteralPath (Join-Path $out 'SHA256SUMS.txt') -Value "$digest  $(Split-Path -Leaf $asset)" -Encoding ascii
Write-Output "Installer: $asset"
Write-Output "SHA-256: $digest"
Write-Output "Inventory: $inventory (local evidence; publish only the installer and SHA256SUMS.txt)"
