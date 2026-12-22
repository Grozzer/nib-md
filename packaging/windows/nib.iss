; Nib's Windows setup program (Inno Setup 6). Installs for the current user
; only, so it needs no administrator rights.
;
;   iscc /DMyVersion=0.1.0 /DBinDir=C:\path\to\target\release /DOutDir=dist nib.iss
;
; The release workflow (.github/workflows/release.yml) runs this.

#ifndef MyVersion
  #define MyVersion "0.0.0"
#endif
#ifndef BinDir
  #define BinDir "..\..\target\release"
#endif
#ifndef OutDir
  #define OutDir "..\..\dist"
#endif

[Setup]
; Keep AppId the same in every version, so a new one replaces the old.
AppId={{E3D1AD6C-C3C1-4A1D-A69C-1C19DA2BD6E6}
AppName=Nib
AppVersion={#MyVersion}
AppVerName=Nib {#MyVersion}
AppPublisher=Nib
AppPublisherURL=https://github.com/Grozzer/nib-md
AppSupportURL=https://github.com/Grozzer/nib-md/issues
DefaultDirName={autopf}\Nib
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutDir}
OutputBaseFilename=nib-{#MyVersion}-windows-x64-setup
SetupIconFile=..\icons\nib.ico
UninstallDisplayIcon={app}\nib.ico
UninstallDisplayName=Nib
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
ChangesEnvironment=yes
CloseApplications=yes

[Tasks]
Name: "path"; Description: "Add Nib to PATH, so ""nib"" and ""nib-term"" work in a terminal"
Name: "desktopicon"; Description: "Make a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#BinDir}\nib.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\nib-term.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\icons\nib.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Nib"; Filename: "{app}\nib.exe"; IconFilename: "{app}\nib.ico"
Name: "{autoprograms}\Nib (terminal)"; Filename: "{app}\nib-term.exe"; IconFilename: "{app}\nib.ico"
Name: "{autodesktop}\Nib"; Filename: "{app}\nib.exe"; IconFilename: "{app}\nib.ico"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Tasks: path; Check: NeedsAddPath(ExpandConstant('{app}'))

[Run]
Filename: "{app}\nib.exe"; Description: "Start Nib"; Flags: nowait postinstall skipifsilent

[Code]
const
  EnvKey = 'Environment';
  { Where Windows keeps this app's uninstall entry (AppId plus "_is1"). }
  UninstKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{E3D1AD6C-C3C1-4A1D-A69C-1C19DA2BD6E6}_is1';

{ The version already installed, or '' if there is none. }
function InstalledVersion(): string;
begin
  Result := '';
  if not RegQueryStringValue(HKCU, UninstKey, 'DisplayVersion', Result) then
    RegQueryStringValue(HKLM, UninstKey, 'DisplayVersion', Result);
end;

{ An upgrade says so in the title bar. }
procedure InitializeWizard();
var
  Old: string;
begin
  Old := InstalledVersion();
  if Old <> '' then
    WizardForm.Caption := 'Upgrade Nib ' + Old + ' to {#MyVersion}';
end;

{ ...and at the top of the "Ready to install" page. }
function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo,
  MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
var
  Old: string;
begin
  Result := '';
  Old := InstalledVersion();
  if Old <> '' then
    Result := 'Upgrading Nib ' + Old + ' to {#MyVersion}.' + NewLine +
      'Your writing, settings and open tabs are kept.' + NewLine + NewLine;
  Result := Result + MemoDirInfo;
  if MemoTasksInfo <> '' then
    Result := Result + NewLine + NewLine + MemoTasksInfo;
end;

{ True if Dir is not on the user's PATH yet. }
function NeedsAddPath(Dir: string): Boolean;
var
  Paths: string;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Paths) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Paths) + ';') = 0;
end;

{ Take Dir off the user's PATH again. }
procedure RemovePath(Dir: string);
var
  Paths: string;
  P: Integer;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Paths) then
    exit;
  Paths := ';' + Paths + ';';
  P := Pos(';' + Uppercase(Dir) + ';', Uppercase(Paths));
  if P = 0 then
    exit;
  Delete(Paths, P, Length(Dir) + 1);
  Paths := Copy(Paths, 2, Length(Paths) - 2);
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Paths);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemovePath(ExpandConstant('{app}'));
end;
