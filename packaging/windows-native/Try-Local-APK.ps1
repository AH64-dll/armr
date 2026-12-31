# The prepare operation never executes the APK, uploads it or installs system software.
[CmdletBinding(DefaultParameterSetName='Prepare')]
param(
 [Parameter(Mandatory=$true, ParameterSetName='Prepare')][string]$Apk,
 [Parameter(Mandatory=$true, ParameterSetName='Prepare')][string]$NewLibrary,
 [Parameter(ParameterSetName='Prepare')][ValidateSet('worker','owner','guest_owner')][string]$Presentation,
 [Parameter(Mandatory=$true, ParameterSetName='Run')][string]$Library,
 [Parameter(Mandatory=$true, ParameterSetName='Run')][switch]$RunTrustedApp,
 [Parameter(ParameterSetName='Run')][switch]$Quick
)
$ErrorActionPreference='Stop'
$bin=Join-Path $PSScriptRoot 'bin'
$cli=Join-Path $bin 'armr.exe'
if ($PSCmdlet.ParameterSetName -eq 'Prepare') {
    if ($PSBoundParameters.ContainsKey('Presentation')) {
        & $cli 'prepare-native' '--trusted-local-apk' $Apk $NewLibrary '--presentation' $Presentation
    } else {
        & $cli 'prepare-native' '--trusted-local-apk' $Apk $NewLibrary
    }
    exit $LASTEXITCODE
}
if (-not $RunTrustedApp) { throw 'Explicit -RunTrustedApp is required; this is not an Android security sandbox.' }
$full=(Get-Item -LiteralPath $Library).FullName
if (-not (Test-Path -LiteralPath (Join-Path $full 'games/app.profile') -PathType Leaf)) {throw 'Cannot find the prepared app profile.'}
foreach ($dll in 'libEGL.dll','libGLESv2.dll','lua51.dll','z.dll','ogg.dll','vorbis.dll','vorbisfile.dll') {
 if (-not (Test-Path -LiteralPath (Join-Path $bin $dll) -PathType Leaf)) { throw 'Native support DLLs are missing. Use the instructions in START-HERE.txt first.' }
}
# Process-local settings; restore the calling PowerShell environment even when debugging a failure.
$keys='ARMR_HOME','ARMR_BUILD_DIR','ARMR_AUDIO_HOST_LIBRARY'
$previous=@{};foreach($k in $keys){$previous[$k]=[Environment]::GetEnvironmentVariable($k,'Process')}
try {
 $env:ARMR_HOME=$full;$env:ARMR_BUILD_DIR=$bin;$env:ARMR_AUDIO_HOST_LIBRARY=Join-Path $bin 'armr_audio_host.dll'
 $limit=if ($Quick) {'native-render-timeout=5'} else {'native-render-timeout=3600'}
 & $cli 'run' 'app' '--wait' $limit
 $rc=$LASTEXITCODE
} finally {
 foreach ($k in $keys){[Environment]::SetEnvironmentVariable($k,$previous[$k],'Process')}
}
exit $rc
