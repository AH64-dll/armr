@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0"
set "ARMR_HOME=%~dp0library"
if not exist "library\imported\afterglow\base.apk" (
  "bin\armr.exe" import afterglow "demo\afterglow.apk"
  if errorlevel 1 goto failed
)
"bin\armr.exe" run afterglow --wait --trusted-owned-apk --int-extra close 1
if errorlevel 1 goto failed
echo Finished run. Compare with no finish:
"bin\armr.exe" run afterglow --wait --trusted-owned-apk --int-extra close 0
if errorlevel 1 goto failed
pause
exit /b 0
:failed
echo Activity import or launch failed.
pause
exit /b 1
