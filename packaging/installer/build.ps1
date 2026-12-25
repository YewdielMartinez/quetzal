<#
.SYNOPSIS
  Builds the Quetzal installer (Inno Setup, per-user, no admin) into packaging/installer/dist/.

.DESCRIPTION
  1. cargo build --release -p quetzal_app (skip with -SkipBuild)
  2. Stages packaging/installer/stage/ :
       quetzal.exe, quetzal.ico (assets/app-icon/quetzal.ico),
       LICENSE.txt, THIRD-PARTY-NOTICES.txt, THIRD-PARTY-LICENSES.txt (from cargo metadata),
       licenses/ (OFL fonts, Apache-2.0 gpui)
  3. Runs ISCC on quetzal.iss -> dist/Quetzal-Setup-<version>.exe, and writes dist/SHA256SUMS.txt.

  Nothing is installed on this machine and nothing is signed unless -SignCommand is given.

.PARAMETER Version
  Release version (default: the workspace version). A leading "v" is dropped.

.PARAMETER SkipBuild
  Do not run cargo; stage the existing target\release\quetzal.exe (it must exist).

.PARAMETER IsccPath
  Path to ISCC.exe. Otherwise looked up in: $env:ISCC, PATH, %LOCALAPPDATA%\Programs\Inno Setup 6|7,
  %ProgramFiles(x86)%\Inno Setup 6|7, %ProgramFiles%\Inno Setup 6|7.

.PARAMETER SignCommand
  Code-signing command WITHOUT the file argument, e.g.
    'signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /f C:\cert.pfx /p ****'
  Without it nothing is signed.
#>
[CmdletBinding()]
param(
    [string]$Version = '',
    [switch]$SkipBuild,
    [string]$IsccPath = '',
    [string]$SignCommand = ''
)

$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$repo = (Resolve-Path (Join-Path $here '..\..')).Path
$stage = Join-Path $here 'stage'
$dist = Join-Path $here 'dist'
$targetRel = Join-Path $repo 'target\release'

function Step([string]$m) { Write-Host "==> $m" -ForegroundColor Cyan }

# --- version ------------------------------------------------------------------------------
if (-not $Version) {
    $m = Select-String -Path (Join-Path $repo 'crates\quetzal_app\Cargo.toml') -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $m) { $m = Select-String -Path (Join-Path $repo 'Cargo.toml') -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1 }
    if (-not $m) { throw 'could not read the quetzal version from crates/quetzal_app/Cargo.toml' }
    $Version = $m.Matches[0].Groups[1].Value
}
$Version = $Version.TrimStart('v')
if ($Version -notmatch '^(\d+)\.(\d+)\.(\d+)') { throw "version '$Version' is not x.y.z[-suffix]" }
$numeric = '{0}.{1}.{2}.0' -f $Matches[1], $Matches[2], $Matches[3]
Write-Host "Quetzal $Version (numeric $numeric)"

# --- ISCC ---------------------------------------------------------------------------------
function Find-Iscc {
    if ($IsccPath) { if (Test-Path $IsccPath) { return (Resolve-Path $IsccPath).Path } else { throw "ISCC not found at $IsccPath" } }
    $cands = @()
    if ($env:ISCC) { $cands += $env:ISCC }
    $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($cmd) { $cands += $cmd.Source }
    foreach ($root in @(($env:LOCALAPPDATA + '\Programs'), ${env:ProgramFiles(x86)}, $env:ProgramFiles)) {
        if (-not $root) { continue }
        foreach ($v in '6', '7') { $cands += (Join-Path $root "Inno Setup $v\ISCC.exe") }
    }
    foreach ($c in $cands) { if ($c -and (Test-Path $c)) { return (Resolve-Path $c).Path } }
    throw @'
ISCC.exe (Inno Setup 6) not found. Install it WITHOUT administrator (per user):
  1. Download innosetup-<ver>-x64.exe from https://jrsoftware.org/isdl.php
  2. innosetup-<ver>-x64.exe /CURRENTUSER /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-
or pass -IsccPath <path to ISCC.exe>, or set $env:ISCC.
'@
}
$iscc = Find-Iscc
Write-Host "ISCC: $iscc"

