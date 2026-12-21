#define AppName "VSR Studio"
#define AppVersion "1.0.4"
#define AppExe "VSR Studio.exe"

[Setup]
AppId={{7C931870-4E2C-4E03-96F1-9166DC0DC43B}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=VSR Studio
DefaultDirName={localappdata}\Programs\VSR Studio
UsePreviousAppDir=no
DisableDirPage=yes
DefaultGroupName=VSR Studio
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=.
OutputBaseFilename=VSR-Studio-Setup-1.0.4
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\{#AppExe}
CloseApplications=yes

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
Source: "dist\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "vendor\7zip\License.txt"; DestDir: "{app}\licenses\7-Zip"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "Launch VSR Studio"; Flags: nowait postinstall skipifsilent
