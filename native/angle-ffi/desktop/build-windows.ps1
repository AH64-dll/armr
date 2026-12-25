# Build only, from the x64 VS developer shell. No downloads, installs or launch.
param(
    [Parameter(Mandatory=$true)][string]$OutputDirectory,
    [Parameter(Mandatory=$true)][string]$AngleInclude,
    [Parameter(Mandatory=$true)][string]$EglImportLibrary,
    [Parameter(Mandatory=$true)][string]$GlesImportLibrary,
    [Parameter(Mandatory=$true)][string]$DynarmicImportDirectory
)
$ErrorActionPreference='Stop'
$here=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$null=New-Item -Force -ItemType Directory $OutputDirectory
$out=(Resolve-Path $OutputDirectory).Path
$egl=(Resolve-Path $EglImportLibrary).Path
$gles=(Resolve-Path $GlesImportLibrary).Path
$inc=(Resolve-Path $AngleInclude).Path
$jit=(Resolve-Path $DynarmicImportDirectory).Path
if (-not (Test-Path -LiteralPath (Join-Path $inc 'EGL/eglext_angle.h'))) { throw 'Expected matching ANGLE headers' }
if (-not (Test-Path -LiteralPath (Join-Path $jit 'armr_dynarmic_owned.lib'))) { throw 'Expected pinned Dynarmic adapter import library' }
$native=Join-Path $out 'native'
& cmake -S $here -B $native -A x64 -DARMR_BUILD_DESKTOP_HOST=ON "-DEGL_INCLUDE_DIR=$inc" "-DGLES_INCLUDE_DIR=$inc" "-DEGL_LIB=$egl" "-DGLES_LIB=$gles"
if ($LASTEXITCODE -ne 0) { throw 'CMake configure failed' }
& cmake --build $native --config Release
if ($LASTEXITCODE -ne 0) { throw 'Native adapter build failed' }
$bridge=(Resolve-Path (Join-Path $native 'Release/armr_angle_ffi.lib')).Path
$manifest=Join-Path $here 'activity/Cargo.toml'
$target=Join-Path $out 'cargo'
# Preserve path boundaries, including spaces; restore caller environment.
$old=[Environment]::GetEnvironmentVariable('CARGO_ENCODED_RUSTFLAGS','Process')
try {
    $f=if ([string]::IsNullOrEmpty($old)) { '' } else { $old+[char]31 }
    $env:CARGO_ENCODED_RUSTFLAGS=$f+'-L'+[char]31+'native='+$jit
    & cargo rustc --locked --manifest-path $manifest --target-dir $target --features desktop --release --bin desktop -- "-Clink-arg=$bridge" "-Clink-arg=$egl" "-Clink-arg=$gles" "-Clink-arg=user32.lib" "-Clink-arg=gdi32.lib"
    if ($LASTEXITCODE -ne 0) { throw 'Rust native window build failed' }
} finally { [Environment]::SetEnvironmentVariable('CARGO_ENCODED_RUSTFLAGS',$old,'Process') }
Write-Host "Built $(Join-Path $target 'release/desktop.exe'). Use the matching trusted runtime DLLs; do not download replacement DLLs."
