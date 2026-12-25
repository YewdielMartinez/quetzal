; Quetzal installer (Inno Setup 6.3+/7). Per-user, no administrator.
; Build it with packaging\installer\build.ps1 (stages the files and calls ISCC with the defines below).
;
;   /DAppVersion=0.0.1            version shown in Apps & Features (required)
;   /DAppVersionNumeric=0.0.1.0   a.b.c.d for the exe version resource (required)
;   /DStageDir=<abs path>         folder produced by build.ps1 (required)
;   /DOutDir=<abs path>           where Quetzal-Setup-<version>.exe is written
;   /DSign                        sign setup + uninstaller with the SignTool named "quetzal" (/Squetzal=...)
;
; NEVER change AppId: it is what makes a newer installer an in-place UPDATE.
;
; Silent install (winget / auto-update):
;   Quetzal-Setup-x.y.z.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- [/TASKS="desktopicon,addpath"]
;   Update over a running app: add /CLOSEAPPLICATIONS /RESTARTAPPLICATIONS
; Silent uninstall (keeps %APPDATA%\Quetzal):
;   "%LOCALAPPDATA%\Programs\Quetzal\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART [/DELETEDATA]

#ifndef AppVersion
  #error AppVersion is required (build.ps1 passes it)
#endif
#ifndef AppVersionNumeric
  #define AppVersionNumeric "0.0.0.0"
#endif
#ifndef StageDir
  #error StageDir is required (build.ps1 passes it)
#endif
#ifndef OutDir
  #define OutDir "dist"
#endif

#define AppName "Quetzal"
#define AppExe "quetzal.exe"

[Setup]
; Generated once for Quetzal; keep it forever (updating installers reuse this identity).
AppId={{72124816-9A2A-42F5-A9DF-E36FB2D53151}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Quetzal
AppPublisherURL=https://github.com/YewdielMartinez/Quetzal
AppSupportURL=https://github.com/YewdielMartinez/Quetzal/issues
AppUpdatesURL=https://github.com/YewdielMartinez/Quetzal/releases
VersionInfoVersion={#AppVersionNumeric}
VersionInfoProductName={#AppName}
VersionInfoDescription={#AppName} Setup
; Per-user: {autopf} resolves to %LOCALAPPDATA%\Programs when running without admin.
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
UsePreviousAppDir=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir={#OutDir}
OutputBaseFilename=Quetzal-Setup-{#AppVersion}
SetupIconFile={#StageDir}\quetzal.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
ChangesEnvironment=yes
#ifdef Sign
SignTool=quetzal
SignedUninstaller=yes
#endif

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
spanish.TaskAddPath=Agregar quetzal al PATH del usuario
spanish.AskDeleteData=¿Borrar también tus datos de Quetzal (ajustes en %APPDATA%\Quetzal)?%n%nTus notas (la bóveda) no se borran nunca.%n%nElige No para conservarlos y poder reinstalar sin perder nada.
spanish.RunQuetzal=Abrir Quetzal
english.TaskAddPath=Add quetzal to the user PATH
english.AskDeleteData=Also delete your Quetzal data (settings in %APPDATA%\Quetzal)?%n%nYour notes (the vault) are never deleted.%n%nChoose No to keep it so a reinstall loses nothing.
english.RunQuetzal=Open Quetzal

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "addpath"; Description: "{cm:TaskAddPath}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#StageDir}\quetzal.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\quetzal.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\quetzal.ico"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\quetzal.ico"; Tasks: desktopicon

[Registry]
; quetzal:// links (per user); removed on uninstall.
Root: HKCU; Subkey: "Software\Classes\quetzal"; ValueType: string; ValueName: ""; ValueData: "URL:quetzal Protocol"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\quetzal"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\quetzal\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExe},0"
Root: HKCU; Subkey: "Software\Classes\quetzal\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""
; Optional per-user PATH entry (default checked task), removed cleanly on uninstall.
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Check: NeedsAddPath('{app}'); Tasks: addpath

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:RunQuetzal}"; Flags: nowait postinstall skipifsilent

[Code]
var
  DeleteUserData: Boolean;

function HasParam(const Name: string): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), Name) = 0 then
    begin
      Result := True;
      exit;
    end;
end;

function NeedsAddPath(const Dir: string): Boolean;
var
  OrigPath: string;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', OrigPath) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(OrigPath) + ';') = 0;
end;

procedure RemoveFromUserPath(const Dir: string);
var
  OrigPath, NewPath, Entry: string;
  I, Start: Integer;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', OrigPath) then
    exit;
  NewPath := '';
  Start := 1;
  for I := 1 to Length(OrigPath) + 1 do
  begin
    if (I > Length(OrigPath)) or (OrigPath[I] = ';') then
    begin
      Entry := Copy(OrigPath, Start, I - Start);
      if (Length(Entry) >= 2) and (Entry[1] = '"') and (Entry[Length(Entry)] = '"') then
        Entry := Copy(Entry, 2, Length(Entry) - 2);
      if (Entry <> '') and (CompareText(Entry, Dir) <> 0) then
      begin
        if NewPath <> '' then
          NewPath := NewPath + ';';
        NewPath := NewPath + Entry;
      end;
      Start := I + 1;
    end;
  end;
  if NewPath <> OrigPath then
    RegWriteExpandStringValue(HKCU, 'Environment', 'Path', NewPath);
end;

function InitializeUninstall(): Boolean;
begin
  { User data is kept unless the user asks for it (prompt) or passes /DELETEDATA (silent). }
  DeleteUserData := HasParam('/DELETEDATA');
  if (not DeleteUserData) and (not UninstallSilent()) then
    DeleteUserData := MsgBox(CustomMessage('AskDeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    RemoveFromUserPath(ExpandConstant('{app}'));
  if CurUninstallStep = usPostUninstall then
  begin
    if DeleteUserData then
      DelTree(ExpandConstant('{userappdata}\Quetzal'), True, True, True);
  end;
end;
