@echo off
setlocal DisableDelayedExpansion
if "%~1"=="" goto usage
"%~dp0bin\armr.exe" inspect-routes "%~f1" --imports
set "code=%ERRORLEVEL%"
echo.
echo This local report did not install, upload or run your APK.
pause
exit /b %code%
:usage
echo Drag one locally owned APK onto Inspect-APK.cmd to see its compatibility report.
echo No graphics prerequisite or Google account is needed.
pause
exit /b 2
