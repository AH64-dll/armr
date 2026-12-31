@echo off
setlocal
cd /d "%~dp0"
set "ARMR_HOME=%~dp0"
if not exist "imported\prism\base.apk" (
  "bin\armr.exe" import prism "examples\prism-family.apk"
  if errorlevel 1 exit /b 1
)
"bin\armr.exe" run prism --trusted-owned-apk --int-extra rounds 3
if errorlevel 1 exit /b 1
"bin\armr.exe" run prism --trusted-owned-apk --int-extra rounds 1
exit /b %ERRORLEVEL%
