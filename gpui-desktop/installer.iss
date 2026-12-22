#ifndef AppExe
  #define AppExe "target\release\vsr-studio-gpui.exe"
#endif
#ifndef OutputPath
  #define OutputPath "."
#endif

[Setup]
AppId={{EBA4328D-2E0F-47E1-BA75-97B4AC2DB841}
AppName=VSR Studio GPUI
AppVersion=3.0.2
AppPublisher=VSR Studio
DefaultDirName={localappdata}\Programs\VSR Studio GPUI
DefaultGroupName=VSR Studio GPUI
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputPath}
OutputBaseFilename=VSR-Studio-GPUI-3.0.2-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\VSR Studio GPUI.exe
CloseApplications=yes

[Tasks]
Name: "nvenc"; Description: "Download NVEncC from the official rigaya release"
Name: "ffmpeg"; Description: "Download FFmpeg and ffprobe"
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#AppExe}"; DestDir: "{app}"; DestName: "VSR Studio GPUI.exe"; Flags: ignoreversion
Source: "vendor\7zip\License.txt"; DestDir: "{app}\licenses\7-Zip"; Flags: ignoreversion
Source: "vendor\gpui\LICENSE*"; DestDir: "{app}\licenses\GPUI"; Flags: ignoreversion

[Icons]
Name: "{group}\VSR Studio GPUI"; Filename: "{app}\VSR Studio GPUI.exe"
Name: "{autodesktop}\VSR Studio GPUI"; Filename: "{app}\VSR Studio GPUI.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\VSR Studio GPUI.exe"; Description: "Launch VSR Studio GPUI"; Flags: nowait postinstall skipifsilent

[Code]
procedure CurStepChanged(CurStep: TSetupStep);
var
  Params: String;
  ExitCode: Integer;
begin
  if CurStep = ssPostInstall then begin
    Params := '--setup-tools-ui';
    if WizardIsTaskSelected('nvenc') then Params := Params + ' --nvenc';
    if WizardIsTaskSelected('ffmpeg') then Params := Params + ' --ffmpeg';
    if WizardIsTaskSelected('nvenc') or WizardIsTaskSelected('ffmpeg') then begin
      WizardForm.StatusLabel.Caption := 'Complete optional tool setup in the separate window.';
      WizardForm.ProgressGauge.Visible := False;
      if not Exec(ExpandConstant('{app}\VSR Studio GPUI.exe'), Params, '', SW_SHOWNORMAL,
        ewWaitUntilTerminated, ExitCode) then
        MsgBox('Tool setup could not start. Use Tools inside VSR Studio.', mbInformation, MB_OK)
      else if (ExitCode <> 0) and (ExitCode <> 2) then
        MsgBox('Tool setup did not complete. You can retry in Tools inside VSR Studio.', mbInformation, MB_OK);
      WizardForm.ProgressGauge.Visible := True;
    end;
  end;
end;
