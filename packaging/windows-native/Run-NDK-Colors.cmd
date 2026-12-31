@echo off
setlocal
cd /d "%~dp0"
set "ARMR_HOME=%~dp0examples\ndk_color"
set "ARMR_BUILD_DIR=%~dp0bin"
if not exist "bin\ArmrCtrEntryProbe.exe" (
  echo The native ARM64 game host is missing. Use the Windows native package, not the managed-only edition.
  exit /b 2
)
if not exist "bin\libEGL.dll" (
  echo Windows graphics dependencies are not staged yet. See START-HERE.txt, then run Prepare-Dependencies.ps1 with the original ARMR runtime ZIP.
  exit /b 2
)
if not exist "examples\ndk_color\payload\lib\arm64-v8a\libnative-activity.so" (
  "bin\armr.exe" import aosp-native "examples\ndk_color\native-activity.apk"
  if errorlevel 1 exit /b 1
)
"bin\armr.exe" run aosp-native --wait native-render-timeout=3600
exit /b %ERRORLEVEL%
