; Build with: iscc /DVersion=1.2.3 installer\winfinite.iss
; Expects the programs in target\release and the licences in target\THIRD-PARTY.html.

#ifndef Version
  #error Pass the version with /DVersion=1.2.3
#endif

[Setup]
AppId={{848C02D1-0DED-49C6-8E72-E10A80170D95}
AppName=WinFinite
AppVersion={#Version}
AppPublisher=WinFinite contributors
AppPublisherURL=https://github.com/fuyu-myk/winfinite
VersionInfoVersion={#Version}
SourceDir=..
OutputDir=target\installer
OutputBaseFilename=winfinite-{#Version}-x64-setup
DefaultDirName={commonpf64}\WinFinite
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
LicenseFile=LICENSE
SetupIconFile=assets\winfinite.ico
UninstallDisplayIcon={app}\winfinite-ui.exe
UninstallDisplayName=WinFinite
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
; The startup entry belongs to the person who installs, which is on purpose.
UsedUserAreasWarning=no

[Files]
Source: "target\release\winfinite-ui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\release\winfinite-service.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\release\winfinite.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\THIRD-PARTY.html"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\WinFinite"; Filename: "{app}\winfinite-ui.exe"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "WinFinite"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\winfinite-ui.exe"; Description: "Start WinFinite"; Flags: nowait postinstall skipifsilent runasoriginaluser

[Code]
function RunHidden(const Name, Parameters: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{app}\') + Name, Parameters, '', SW_HIDE, ewWaitUntilTerminated, Code)
    and (Code = 0);
end;

procedure StopEverything;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\winfinite-ui.exe')) then
    RunHidden('winfinite-ui.exe', '--quit');
  // Fails when the service isn't there or isn't running, and both are fine.
  Exec(ExpandConstant('{sys}\net.exe'), 'stop WinFiniteIndex', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopEverything;
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and not RunHidden('winfinite.exe', 'service install') then
    SuppressibleMsgBox('The index service could not be registered, so WinFinite can only search with Everything. Run this in a terminal as administrator to see why:' + #13#10 + #13#10 +
      '"' + ExpandConstant('{app}\winfinite.exe') + '" service install', mbError, MB_OK, IDOK);
end;

// Undoing changes and deleting settings needs the rights of the person they belong to, not those of
// an administrator, so the program itself does it.
function InitializeUninstall: Boolean;
begin
  Result := True;
  if DirExists(ExpandConstant('{localappdata}\WinFinite')) then
    Result := SuppressibleMsgBox('Your settings, themes and history will stay, and so will changes to Windows that you made in WinFinite.' + #13#10 + #13#10 +
      'To remove them, choose No, open the settings of WinFinite and use the button at the end of the General tab.' + #13#10 + #13#10 +
      'Uninstall now?', mbConfirmation, MB_YESNO, IDYES) = IDYES;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep <> usUninstall then
    exit;
  StopEverything;
  if not RunHidden('winfinite.exe', 'service uninstall') then
    SuppressibleMsgBox('The index service could not be removed. Run this in a terminal as administrator to remove it:' + #13#10 + #13#10 +
      'sc.exe delete WinFiniteIndex', mbError, MB_OK, IDOK);
end;
