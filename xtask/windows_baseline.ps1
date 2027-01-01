# Windows/MSVC only. Fresh native dependency tree is created under TEMP; no game or account required.
# Explicitly opting in may download a substantial compiler/dependency build. No publishing.
[CmdletBinding()]
param([switch]$Provision, [switch]$OwnedMixedActivity, [string]$AngleRoot=$env:ISOMR_ANGLE_ROOT, [string]$PackageOutput)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (-not $IsWindows -or [IntPtr]::Size -ne 8 -or $PSVersionTable.PSVersion.Major -lt 7) {
    throw 'Requires native Windows x64 PowerShell 7.'
}
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$setup = @{}
if ($OwnedMixedActivity) { $setup.OwnedMixedActivity = $true }
function Fetch-Pin([string]$uri,[string]$rev,[string]$dst) {
    git init --quiet $dst
    git -C $dst fetch --quiet --depth=1 $uri $rev
    git -C $dst checkout --quiet --detach FETCH_HEAD
    if ((git -C $dst rev-parse HEAD) -ne $rev) { throw "Dependency revision mismatch: $uri" }
}
if ($Provision) {
    $work = Join-Path ([IO.Path]::GetTempPath()) ('armr-qa-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $work | Out-Null
    Write-Host "Dependency workspace (preserved after run): $work"
    $vp = Join-Path $work 'vcpkg'
    # vcpkg release 2026.10.16. The earlier pin (ce613c41) asks for an MSYS2
    # runtime package the MSYS2 mirrors no longer host, so zlib (an ANGLE
    # dependency) failed to install.
    Fetch-Pin 'https://github.com/microsoft/vcpkg.git' '9eec002df1cd109f8f104cd966a763daf9751489' $vp
    & (Join-Path $vp 'bootstrap-vcpkg.bat') -disableMetrics
    $exe = Join-Path $vp 'vcpkg.exe'
    $env:VCPKG_DISABLE_METRICS = '1'
    & $exe install --classic --vcpkg-root $vp --triplet x64-windows angle luajit libvorbis boost-headers boost-icl boost-variant 'imgui[dx11-binding,win32-binding]'
    & $exe list --vcpkg-root $vp
    $AngleRoot = Join-Path $vp 'installed/x64-windows'
    $setup.DynarmicSource = Join-Path $work 'dynarmic'
    Fetch-Pin 'https://github.com/azahar-emu/dynarmic.git' '9d4582339990d4eae53f1dc7160686920fc2075c' $setup.DynarmicSource
    git -C $setup.DynarmicSource submodule update --init --recursive
    $setup.WebP103Source = Join-Path $work 'libwebp'
    Fetch-Pin 'https://github.com/webmproject/libwebp.git' '0fe1a89dbf1930fc2554dbe76adad5d962054ead' $setup.WebP103Source
    $setup.RapidJson110Source = Join-Path $work 'rapidjson'
    Fetch-Pin 'https://github.com/Tencent/rapidjson.git' 'f54b0e47a08782a6131cc3d60f94d038fa6e0a51' $setup.RapidJson110Source
}
if ([string]::IsNullOrWhiteSpace($AngleRoot)) { throw 'Specify -AngleRoot or choose -Provision.' }
$setup.AngleRoot = $AngleRoot
$setup.BoostInclude = Join-Path $AngleRoot 'include'
foreach ($header in @('boost/icl/interval_map.hpp','boost/icl/interval_set.hpp','boost/variant.hpp','imgui_impl_dx11.h','imgui_impl_win32.h')) {
    if (-not (Test-Path -LiteralPath (Join-Path $setup.BoostInclude $header) -PathType Leaf)) {
        throw "Full-branch Windows dependencies incomplete: missing $header"
    }
}
if ($env:JAVA_HOME) { $setup.JavaHome = $env:JAVA_HOME }
# The upstream gate intentionally exercises subprocesses expected to exit non-zero.
# Set this only for that scope; the gate checks its own EXPECTED exit codes and throws on mismatch.
$PSNativeCommandUseErrorActionPreference = $false
Push-Location $root
try {
    & ./windows/Build-ArmrAarch64.ps1 @setup
    $out = 'native-runtime/win/build/aarch64'
    $artifacts = @('ArmrLauncher.exe','ArmrCtrEntryProbe.exe','ArmrCandyEntryProbe.exe','ArmrNativeGlesSmoke.exe','ArmrChatHeadSmoke.exe')
    if ($OwnedMixedActivity) { $artifacts += 'armr_dynarmic_owned.dll' }
    foreach ($name in $artifacts) {
        $file = Join-Path $out $name
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Full native build omitted $name" }
        $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
        Write-Host "Full-build artifact: $name SHA256=$hash"
    }
    # Do not infer an actual interactive game session or device performance from these results.
    & ./windows/Test-NativeAarch64.ps1 @setup
    Write-Host 'Zero-payload C++ core gate completed; separate physical display/input/audio and Rust parity are unverified.'
    if ($PackageOutput) {
        if (-not $Provision) { throw 'Checkpoint packaging requires the pinned dependency workspace.' }
        if (-not $OwnedMixedActivity) { throw 'Checkpoint packaging requires -OwnedMixedActivity.' }
        & python xtask/package_windows_ci.py pack $out $PackageOutput $AngleRoot $setup.DynarmicSource $setup.WebP103Source
        if ($LASTEXITCODE -ne 0) { throw 'Windows checkpoint packaging failed.' }
    }
} finally { Pop-Location }
