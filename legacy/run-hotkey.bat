@echo off
cd /d "%~dp0"
if exist "%ProgramFiles%\AutoHotkey\AutoHotkey.exe" (
    start "" "%ProgramFiles%\AutoHotkey\AutoHotkey.exe" "%~dp0wallo.ahk"
) else (
    start "" "%~dp0wallo.ahk"
)
