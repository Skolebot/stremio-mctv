@echo off
rem Puts the Safari look into Firefox. Close Firefox first.
if not exist "%~dp0install.ps1" (
  echo Unzip the whole folder first: right-click the zip and choose Extract All.
  pause
  exit /b 1
)
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1"
echo.
pause
