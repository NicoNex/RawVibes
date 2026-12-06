; The Windows installer (Inno Setup 6.3+), compiled by `make setup-qt`, which sets VERSION.
#define Version GetEnv("VERSION")

[Setup]
AppId=io.github.rawvibes.RawVibes.Qt
AppName=RawVibes
AppVersion={#Version}
AppPublisher=RawVibes
DefaultDirName={autopf}\RawVibes
DisableProgramGroupPage=yes
; For this user only: no administrator password.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\..\data\io.github.rawvibes.RawVibes.ico
UninstallDisplayIcon={app}\bin\rawvibes-qt.exe
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
OutputDir=..\..\target
OutputBaseFilename=rawvibes-qt-{#Version}-windows-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "it"; MessagesFile: "compiler:Languages\Italian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\..\target\RawVibes-Qt\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\RawVibes"; Filename: "{app}\bin\rawvibes-qt.exe"
Name: "{autodesktop}\RawVibes"; Filename: "{app}\bin\rawvibes-qt.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\bin\rawvibes-qt.exe"; Description: "{cm:LaunchProgram,RawVibes}"; Flags: nowait postinstall skipifsilent
