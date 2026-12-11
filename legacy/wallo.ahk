; wallo.ahk - win + shift + W opens / hides the wallo window.
; Double-click once (AutoHotkey v1.1). It sits in the tray.
; Press win+shift+W anywhere: launches wallo if needed, focuses it,
; or minimizes it if it's already up.

#Requires AutoHotkey v1.1

#NoEnv
#SingleInstance Force
SetWorkingDir %A_ScriptDir%

#+w::
if WinExist("wallo ahk_class TkTopLevel")
{
    WinGet, minmax, MinMax, wallo ahk_class TkTopLevel
    if (minmax = -1)
    {
        WinRestore, wallo ahk_class TkTopLevel
        WinActivate, wallo ahk_class TkTopLevel
    }
    else if WinActive("wallo ahk_class TkTopLevel")
    {
        WinMinimize, wallo ahk_class TkTopLevel
    }
    else
    {
        WinShow, wallo ahk_class TkTopLevel
        WinActivate, wallo ahk_class TkTopLevel
    }
    return
}

Run, wscript.exe "%A_ScriptDir%\start-wallo.vbs", %A_ScriptDir%, Hide UseErrorLevel
if ErrorLevel
{
    MsgBox, 16, wallo, could not launch wallo.`nrun run-console.bat to see the error.
    return
}

WinWait, wallo ahk_class TkTopLevel, , 12
if ErrorLevel
    MsgBox, 16, wallo, wallo did not come up.`nrun run-console.bat to see the error.
else
    WinActivate, wallo ahk_class TkTopLevel
return
