; Installateur d'OrbitWeave (Inno Setup 6). Construit par .github/workflows/release.yml :
;   ISCC /DAppVersion=1.2.3 installer\OrbitWeave.iss   (l'appli publiée doit être dans publish\)
; Installation pour l'utilisateur seul, sans droits administrateur : la mise à jour depuis l'appli se fait sans fenêtre Windows.

; Essai sans toucher à la vraie app : /DEssai=C:\dossier (autre identité, autre dossier, rien au démarrage).
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
#ifdef Essai
AppId={{0E55A1E5-79F9-4C00-B21B-FB0581E303B4}
DefaultDirName={#Essai}
UninstallDisplayName=OrbitWeave (essai)
#else
AppId={{8342D9AD-79F9-4C00-B21B-FB0581E303B4}
DefaultDirName={localappdata}\Programs\OrbitWeave
UninstallDisplayName=OrbitWeave
#endif
AppName=OrbitWeave
AppVersion={#AppVersion}
AppVerName=OrbitWeave {#AppVersion}
AppPublisher=gfloxe
AppPublisherURL=https://github.com/gfloxe/OrbitWeave
AppUpdatesURL=https://github.com/gfloxe/OrbitWeave/releases
DisableProgramGroupPage=yes
; Toujours le même dossier, à lui seul : la mise à jour peut y faire le ménage sans risque.
DisableDirPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\artifacts
OutputBaseFilename=OrbitWeave-{#AppVersion}-Setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\OrbitWeave.exe
SetupIconFile=..\assets\OrbitWeave.ico
; La roue est fermée par l'appli elle-même (ou par l'utilisateur) : voir InitializeSetup.
CloseApplications=no

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
; Première installation seulement : ensuite, c'est le réglage « Lancer au démarrage de Windows » de l'appli qui décide.
Name: "startup"; Description: "Lancer OrbitWeave au démarrage de Windows"; Check: not IsUpgrade
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[InstallDelete]
; L'ancienne version (.NET) laissait 180 Mo : ses fichiers, et eux seuls, sont retirés.
Type: files; Name: "{app}\*.dll"
Type: files; Name: "{app}\*.json"
Type: files; Name: "{app}\OrbitWeave.pdb"
Type: files; Name: "{app}\createdump.exe"
Type: filesandordirs; Name: "{app}\cs"
Type: filesandordirs; Name: "{app}\de"
Type: filesandordirs; Name: "{app}\es"
Type: filesandordirs; Name: "{app}\fr"
Type: filesandordirs; Name: "{app}\it"
Type: filesandordirs; Name: "{app}\ja"
Type: filesandordirs; Name: "{app}\ko"
Type: filesandordirs; Name: "{app}\pl"
Type: filesandordirs; Name: "{app}\pt-BR"
Type: filesandordirs; Name: "{app}\ru"
Type: filesandordirs; Name: "{app}\tr"
Type: filesandordirs; Name: "{app}\zh-Hans"
Type: filesandordirs; Name: "{app}\zh-Hant"

[Files]
Source: "..\publish\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

#ifndef Essai
[Icons]
Name: "{autoprograms}\OrbitWeave"; Filename: "{app}\OrbitWeave.exe"
Name: "{autodesktop}\OrbitWeave"; Filename: "{app}\OrbitWeave.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "OrbitWeave"; \
  ValueData: """{app}\OrbitWeave.exe"""; Tasks: startup
; Activé par l'installateur ou depuis l'appli : la désinstallation retire la valeur dans les deux cas.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "OrbitWeave"; Flags: uninsdeletevalue

[Run]
; Aussi en mode silencieux (mise à jour depuis l'appli) : la roue revient toute seule.
Filename: "{app}\OrbitWeave.exe"; Description: "Lancer OrbitWeave"; Flags: nowait postinstall
#endif

[Code]
const
#ifdef Essai
  WheelMutex = 'Local\OrbitWeave.Installateur.Essai';
#else
  WheelMutex = 'Local\OrbitWeave.DesktopWidget';
#endif
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8342D9AD-79F9-4C00-B21B-FB0581E303B4}_is1';

var
  Upgrading: Boolean;

// Déjà installé (mise à jour) : lu au tout début, avant que l'installation écrive sa propre clé.
function IsUpgrade(): Boolean;
begin
  Result := Upgrading;
end;

// La roue qui vient de lancer la mise à jour se ferme : on lui laisse jusqu'à 15 secondes.
function WheelClosed(): Boolean;
var
  i: Integer;
begin
  for i := 1 to 60 do
  begin
    if not CheckForMutexes(WheelMutex) then
    begin
      Result := True;
      exit;
    end;
    Sleep(250);
  end;
  Result := not CheckForMutexes(WheelMutex);
end;

function InitializeSetup(): Boolean;
begin
  Upgrading := RegValueExists(HKCU, UninstallKey, 'UninstallString');
  Result := WheelClosed();
  if not Result then
    SuppressibleMsgBox('OrbitWeave est ouvert. Quitte-le (clic droit sur le rond du milieu, « Quitter OrbitWeave »), puis relance l''installation.',
      mbInformation, MB_OK, IDOK);
end;

function InitializeUninstall(): Boolean;
begin
  Result := not CheckForMutexes(WheelMutex);
  if not Result then
    MsgBox('OrbitWeave est ouvert. Quitte-le (clic droit sur le rond du milieu, « Quitter OrbitWeave »), puis relance la désinstallation.',
      mbInformation, MB_OK);
end;
