@echo off
setlocal DisableDelayedExpansion
pushd "%~dp0" || exit /b 1
"bin\armr.exe" run-owned-dex --trusted-owned-apk "examples\paper-helpers.apk" --int-extra rounds 3
set "result=%ERRORLEVEL%"
popd
echo.
echo Exit code: %result%
if not defined ARMR_NO_PAUSE pause
exit /b %result%
