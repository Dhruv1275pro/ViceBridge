@echo off
rem ViceBridge - GTX 16 / DXR 1.0 (Xbox Series S)
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0bin\launch-aura.ps1" -SeriesS %*
pause
