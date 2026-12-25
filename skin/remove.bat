@echo off
rem Back to the ordinary Firefox.
if not exist "%~dp0remove.ps1" (
  echo Unzip the whole folder first: right-click the zip and choose Extract All.
  pause
  exit /b 1
)
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0remove.ps1"
pause
