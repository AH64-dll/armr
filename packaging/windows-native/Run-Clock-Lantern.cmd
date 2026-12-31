@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0"
set "ARMR_HOME=%~dp0tests\game"
set "ARMR_BUILD_DIR=%~dp0bin"
if not exist "tests\game\imported\clock\base.apk" (
  "bin\armr.exe" import clock "examples\managed_lantern\clock.apk"
  if errorlevel 1 goto failed
)
set "EPOCH="
for /f %%T in ('powershell -NoProfile -NonInteractive -Command "[DateTimeOffset]::UtcNow.ToUnixTimeSeconds()"') do set "EPOCH=%%T"
if not defined EPOCH goto failed
"bin\armr.exe" run clock --trusted-owned-apk --int-extra epoch "%EPOCH%"
if errorlevel 1 goto failed
echo Expected: CLOCK - Wall and elapsed validated, then destroyed_after_finish.
pause
exit /b 0
:failed
echo Local managed clock run failed. This demo does not require graphics DLLs.
pause
exit /b 1
