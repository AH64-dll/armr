@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0" || exit /b 2
set "ARMR_HOME=%~dp0examples\waving_cubes"
set "ARMR_BUILD_DIR=%~dp0bin"
set "ARMR_AUDIO=0"
set "SECONDS=3600"
if not "%~1"=="" (
  if /i not "%~1"=="--quick" goto usage
  set "SECONDS=8"
)
if not "%~2"=="" goto usage
for %%D in (armr.exe ArmrCtrEntryProbe.exe libwinpthread-1.dll libEGL.dll libGLESv2.dll lua51.dll ogg.dll vorbis.dll vorbisfile.dll z.dll) do (
  if not exist "bin\%%D" (
    echo Missing bin\%%D. Follow the dependency steps in START-HERE.txt; nothing was started.
    exit /b 2
  )
)
if not exist "examples\waving_cubes\payload\lib\arm64-v8a\libwavingcubes.so" (
  "bin\armr.exe" import wavingcubes "examples\waving_cubes\wavingcubes.apk"
  if errorlevel 1 exit /b 1
)
echo Watch the animated perspective scene. Close the window to stop.
"bin\armr.exe" run wavingcubes --wait native-render-timeout=%SECONDS%
exit /b %ERRORLEVEL%
:usage
echo Usage: Run-Waving-Cubes.cmd [--quick]
exit /b 2
