# Optional, owned-fixture gate on a native disposable Windows x64 test host.
# No GUI actions, external APKs, credentials, device-account state or auto-publish.
[CmdletBinding()]
param(
    [string]$DynarmicSource,
    [string]$BoostRoot,
    [string]$OwnedCpuElf,
    [switch]$Provision
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (-not $IsWindows -or [IntPtr]::Size -ne 8 -or $PSVersionTable.PSVersion -lt [version]'7.3') {
    throw 'Native Windows x64 and PowerShell 7.3+ required.'
}
if ($OwnedCpuElf) {
    $OwnedCpuElf = (Resolve-Path -LiteralPath $OwnedCpuElf).Path
    if ((Get-FileHash -LiteralPath $OwnedCpuElf -Algorithm SHA256).Hash.ToLowerInvariant() -ne 'dd513e735a8975283bc509d5552270977ca1d925ad71d1a598179908aef7dc61') {
        throw 'Owned fixture ELF hash differs from the reviewed original. Refusing execution.'
    }
}
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$pin = '9d4582339990d4eae53f1dc7160686920fc2075c'
$vcpkgPin = 'ce613c41372b23b1f51333815feb3edd87ef8a8b'
$work = Join-Path ([IO.Path]::GetTempPath()) ('armr-native-rust-qa-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $work | Out-Null
Write-Host "Independent Windows QA build directory (preserved): $work"
function Fetch-Pin([string]$uri,[string]$rev,[string]$dest) {
    git init --quiet $dest
    git -C $dest fetch --quiet --depth=1 $uri $rev
    git -C $dest checkout --quiet --detach FETCH_HEAD
    if ((git -C $dest rev-parse HEAD) -ne $rev) { throw "Pin mismatch: $uri" }
}
if ($Provision) {
    if ($DynarmicSource -or $BoostRoot) { throw 'Choose explicit existing dependency paths or -Provision, not both.' }
    $DynarmicSource = Join-Path $work 'dynarmic'
    Fetch-Pin 'https://github.com/azahar-emu/dynarmic.git' $pin $DynarmicSource
    git -C $DynarmicSource submodule update --init --recursive
    $vp = Join-Path $work 'vcpkg'
    Fetch-Pin 'https://github.com/microsoft/vcpkg.git' $vcpkgPin $vp
    $env:VCPKG_DISABLE_METRICS = '1'
    & (Join-Path $vp 'bootstrap-vcpkg.bat') -disableMetrics
    & (Join-Path $vp 'vcpkg.exe') install --classic --vcpkg-root $vp --triplet x64-windows boost-headers boost-icl boost-variant
    $BoostRoot = Join-Path $vp 'installed/x64-windows'
}
if (-not $DynarmicSource -or -not $BoostRoot) {
    throw 'Provide -DynarmicSource and -BoostRoot, or explicitly choose -Provision.'
}
$DynarmicSource = (Resolve-Path -LiteralPath $DynarmicSource).Path
$BoostRoot = (Resolve-Path -LiteralPath $BoostRoot).Path
if ((git -C $DynarmicSource rev-parse HEAD) -ne $pin) { throw 'Wrong exact Dynarmic source pin.' }
if (git -C $DynarmicSource status --porcelain --untracked-files=all) { throw 'Dynarmic checkout not clean.' }
if ((git -C $DynarmicSource submodule status --recursive) -match '^[-+U]') { throw 'Missing/modified pinned Dynarmic submodules.' }
$inc = Join-Path $BoostRoot 'include'
foreach ($header in @('boost/version.hpp','boost/icl/interval_map.hpp','boost/variant.hpp')) {
    if (-not (Test-Path -LiteralPath (Join-Path $inc $header) -PathType Leaf)) { throw "Missing header: $header" }
}
# CMake's Windows generator is explicit; fail rather than fallback to MinGW.
$native = Join-Path $work 'native'
cmake -S (Join-Path $root 'native/dynarmic-ffi') -B $native -G 'Visual Studio 17 2022' -A x64 "-DARMR_DYNARMIC_SOURCE=$DynarmicSource" "-DBOOST_ROOT=$BoostRoot" "-DBoost_INCLUDE_DIR=$inc" '-DBoost_NO_BOOST_CMAKE=ON'
cmake --build $native --config Release --target armr_dynarmic_owned --parallel 3
$lib = Join-Path $native 'Release'
foreach ($name in @('armr_dynarmic_owned.dll','armr_dynarmic_owned.lib')) {
    $file = Join-Path $lib $name
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Native build output missing: $file" }
    Get-FileHash -LiteralPath $file -Algorithm SHA256
}
# Do not allow an old target's cached binaries to count as newly built evidence.
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
$oldTarget = $env:CARGO_TARGET_DIR
$oldUtf8 = $env:PYTHONUTF8
$oldPath = $env:PATH
try {
    $env:CARGO_ENCODED_RUSTFLAGS = '-L' + [char]0x1f + ('native=' + $lib)
    $env:CARGO_TARGET_DIR = Join-Path $work 'cargo-target'
    $env:PYTHONUTF8 = '1'
    $env:PATH = $lib + [IO.Path]::PathSeparator + $env:PATH
    # Use only pinned Cargo.lock dependencies; pre-provisioned usage is strictly offline.
    $cargoFetch = @('--offline')
    if ($Provision) {
        rustup toolchain install 1.85.1 --profile minimal --component clippy --component rustfmt
        $cargoFetch = @()
    }
    Push-Location $root
    try {
        rustc +1.85.1 -vV
        if ((rustc +1.85.1 -vV | Select-String '^host:').Line -ne 'host: x86_64-pc-windows-msvc') { throw 'Wrong native Rust host target.' }
        cargo +1.85.1 test --locked @cargoFetch --workspace --all-targets --all-features
        $features = 'native-fixture,import-apk'
        if ($OwnedCpuElf) { $features += ',native-activity-fixture' }
        cargo +1.85.1 build --locked @cargoFetch --release -p armr-cli --features $features
        $app = Join-Path $env:CARGO_TARGET_DIR 'release/armr.exe'
        # Windows searches the executable directory before PATH: use checked DLL bytes there.
        Copy-Item -LiteralPath (Join-Path $lib 'armr_dynarmic_owned.dll') -Destination (Split-Path $app -Parent)
        python tests/migration/cli_contract.py --exe $app
        python tests/migration/guest_cpu_contract.py --engine-cli --exe $app
        python tests/migration/package_cli_contract.py --namespace-checks --exe $app
        if ($OwnedCpuElf) {
            python tests/migration/staged_activity_cli_contract.py --exe $app --trusted-owned-elf $OwnedCpuElf --permit-no-symlink-privilege
        } else {
            Write-Host 'Owned staged NativeActivity path NOT RUN: no explicitly provided original ELF.'
        }
        Write-Host 'Windows native bounded synthetic tests passed. No Android app, GUI/audio device, physical hardware, game, GMS or speed claim.'
    } finally { Pop-Location }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
    $env:CARGO_TARGET_DIR = $oldTarget
    $env:PYTHONUTF8 = $oldUtf8
    $env:PATH = $oldPath
}
