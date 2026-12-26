; Everything Else Installer Script (Inno Setup)
; Developer / Manufacturer: NE Tech

[Setup]
AppId={{8E7B9C1A-4D2F-4B6A-9E3C-1F2A3B4C5D6E}
AppName=Everything Else
AppVersion=1.0.0
AppPublisher=NE Tech
DefaultDirName={autopf}\NE Tech\Everything Else
DefaultGroupName=NE Tech\Everything Else
LicenseFile=..\LICENSE
OutputDir=..\target\installer
OutputBaseFilename=EverythingElseSetup-1.0.0
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
SetupIconFile=..\app.ico
UninstallDisplayIcon={app}\EverythingElse.exe

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\EverythingElse.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Everything Else"; Filename: "{app}\EverythingElse.exe"
Name: "{autodesktop}\Everything Else"; Filename: "{app}\EverythingElse.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\EverythingElse.exe"; Description: "{cm:LaunchProgram,Everything Else}"; Flags: nowait postinstall skipifsilent
