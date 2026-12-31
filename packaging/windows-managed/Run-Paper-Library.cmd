@echo off
setlocal DisableDelayedExpansion
pushd "%~dp0" || exit /b 1
set "ARMR_HOME=%CD%"
if exist "imported\paper\base.apk" goto launch
"bin\armr.exe" import paper "examples\paper-helpers.apk"
if errorlevel 1 goto done
:launch
"bin\armr.exe" run paper --trusted-owned-apk --int-extra rounds 3
:done
set "result=%ERRORLEVEL%"
popd
echo.
echo Exit code: %result%
if not defined ARMR_NO_PAUSE pause
exit /b %result%
