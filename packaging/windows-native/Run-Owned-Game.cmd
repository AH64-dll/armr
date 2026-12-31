@echo off
setlocal
cd /d "%~dp0"
set "ARMR_HOME=%~dp0tests\game"
set "ARMR_BUILD_DIR=%~dp0bin"
set "ARMR_AUDIO_HOST_LIBRARY=%~dp0bin\armr_audio_host.dll"
set "ARMR_TEST_FRAMES=240"
if not exist "bin\libEGL.dll" (
  echo Stage your existing graphics dependencies first. See START-HERE.txt.
  exit /b 2
)
if not exist "tests\game\build\payload\lib\arm64-v8a\libarmrtest.so" (
  "bin\armr.exe" import testgame "demo\testgame.apk"
  if errorlevel 1 exit /b 1
)
"bin\armr.exe" run testgame --wait
exit /b %ERRORLEVEL%
