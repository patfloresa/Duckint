; Instalador de Duckint para otros PCs (por usuario, sin administrador). Lo compila tools\empaquetar.ps1.
#ifndef App
  #define App "Duckint"
#endif

[Setup]
AppId={#App}-navegador
AppName={#App}
AppVersion={#Version}
AppPublisher=Duckint
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\{#App}
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableDirPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\assets\duckint.ico
UninstallDisplayIcon={app}\Duckint.exe
UninstallDisplayName={#App}
OutputDir={#Out}
OutputBaseFilename={#App}-{#Version}-instalador
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes
SignTool=firma
SignedUninstaller=yes

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "escritorio"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "Duckint.exe"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#App}"; Filename: "{app}\Duckint.exe"; WorkingDir: "{app}"
Name: "{userdesktop}\{#App}"; Filename: "{app}\Duckint.exe"; WorkingDir: "{app}"; Tasks: escritorio

; Las mismas claves que src\defaults.rs e instalar.ps1.
#define Client "Software\Clients\StartMenuInternet\" + App
#define Caps Client + "\Capabilities"
[Registry]
Root: HKCU; Subkey: "Software\Classes\{#App}URL"; ValueType: string; ValueData: "Duckint URL"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\{#App}URL"; ValueType: string; ValueName: "FriendlyTypeName"; ValueData: "Duckint URL"
Root: HKCU; Subkey: "Software\Classes\{#App}URL\Application"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#App}"
Root: HKCU; Subkey: "Software\Classes\{#App}URL\Application"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\Duckint.exe,0"
Root: HKCU; Subkey: "Software\Classes\{#App}URL\DefaultIcon"; ValueType: string; ValueData: "{app}\Duckint.exe,0"
Root: HKCU; Subkey: "Software\Classes\{#App}URL\shell\open\command"; ValueType: string; ValueData: """{app}\Duckint.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\{#App}HTML"; ValueType: string; ValueData: "Documento HTML de Duckint"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\{#App}HTML"; ValueType: string; ValueName: "FriendlyTypeName"; ValueData: "Documento HTML de Duckint"
Root: HKCU; Subkey: "Software\Classes\{#App}HTML\Application"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#App}"
Root: HKCU; Subkey: "Software\Classes\{#App}HTML\Application"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\Duckint.exe,0"
Root: HKCU; Subkey: "Software\Classes\{#App}HTML\DefaultIcon"; ValueType: string; ValueData: "{app}\Duckint.exe,0"
Root: HKCU; Subkey: "Software\Classes\{#App}HTML\shell\open\command"; ValueType: string; ValueData: """{app}\Duckint.exe"" ""%1"""
Root: HKCU; Subkey: "{#Client}"; ValueType: string; ValueData: "{#App}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "{#Client}\DefaultIcon"; ValueType: string; ValueData: "{app}\Duckint.exe,0"
Root: HKCU; Subkey: "{#Client}\shell\open\command"; ValueType: string; ValueData: """{app}\Duckint.exe"""
Root: HKCU; Subkey: "{#Caps}"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#App}"
Root: HKCU; Subkey: "{#Caps}"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\Duckint.exe,0"
Root: HKCU; Subkey: "{#Caps}"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Navegador liviano sobre WebView2"
Root: HKCU; Subkey: "{#Caps}\StartMenu"; ValueType: string; ValueName: "StartMenuInternet"; ValueData: "{#App}"
Root: HKCU; Subkey: "{#Caps}\URLAssociations"; ValueType: string; ValueName: "http"; ValueData: "{#App}URL"
Root: HKCU; Subkey: "{#Caps}\URLAssociations"; ValueType: string; ValueName: "https"; ValueData: "{#App}URL"
Root: HKCU; Subkey: "{#Caps}\FileAssociations"; ValueType: string; ValueName: ".htm"; ValueData: "{#App}HTML"
Root: HKCU; Subkey: "{#Caps}\FileAssociations"; ValueType: string; ValueName: ".html"; ValueData: "{#App}HTML"
Root: HKCU; Subkey: "{#Caps}\FileAssociations"; ValueType: string; ValueName: ".xhtml"; ValueData: "{#App}HTML"
Root: HKCU; Subkey: "{#Caps}\FileAssociations"; ValueType: string; ValueName: ".svg"; ValueData: "{#App}HTML"
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#App}"; ValueData: "{#Caps}"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\Duckint.exe"; Description: "{cm:LaunchProgram,{#App}}"; Flags: nowait postinstall skipifsilent

[Code]
const
  WV2 = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function TieneWebView2: Boolean;
var v: String;
begin
  Result := (RegQueryStringValue(HKLM, 'SOFTWARE\WOW6432Node\' + WV2, 'pv', v) or
             RegQueryStringValue(HKCU, 'Software\' + WV2, 'pv', v)) and (v <> '') and (v <> '0.0.0.0');
end;

function InitializeSetup: Boolean;
var rc: Integer;
begin
  Result := TieneWebView2;
  if not Result then
    if SuppressibleMsgBox('Falta Microsoft Edge WebView2 Runtime, el motor que usa {#App}.' + #13#10 +
      '¿Abrir la página de descarga de Microsoft? Después vuelve a ejecutar este instalador.',
      mbConfirmation, MB_YESNO, IDNO) = IDYES then
      ShellExec('open', 'https://developer.microsoft.com/microsoft-edge/webview2/', '', '', SW_SHOW, ewNoWait, rc);
end;

function EnUso: Boolean;
var s: TFileStream;
begin
  Result := False;
  if FileExists(ExpandConstant('{app}\Duckint.exe')) then
    try
      s := TFileStream.Create(ExpandConstant('{app}\Duckint.exe'), fmOpenReadWrite);
      s.Free;
    except
      Result := True;
    end;
end;

// Los datos del usuario (bóveda, marcadores, perfil) no se borran al desinstalar.
function InitializeUninstall: Boolean;
begin
  Result := True;
  while Result and EnUso do
    Result := SuppressibleMsgBox('{#App} está abierto. Ciérralo y pulsa Reintentar.',
      mbError, MB_RETRYCANCEL, IDCANCEL) = IDRETRY;
end;
