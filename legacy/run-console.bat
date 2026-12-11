@echo off
cd /d "%~dp0"
echo starting wallo with console output for debugging...
python main.py
echo.
echo wallo exited. press any key to close this window.
pause >nul
