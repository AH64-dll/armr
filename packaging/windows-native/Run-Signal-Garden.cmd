@echo off
setlocal
cd /d "%~dp0"
set "ARMR_HOME=%~dp0examples\signal_garden"
set "ARMR_BUILD_DIR=%~dp0bin"
if not exist "bin\ArmrCtrEntryProbe.exe" (
  echo The native ARM64 game host is missing. Use the Windows native package, not the managed-only edition.
  exit /b 2
)
if not exist "bin\libEGL.dll" (
  echo Windows graphics dependencies are not staged yet. See START-HERE.txt, then run Prepare-Dependencies.ps1 with the original ARMR runtime ZIP.
  exit /b 2
)
if not exist "examples\signal_garden\build\payload\lib\arm64-v8a\libsignal_garden.so" (
  "bin\armr.exe" import signal_garden "examples\signal_garden\signal_garden.apk"
  if errorlevel 1 exit /b 1
)
"bin\armr.exe" run signal_garden --wait native-render-timeout=3600
exit /b %ERRORLEVEL%
