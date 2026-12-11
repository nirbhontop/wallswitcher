' start-wallo.vbs - launches wallo with no console window.
' pythonw first; if pythonw is not on PATH, falls back to python.

Dim fso, sh, base
Set fso = CreateObject("Scripting.FileSystemObject")
base = fso.GetParentFolderName(WScript.ScriptFullName)
Set sh = CreateObject("WScript.Shell")
sh.CurrentDirectory = base

On Error Resume Next
sh.Run "pythonw.exe """ & base & "\main.py""", 0, False
If Err.Number <> 0 Then
    Err.Clear
    sh.Run "python.exe """ & base & "\main.py""", 1, False
End If
