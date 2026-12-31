#requires -Version 5.1
<#
.SYNOPSIS
  Stage a legally obtained Android game package (.apk, .xapk or .apks).
.DESCRIPTION
  Same -Game, -Package and -Force interface as before. Use this checkout's
  verified Rust CLI for transactional staging and shared game file ownership.
  If the CLI or matching receipt is missing, rebuild first; this script never
  falls back to the old delete-then-extract importer. It never downloads games.
.EXAMPLE
  .\windows\Import-ArmrGame.ps1 -Game pvz1 -Package "D:\My Games\my-game.xapk"
#>
param(
    [Parameter(Mandatory = $true)][string]$Game,
    [Parameter(Mandatory = $true)][string]$Package,
    [switch]$Force
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$repo = (Get-Item -LiteralPath (Split-Path $PSScriptRoot -Parent)).FullName
$build = $repo
foreach ($part in @('native-runtime', 'win', 'build', 'aarch64')) {
    $build = Join-Path $build $part
    if (-not (Test-Path -LiteralPath $build -PathType Container)) {
        throw 'Local ARMR Windows build missing. Run windows/Build-ArmrAarch64.ps1 first; no game files were changed.'
    }
    if ((Get-Item -LiteralPath $build).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'The local ARMR build path is redirected; refusing to use a different installation.'
    }
}
$cli = Join-Path $build 'armr.exe'
$receipt = "$cli.sha256"
foreach ($file in @($cli, $receipt)) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf) -or
        ((Get-Item -LiteralPath $file).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Local ARMR CLI or build receipt missing/redirected. Rebuild this checkout; no game files were changed.'
    }
}
if ((Get-Item -LiteralPath $receipt).Length -gt 128) { throw 'Unrecognized ARMR CLI build receipt.' }
$expected = [IO.File]::ReadAllText($receipt).Trim()
if ($expected -notmatch '^[0-9a-fA-F]{64}$' -or
    (Get-FileHash -LiteralPath $cli -Algorithm SHA256).Hash -ne $expected) {
    throw 'ARMR CLI does not match its build receipt. Rebuild this checkout; no game files were changed.'
}
if (-not (Test-Path -LiteralPath $Package -PathType Leaf)) { throw "Package not found: $Package" }
$absolutePackage = (Get-Item -LiteralPath $Package).FullName
if ($absolutePackage -notmatch '\.(apk|xapk|apks)$') { throw 'Expected an .apk, .xapk or .apks package.' }
# Absolute local binary only. ARMR_HOME and ARMR_BUILD_DIR can describe a
# different checkout in a developer shell. Scope both variables and restore.
$oldHome = [Environment]::GetEnvironmentVariable('ARMR_HOME', 'Process')
$oldBuild = [Environment]::GetEnvironmentVariable('ARMR_BUILD_DIR', 'Process')
try {
    [Environment]::SetEnvironmentVariable('ARMR_HOME', $repo, 'Process')
    [Environment]::SetEnvironmentVariable('ARMR_BUILD_DIR', $build, 'Process')
    $capability = @(& $cli import --capabilities)
    if ($LASTEXITCODE -ne 0 -or $capability.Count -ne 1 -or
        $capability[0] -cne 'armr-import/1 transactional session-lease') {
        throw 'This local CLI does not implement transactional session-aware imports. Rebuild; no game files were changed.'
    }
    $arguments = @('import', $Game, $absolutePackage)
    if ($Force) { $arguments += '--force' }
    & $cli @arguments
    if ($LASTEXITCODE -ne 0) { throw "ARMR import failed (exit $LASTEXITCODE). See the CLI diagnostic above." }
} finally {
    [Environment]::SetEnvironmentVariable('ARMR_HOME', $oldHome, 'Process')
    [Environment]::SetEnvironmentVariable('ARMR_BUILD_DIR', $oldBuild, 'Process')
}
