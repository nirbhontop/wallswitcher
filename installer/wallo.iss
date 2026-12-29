; wallo 2.3.0 installer (Inno Setup 6/7)
; Build: ISCC.exe installer\wallo.iss
; Output: installer.exe in the repository root

#define AppName "wallo"
#define AppVersion "2.3.0"
#define AppPublisher "nirbhontop"
#define AppURL "https://github.com/nirbhontop/wallswitcher"

[Setup]
AppId={{2656db6b-deb3-4b13-83c7-828ab02a3449}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}
AppUpdatesURL={#AppURL}
AppCopyright=MIT License
DefaultDirName={localappdata}\Programs\wallo
DefaultGroupName=wallo
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..
OutputBaseFilename=installer
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
SetupLogging=yes
UninstallDisplayIcon={app}\wallo.exe
UninstallDisplayName={#AppName} {#AppVersion}
LicenseFile=..\LICENSE
SetupIconFile=..\assets\wallo.ico
CloseApplications=yes
CloseApplicationsFilter=wallo.exe
VersionInfoVersion=2.3.0.0
VersionInfoCompany={#AppPublisher}
VersionInfoDescription=wallo {#AppVersion} installer
VersionInfoProductName={#AppName}
VersionInfoProductVersion={#AppVersion}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "startup"; Description: "Start wallo with Windows (tray icon, hotkey, auto-rotate)"; GroupDescription: "Startup:"; Flags: unchecked

[Files]
Source: "..\target\release\wallo.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "samples\*.jpg"; DestDir: "{localappdata}\wallo\downloads"; Flags: onlyifdoesntexist uninsneveruninstall

[Dirs]
Name: "{localappdata}\wallo\downloads"

[Icons]
Name: "{group}\wallo"; Filename: "{app}\wallo.exe"; WorkingDir: "{app}"
Name: "{group}\{cm:UninstallProgram,wallo}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\wallo"; Filename: "{app}\wallo.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "wallo"; ValueData: """{app}\wallo.exe"" --daemon --interval 1800"; Flags: uninsdeletevalue; Tasks: startup

[Run]
Filename: "{app}\wallo.exe"; Description: "Launch wallo (tray icon + gallery)"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/IM wallo.exe /F"; Flags: runhidden skipifdoesntexist; RunOnceId: "StopWallpaper"

[UninstallDelete]
Type: files; Name: "{app}\settings.json"

[Code]
procedure CurStepChanged(CurStep: TSetupStep);
var
  SettingsPath, LibraryPath, Escaped, Json: String;
begin
  if CurStep = ssPostInstall then
  begin
    LibraryPath := ExpandConstant('{localappdata}\wallo\downloads');
    ForceDirectories(LibraryPath);

    SettingsPath := ExpandConstant('{app}\settings.json');
    if not FileExists(SettingsPath) then
    begin
      Escaped := LibraryPath;
      StringChangeEx(Escaped, '\', '\\', True);
      Json := '{' + #13#10 +
        '  "folder": "' + Escaped + '",' + #13#10 +
        '  "shuffle": true,' + #13#10 +
        '  "recursive": true,' + #13#10 +
        '  "interval": 0,' + #13#10 +
        '  "last": "",' + #13#10 +
        '  "transition_ms": 700,' + #13#10 +
        '  "pause_on_fullscreen": true,' + #13#10 +
        '  "pause_on_maximized": true,' + #13#10 +
        '  "pause_on_battery": false,' + #13#10 +
        '  "video_fit": "cover",' + #13#10 +
        '  "video_speed": 1.0' + #13#10 +
        '}' + #13#10;
      SaveStringToFile(SettingsPath, Json, False);
    end;
  end;
end;
