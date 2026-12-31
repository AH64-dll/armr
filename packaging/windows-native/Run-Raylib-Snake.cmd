@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0" || exit /b 2
set "ARMR_HOME=%~dp0examples\raylib_snake"
set "ARMR_BUILD_DIR=%~dp0bin"
set "ARMR_AUDIO=0"
set "SECONDS=3600"
if not "%~1"=="" (
  if /i not "%~1"=="--quick" goto usage
  set "SECONDS=4"
)
if not "%~2"=="" goto usage
for %%D in (armr.exe ArmrCtrEntryProbe.exe libwinpthread-1.dll libEGL.dll libGLESv2.dll lua51.dll ogg.dll vorbis.dll vorbisfile.dll z.dll) do (
  if not exist "bin\%%D" (
    echo Missing bin\%%D. Follow the dependency steps in START-HERE.txt; nothing was started.
    exit /b 2
  )
)
if not exist "examples\raylib_snake\payload\lib\arm64-v8a\libraysnake.so" (
  "bin\armr.exe" import raysnake "examples\raylib_snake\raysnake.apk"
  if errorlevel 1 exit /b 1
)
echo Use the arrow keys to turn. Close the game window to stop.
"bin\armr.exe" run raysnake --wait native-render-timeout=%SECONDS%
exit /b %ERRORLEVEL%
:usage
echo Usage: Run-Raylib-Snake.cmd [--quick]
exit /b 2
