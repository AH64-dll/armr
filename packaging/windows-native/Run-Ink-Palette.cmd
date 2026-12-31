@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0"
set "ARMR_HOME=%~dp0tests\game"
set "ARMR_BUILD_DIR=%~dp0bin"
if not exist "tests\game\imported\ink\base.apk" (
  "bin\armr.exe" import ink "examples\managed_lantern\ink.apk"
  if errorlevel 1 goto failed
)
"bin\armr.exe" run ink --trusted-owned-apk --int-extra count 5
if errorlevel 1 goto failed
echo Expected: INK - Five swatches, checksum 23, then destroyed_after_finish.
pause
exit /b 0
:failed
echo Local managed palette run failed. No graphics DLLs are required for this demo.
pause
exit /b 1
