@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0"
set "ARMR_HOME=%~dp0tests\game"
if not exist "tests\game\imported\atelier\base.apk" (
  "bin\armr.exe" import atelier "examples\managed_lantern\atelier.apk"
  if errorlevel 1 goto failed
)
"bin\armr.exe" run atelier --wait --trusted-owned-apk
if errorlevel 1 goto failed
echo Expected: two localized ATELIER labels, resource flags matched, destroyed_after_finish.
pause
exit /b 0
:failed
echo Local managed Activity failed. This example does not need any graphics DLLs.
pause
exit /b 1