Push-Location $repo
try {
    # --- 1. cargo -------------------------------------------------------------------------
    if (-not $SkipBuild) {
        Step 'cargo build --release -p quetzal_app'
        cargo build --release -p quetzal_app
        if ($LASTEXITCODE -ne 0) { throw 'cargo build failed (use -SkipBuild to package the existing target\release\quetzal.exe)' }
    }
    $exePath = Join-Path $targetRel 'quetzal.exe'
    if (-not (Test-Path $exePath)) { throw "missing $exePath (run without -SkipBuild)" }
    $exeItem = Get-Item $exePath
    Write-Host ('  {0,-18} {1,10:N0} bytes  built {2:u}' -f 'quetzal.exe', $exeItem.Length, $exeItem.LastWriteTimeUtc)

    # --- 2. stage -------------------------------------------------------------------------
    Step 'staging'
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    New-Item -ItemType Directory -Force $stage, "$stage\licenses" | Out-Null
    Copy-Item $exePath $stage

    $ico = Join-Path $repo 'assets\app-icon\quetzal.ico'
    if (-not (Test-Path $ico)) { throw "missing $ico (app icon)" }
    Copy-Item $ico "$stage\quetzal.ico"

    $lic = Join-Path $repo 'LICENSE'
    if (-not (Test-Path $lic)) { $lic = Join-Path $here 'LICENSE.txt' }
    Copy-Item $lic "$stage\LICENSE.txt"
    Copy-Item (Join-Path $here 'THIRD-PARTY-NOTICES.txt') $stage

    Step 'third-party licenses'
    $meta = cargo metadata --format-version 1 --offline --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
    $pkgDir = {
        param($name)
        $p = $meta.packages | Where-Object { $_.name -eq $name } | Select-Object -First 1
        if (-not $p) { throw "$name not found in cargo metadata" }
        Split-Path -Parent $p.manifest_path
    }
    $fontsDir = Join-Path (Join-Path (& $pkgDir 'mk_theme') 'assets') 'fonts'
    Copy-Item (Join-Path $fontsDir 'OFL-DMSans.txt') "$stage\licenses\OFL-DMSans.txt"
    Copy-Item (Join-Path $fontsDir 'OFL-GeistMono.txt') "$stage\licenses\OFL-GeistMono.txt"
    Copy-Item (Join-Path $here '..\..\assets\fonts\OFL-Excalifont.txt') "$stage\licenses\OFL-Excalifont.txt"
    Copy-Item (Join-Path $here '..\..\..\eco\crates\eco_sketch\THIRD-PARTY.md') "$stage\licenses\MIT-eco_sketch.txt"
    Copy-Item (Join-Path (& $pkgDir 'gpui') 'LICENSE-APACHE') "$stage\licenses\LICENSE-APACHE-gpui.txt"

    # Index of every third-party crate linked into quetzal.exe (reachable from quetzal_app).
    $byId = @{}
    foreach ($p in $meta.packages) { $byId[$p.id] = $p }
    $nodes = @{}
    foreach ($n in $meta.resolve.nodes) { $nodes[$n.id] = $n }
    $rootPkg = $meta.packages | Where-Object { $_.name -eq 'quetzal_app' } | Select-Object -First 1
    if (-not $rootPkg) { throw 'quetzal_app not found in cargo metadata' }
    $seen = [System.Collections.Generic.HashSet[string]]::new()
    $queue = [System.Collections.Generic.Queue[string]]::new()
    $queue.Enqueue($rootPkg.id)
    [void]$seen.Add($rootPkg.id)
    while ($queue.Count -gt 0) {
        $id = $queue.Dequeue()
        $node = $nodes[$id]
        if (-not $node) { continue }
        $deps = @()
        if ($node.deps) { $deps = @($node.deps | ForEach-Object { $_.pkg }) }
        elseif ($node.dependencies) { $deps = @($node.dependencies) }
        foreach ($depId in $deps) {
            if ($seen.Add($depId)) { $queue.Enqueue($depId) }
        }
    }
    $repoPrefix = $repo.TrimEnd('\') + '\'
    $rows = foreach ($id in $seen) {
        $p = $byId[$id]
        if (-not $p) { continue }
        if ($p.manifest_path.StartsWith($repoPrefix, [StringComparison]::OrdinalIgnoreCase)) { continue }  # workspace crates
        if ($p.name -like 'eco_*') { continue }  # the ecosystem's own crates (sibling repo)
        $license = if ($p.license) { $p.license } else { 'ver LICENSE del crate' }
        $source = if ($p.repository) { $p.repository } else { '(dependencia local)' }
        '{0} {1}  |  {2}  |  {3}' -f $p.name, $p.version, $license, $source
    }
    $rows = $rows | Sort-Object -Unique
    $hdr = "Quetzal $Version - third-party Rust crates linked into the executable`r`n" +
           "(name version | SPDX license | repository). Generated by packaging/installer/build.ps1 from cargo metadata.`r`n" +
           "Full license texts: licenses\RUST-CRATES.txt and each crate's repository.`r`n`r`n"
    [System.IO.File]::WriteAllText("$stage\THIRD-PARTY-LICENSES.txt", $hdr + ($rows -join "`r`n") + "`r`n", (New-Object System.Text.UTF8Encoding $false))
    Write-Host ("  {0} crates indexed" -f @($rows).Count)

    # The license texts those crates ship, each different text once.
    $texts = [ordered]@{}
    foreach ($p in ($seen | ForEach-Object { $byId[$_] } | Where-Object { $_ } | Sort-Object name, version)) {
        if ($p.manifest_path.StartsWith($repoPrefix, [StringComparison]::OrdinalIgnoreCase) -or $p.name -like 'eco_*') { continue }
        $files = Get-ChildItem (Split-Path -Parent $p.manifest_path) -File |
            Where-Object { $_.Name -match '^(licen[sc]e|copying|copyright|notice)' }
        foreach ($f in $files) {
            $text = ([System.IO.File]::ReadAllText($f.FullName) -replace "`r`n", "`n").Trim()
            if (-not $text) { continue }
            if (-not $texts.Contains($text)) { $texts[$text] = [System.Collections.Generic.List[string]]::new() }
            $texts[$text].Add("$($p.name) $($p.version)")
        }
    }
    $sep = '=' * 78
    $body = foreach ($t in $texts.Keys) { "$sep`n$(($texts[$t] | Select-Object -Unique) -join ', ')`n$sep`n`n$t`n" }
    [System.IO.File]::WriteAllText("$stage\licenses\RUST-CRATES.txt", (($body -join "`n") -replace "`n", "`r`n"), (New-Object System.Text.UTF8Encoding $false))
    Write-Host ("  {0} license texts" -f $texts.Count)

    # --- optional signing of the binary ----------------------------------------------------
    if ($SignCommand) {
        Step 'signing binary'
        Invoke-Expression "$SignCommand `"$stage\quetzal.exe`""
        if ($LASTEXITCODE -ne 0) { throw 'signing quetzal.exe failed' }
    }
}
finally { Pop-Location }

# --- 3. installer -------------------------------------------------------------------------
Step 'ISCC'
New-Item -ItemType Directory -Force $dist | Out-Null
Get-ChildItem $dist -Filter 'Quetzal-Setup-*.exe' -ErrorAction SilentlyContinue | Remove-Item -Force
$isccArgs = @("/DAppVersion=$Version", "/DAppVersionNumeric=$numeric", "/DStageDir=$stage", "/DOutDir=$dist", '/Q')
if ($SignCommand) { $isccArgs += '/DSign'; $isccArgs += "/Squetzal=$SignCommand `$f" }
& $iscc @isccArgs (Join-Path $here 'quetzal.iss')
if ($LASTEXITCODE -ne 0) { throw 'ISCC failed' }

$setup = Join-Path $dist "Quetzal-Setup-$Version.exe"
if (-not (Test-Path $setup)) { throw "expected $setup" }
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $setup).Hash.ToLowerInvariant()
"$hash  Quetzal-Setup-$Version.exe" | Set-Content -Encoding ascii (Join-Path $dist 'SHA256SUMS.txt')

Step 'done'
Get-Item $setup | ForEach-Object { '{0}  {1:N0} bytes ({2:N2} MiB)' -f $_.FullName, $_.Length, ($_.Length / 1MB) }
Write-Host "sha256 $hash"
Write-Host 'Stage size (uncompressed):' ('{0:N2} MiB' -f ((Get-ChildItem $stage -Recurse -File | Measure-Object Length -Sum).Sum / 1MB))
if (-not $SignCommand) { Write-Host 'NOTE: not code-signed (no -SignCommand): SmartScreen will warn on first run.' -ForegroundColor Yellow }
