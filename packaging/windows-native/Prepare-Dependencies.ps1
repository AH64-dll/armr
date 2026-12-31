# Copies only known dependencies from a locally supplied copy of the fork's own
# earlier, published runtime archive. No network, system DLL installation or PATH edits.
param([Parameter(Mandatory=$true)][string]$ArtifactZip)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$src = (Resolve-Path -LiteralPath $ArtifactZip).Path
$artifactHash = '4c535e61ee04dedf408e999432675c1fd0c9a94fd3c6e2e910f1e53ab567e941'
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $src).Hash -ne $artifactHash) {
    throw 'This is not the expected original ARMR Windows runtime archive; nothing was copied.'
}
$bin = Join-Path $PSScriptRoot 'bin'
if (!(Test-Path -LiteralPath $bin -PathType Container)) { throw 'Missing local bin folder.' }
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('armr-dependencies-'+[guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($tmp) | Out-Null
$zip = $null
try {
    $zip = [IO.Compression.ZipFile]::OpenRead($src)
    $files = @()
    foreach ($row in Get-Content -LiteralPath (Join-Path $PSScriptRoot 'DEPENDENCY-SHA256.txt')) {
        if ($row -notmatch '^([0-9a-f]{64})  ([a-z0-9_]+\.dll)$') { throw 'Invalid local dependency manifest.' }
        $hash = $Matches[1]; $name = $Matches[2]
        $entries = @($zip.Entries | Where-Object { $_.FullName -ceq $name })
        if ($entries.Count -ne 1) { throw "Missing or ambiguous dependency: $name" }
        $staged = Join-Path $tmp $name
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entries[0],$staged)
        if ((Get-FileHash -Algorithm SHA256 -LiteralPath $staged).Hash -ne $hash) { throw "Hash mismatch for $name" }
        $destination = Join-Path $bin $name
        if ((Test-Path -LiteralPath $destination) -and
            ((Get-FileHash -Algorithm SHA256 -LiteralPath $destination).Hash -ne $hash)) {
            throw "Refusing to overwrite the existing different file: $name"
        }
        $files += $name
    }
    foreach ($name in $files) {
        $dest = Join-Path $bin $name
        if (!(Test-Path -LiteralPath $dest)) { [IO.File]::Copy((Join-Path $tmp $name), $dest, $false) }
    }
    Write-Output "Verified $($files.Count) Windows runtime dependencies next to the local native host."
} finally {
    if ($null -ne $zip) { $zip.Dispose() }
    [IO.Directory]::Delete($tmp,$true)
}
