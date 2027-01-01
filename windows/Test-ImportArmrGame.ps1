#requires -Version 5.1
# Only the repository's own synthetic APKs, a dedicated temp root and a copy
# of the builder's CLI. Never reads or edits a developer's real game library.
param([string]$BuildFolder = '', [switch]$OwnedMixedActivity)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
if (-not $BuildFolder) { $BuildFolder = Join-Path $repo 'native-runtime/win/build/aarch64' }
$originalCli = Join-Path $BuildFolder 'armr.exe'
if (-not (Test-Path -LiteralPath "$originalCli.sha256" -PathType Leaf)) { throw 'Build the CLI and its receipt before testing.' }
$root = Join-Path ([IO.Path]::GetTempPath()) ('armr owned import ' + [guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($root) | Out-Null
$oldHome = [Environment]::GetEnvironmentVariable('ARMR_HOME', 'Process')
$oldBuild = [Environment]::GetEnvironmentVariable('ARMR_BUILD_DIR', 'Process')
function Expect-Refusal([scriptblock]$Action, [string]$Reason) {
    $message = $null
    try { & $Action | Out-Host } catch { $message = $_.Exception.Message }
    if (-not $message -or $message -notlike "*$Reason*") { throw "Expected refusal '$Reason', got '$message'" }
}
function Check-Equal([string]$Actual, [string]$Expected, [string]$Label) {
    if ($Actual -cne $Expected) { throw "Unexpected result: $Label" }
}
try {
    $copy = Join-Path $root 'source checkout'
    $localBin = Join-Path $copy 'native-runtime/win/build/aarch64'
    foreach ($dir in @($localBin, (Join-Path $copy 'windows'), (Join-Path $copy 'games'))) {
        [IO.Directory]::CreateDirectory($dir) | Out-Null
    }
    $wrapper = Join-Path $copy 'windows/Import-ArmrGame.ps1'
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'Import-ArmrGame.ps1') -Destination $wrapper
    $cli = Join-Path $localBin 'armr.exe'
    Copy-Item -LiteralPath $originalCli -Destination $cli
    Copy-Item -LiteralPath "$originalCli.sha256" -Destination "$cli.sha256"
    if ($OwnedMixedActivity) {
        $bridge = Join-Path $BuildFolder 'armr_dynarmic_owned.dll'
        if (-not (Test-Path -LiteralPath $bridge -PathType Leaf)) {
            throw 'The opt-in mixed CLI requires its built Dynarmic bridge DLL.'
        }
        Copy-Item -LiteralPath $bridge -Destination (Join-Path $localBin 'armr_dynarmic_owned.dll')
    }
    $receiptText = [IO.File]::ReadAllText("$cli.sha256")
    $profile = "name = Owned fixture`npayload_dir = apps/testgame/payload`ndata_dir = apps/testgame/data`nroot_lib = lib/arm64-v8a/libfixture.so`npackage_name = dev.armr.importfixture`n"
    [IO.File]::WriteAllText((Join-Path $copy 'games/testgame.profile'), $profile, [Text.Encoding]::ASCII)
    $other = Join-Path $root 'other owned checkout'
    [IO.Directory]::CreateDirectory($other) | Out-Null
    [Environment]::SetEnvironmentVariable('ARMR_HOME', $other, 'Process')
    [Environment]::SetEnvironmentVariable('ARMR_BUILD_DIR', $other, 'Process')
    $source = Join-Path $root 'only our files'
    $lib = Join-Path $source 'lib/arm64-v8a'
    [IO.Directory]::CreateDirectory($lib) | Out-Null
    $content = Join-Path $lib 'libfixture.so'
    [IO.File]::WriteAllText($content, 'first', [Text.Encoding]::ASCII)
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $first = Join-Path $root 'first owned package.apk'
    [IO.Compression.ZipFile]::CreateFromDirectory($source, $first)
    [IO.File]::WriteAllText($content, 'second', [Text.Encoding]::ASCII)
    $second = Join-Path $root 'second owned package.apk'
    [IO.Compression.ZipFile]::CreateFromDirectory($source, $second)
    $bad = Join-Path $root 'owned partial download.apk'
    [IO.File]::WriteAllText($bad, 'not a zip', [Text.Encoding]::ASCII)
    & $wrapper -Game 'testgame' -Package $first
    $staged = Join-Path $copy 'apps/testgame/payload/lib/arm64-v8a/libfixture.so'
    $save = Join-Path $copy 'apps/testgame/data/slot.sav'
    [IO.File]::WriteAllText($save, 'owned progression', [Text.Encoding]::ASCII)
    Check-Equal ([IO.File]::ReadAllText($staged)) 'first' 'first import'
    Expect-Refusal { & $wrapper -Game 'testgame' -Package $second } 'import failed'
    Expect-Refusal { & $wrapper -Game 'testgame' -Package $bad -Force } 'import failed'
    # Windows FileStream.Lock and the actual runtime lease both use Windows
    # byte-range locks. The separate guest gate also tests a real running host.
    if ($env:OS -eq 'Windows_NT') {
        $marker = Join-Path $copy 'apps/testgame/.data.armr-session.lock'
        $held = [IO.File]::Open($marker, [IO.FileMode]::Open, [IO.FileAccess]::ReadWrite, [IO.FileShare]::ReadWrite)
        try {
            $held.Lock(0, 1)
            Expect-Refusal { & $wrapper -Game 'testgame' -Package $second -Force } 'import failed'
            Check-Equal ([IO.File]::ReadAllText($staged)) 'first' 'busy session preserves the old game'
        } finally {
            $held.Dispose()
        }
    }
    Check-Equal ([IO.File]::ReadAllText($staged)) 'first' 'preserve after invalid package'
    Remove-Item -LiteralPath "$cli.sha256"
    Expect-Refusal { & $wrapper -Game 'testgame' -Package $second -Force } 'receipt missing'
    [IO.File]::WriteAllText("$cli.sha256", ('0'*64), [Text.Encoding]::ASCII)
    Expect-Refusal { & $wrapper -Game 'testgame' -Package $second -Force } 'does not match'
    Check-Equal ([IO.File]::ReadAllText($staged)) 'first' 'preserve on missing/wrong build'
    [IO.File]::WriteAllText("$cli.sha256", $receiptText, [Text.Encoding]::ASCII)
    & $wrapper -Game 'testgame' -Package $second -Force
    Check-Equal ([IO.File]::ReadAllText($staged)) 'second' 'authorized replacement'
    Check-Equal ([IO.File]::ReadAllText($save)) 'owned progression' 'save preservation'
    Check-Equal $env:ARMR_HOME $other 'caller library restored'
    Check-Equal $env:ARMR_BUILD_DIR $other 'caller build restored'
    if (@(Get-ChildItem -LiteralPath $other -Force).Count -ne 0) { throw 'Other owned checkout unexpectedly changed.' }
    Write-Host 'PowerShell importer: first import, replacement, refusal/rollback, receipt failures, caller environment and save preservation passed.'
} finally {
    [Environment]::SetEnvironmentVariable('ARMR_HOME', $oldHome, 'Process')
    [Environment]::SetEnvironmentVariable('ARMR_BUILD_DIR', $oldBuild, 'Process')
    Remove-Item -LiteralPath $root -Recurse -Force
}
