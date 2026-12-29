; Inno Setup 6 script for Azurch (Windows x64)
; Produces Azurch-Setup-x64.exe — per-user install by default (no UAC friction)
; Supports /VERYSILENT, clean upgrades over a running tray instance, Start Menu,
; optional Desktop shortcut, and optional "Open in Azurch" Explorer menu entry.

#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif

#define MyAppName "Azurch"
#define MyAppPublisher "trixxexe"
#define MyAppURL "https://github.com/trixxexe/azurch"
#define MyAppExeName "azurch.exe"

[Setup]
AppId={{A7C9E2B4-4F1D-4E8A-9B3C-7D1E5F0A2B6C}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
AllowNoIcons=yes
LicenseFile=..\README.md
OutputDir=..\target\installer
OutputBaseFilename=Azurch-Setup-x64
SetupIconFile=..\crates\azurch-ui\assets\azurch.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
AppMutex=Local\AzurchSingleInstance_v1

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "explorerctx"; Description: "Add ""Open in Azurch"" to Explorer folder context menu"; GroupDescription: "Windows Integration"

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
; Optional "Open in Azurch" on Explorer folders
Root: HKCU; Subkey: "Software\Classes\Directory\shell\Azurch"; ValueType: string; ValueName: ""; ValueData: "Open in Azurch"; Tasks: explorerctx; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\shell\Azurch"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#MyAppExeName}"",0"; Tasks: explorerctx
Root: HKCU; Subkey: "Software\Classes\Directory\shell\Azurch\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" ""%1"""; Tasks: explorerctx

; Optional "Open in Azurch" on folder background
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\Azurch"; ValueType: string; ValueName: ""; ValueData: "Open in Azurch"; Tasks: explorerctx; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\Azurch"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#MyAppExeName}"",0"; Tasks: explorerctx
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\Azurch\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" ""%V"""; Tasks: explorerctx

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  // Gracefully terminate any running tray instance before replacing azurch.exe
  Exec('taskkill.exe', '/F /IM azurch.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := '';
end;

function InitializeUninstall(): Boolean;
var
  ResultCode: Integer;
begin
  // Close any running tray instance cleanly before removing files
  Exec('taskkill.exe', '/F /IM azurch.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := True;
end;
