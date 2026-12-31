# Pure CLI route; no graphics DLLs or hidden app execution on prepare.
[CmdletBinding(DefaultParameterSetName='Prepare')]
param(
 [Parameter(Mandatory=$true,ParameterSetName='Prepare')][string]$Apk,
 [Parameter(Mandatory=$true,ParameterSetName='Prepare')][string]$NewLibrary,
 [Parameter(Mandatory=$true,ParameterSetName='Run')][string]$Library,
 [Parameter(Mandatory=$true,ParameterSetName='Run')][switch]$RunTrustedOwnedApp,
 [Parameter(ParameterSetName='Run')][string]$ExtraName,
 [Parameter(ParameterSetName='Run')][int]$ExtraValue,
 [Parameter(ParameterSetName='Run')][string]$CaptureView,
 [Parameter(ParameterSetName='Run')][int]$TapX,
 [Parameter(ParameterSetName='Run')][int]$TapY,
 [Parameter(ParameterSetName='Run')][string]$TypeText,
 [Parameter(ParameterSetName='Run')][switch]$Backspace,
 [Parameter(ParameterSetName='Run')][switch]$ShowView,
 [Parameter(ParameterSetName='Run')][switch]$Interact
)
$ErrorActionPreference='Stop'
$cli=Join-Path $PSScriptRoot 'bin\armr.exe'
if ($PSCmdlet.ParameterSetName -eq 'Prepare') {
 & $cli 'prepare-managed' '--trusted-owned-apk' $Apk $NewLibrary
 exit $LASTEXITCODE
}
if (-not $RunTrustedOwnedApp) {throw 'An explicit -RunTrustedOwnedApp is required.'}
if ($PSBoundParameters.ContainsKey('ExtraName') -ne $PSBoundParameters.ContainsKey('ExtraValue')) {throw 'Supply both ExtraName and ExtraValue, or neither.'}
$full=(Get-Item -LiteralPath $Library).FullName
$old=[Environment]::GetEnvironmentVariable('ARMR_HOME','Process')
try {
 $env:ARMR_HOME=$full
 $opts=@('run','app','--wait','--trusted-owned-apk')
 if ($PSBoundParameters.ContainsKey('ExtraName')) {$opts+=@('--int-extra',$ExtraName,$ExtraValue.ToString([Globalization.CultureInfo]::InvariantCulture))}
 if ($PSBoundParameters.ContainsKey('TapX') -ne $PSBoundParameters.ContainsKey('TapY')) {throw 'Supply both TapX and TapY, or neither.'}
 if ($PSBoundParameters.ContainsKey('TapX')) {$opts+=@('--tap',$TapX.ToString([Globalization.CultureInfo]::InvariantCulture),$TapY.ToString([Globalization.CultureInfo]::InvariantCulture))}
 if ($Backspace) {$opts+='--backspace'}
 if ($PSBoundParameters.ContainsKey('TypeText')) {$opts+=@('--type-text',$TypeText)}
 if ($Interact) {$opts+='--interact'}
 if ($ShowView) {$opts+='--show-view'}
 if ($PSBoundParameters.ContainsKey('CaptureView')) {$opts+=@('--capture-view',$CaptureView)}
 & $cli @opts
 $rc=$LASTEXITCODE
} finally { [Environment]::SetEnvironmentVariable('ARMR_HOME',$old,'Process') }
exit $rc
