; Installeur Windows d'ARKLIGHT LIVE (Inno Setup 6), sur le modèle de celui d'ARKLIGHT
; (..\ARKLIGHT PC\rust\installer\arklight.iss) : style sombre, accueil avec le logo et la
; présentation, charte et conditions d'utilisation à accepter, puis l'installation.
; Construit par scripts\construire-installeur.ps1, qui passe :
;   /DAppVersion=…  /DBin=… (dossier des deux programmes)  /DRoot=… (ce dépôt)  /DOutDir=…
;   /DIcon=… (.ico)  et ce que prépare scripts\installer_pages.py : /DLegalFr=… /DLegalEn=…
;   /DWizardImages=… /DWizardSmallImages=…
; Pour l'utilisateur seul, sans droits administrateur : %LOCALAPPDATA%\Programs\ARKLIGHT-LIVE.
; Les réglages (%APPDATA%\ARKLIGHT LIVE) ne sont pas dans ce dossier : ils survivent à une
; nouvelle installation.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef OutDir
  #define OutDir "."
#endif
#ifndef LegalFr
  #error "LegalFr n'est pas défini : construire avec scripts\construire-installeur.ps1"
#endif

[Setup]
; Identifiant fixe : une nouvelle version remplace la précédente au lieu de s'y ajouter
AppId={{DE4ED1A0-B192-4D3C-95DB-6C714EB86A2E}
AppName=ArkLight 2
AppVersion={#AppVersion}
AppVerName=ArkLight {#AppVersion}
AppPublisher=22eme Arkane
AppPublisherURL=https://github.com/22eme-Arkane/ARKLIGHT-LIVE
AppSupportURL=https://github.com/22eme-Arkane/ARKLIGHT-LIVE/issues
AppComments={cm:AppComments}
DefaultDirName={autopf}\ARKLIGHT-LIVE
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir={#OutDir}
OutputBaseFilename=ARKLIGHT-Setup-{#AppVersion}
SetupIconFile={#Icon}
UninstallDisplayIcon={app}\arklight-live.ico
UninstallDisplayName=ArkLight 2
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern dark
DisableWelcomePage=no
WizardImageFile={#WizardImages}
WizardSmallImageFile={#WizardSmallImages}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=yes
RestartApplications=no
ShowLanguageDialog=no

[Languages]
; La langue de Windows choisit ; ni française ni anglaise : l'anglais
Name: "en"; MessagesFile: "compiler:Default.isl"; LicenseFile: "{#LegalEn}"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"; LicenseFile: "{#LegalFr}"

[Messages]
fr.WelcomeLabel1=Bienvenue dans ArkLight 2
fr.WelcomeLabel2=ArkLight joue en live la vidéo et la lumière d'un spectacle, construites sur une timeline calée sur la musique : clips HAP, cues lumière, séquenceur à pas, grille live de scènes, mapping sur vidéoprojecteurs et murs d'écrans, pixel mapping, simulateur 3D.%n%nIl pilote les projecteurs en Art-Net, suit le tempo par MIDI clock, Ableton Link ou le son du micro, et se commande au contrôleur MIDI, à la tablette ou en OSC. Tout tourne sur ton ordinateur, sans compte ni abonnement.%n%nCet assistant va installer [name/ver] sur ton ordinateur.
en.WelcomeLabel1=Welcome to ArkLight 2
en.WelcomeLabel2=ArkLight plays a show's video and lighting live, built on a timeline locked to the music: HAP clips, light cues, step sequencer, live grid of scenes, mapping onto projectors and screen walls, pixel mapping, 3D simulator.%n%nIt drives fixtures over Art-Net, follows the tempo from MIDI clock, Ableton Link or the microphone, and is controlled from a MIDI controller, a tablet or OSC. Everything runs on your computer, with no account and no subscription.%n%nThis wizard will install [name/ver] on your computer.
fr.WizardLicense=Charte et conditions d'utilisation
fr.LicenseLabel=Lis-les avant de continuer.
fr.LicenseLabel3=La charte dit l'esprit dans lequel on utilise ArkLight ; les conditions d'utilisation, ses règles. Il faut les accepter pour installer ArkLight.
fr.LicenseAccepted=J'&accepte la charte et les conditions d'utilisation
fr.LicenseNotAccepted=Je &refuse
en.WizardLicense=Charter and terms of use
en.LicenseLabel=Please read them before continuing.
en.LicenseLabel3=The charter sets out the spirit in which we use ArkLight; the terms of use, its rules. You must accept them to install ArkLight.
en.LicenseAccepted=I &accept the charter and the terms of use
en.LicenseNotAccepted=I &do not accept

[CustomMessages]
fr.AppComment=ArkLight, la vidéo et la lumière en live
en.AppComment=ArkLight, live video and lighting
fr.AppComments=Vidéo et lumière en live sur une timeline musicale
en.AppComments=Live video and lighting on a music timeline
fr.DemoSong=Démo — morceau (timeline, live, titre)
en.DemoSong=Demo — song (timeline, live, title)
fr.DemoLight=Démo — lumière (lyres, matrice, simulateur 3D)
en.DemoLight=Demo — lighting (moving heads, matrix, 3D simulator)
fr.DemoMapping=Démo — mapping
en.DemoMapping=Demo — mapping
fr.StopEngine=Arrêter le moteur
en.StopEngine=Stop the engine
fr.StopEngineComment=Le moteur continue de jouer quand l'interface est fermée : ce raccourci l'arrête.
en.StopEngineComment=The engine keeps playing when the interface is closed: this shortcut stops it.
fr.ReadMe=Lisez-moi
en.ReadMe=Read me
fr.FinishedLabel=ArkLight est installé. Il s'ouvre si la case ci-dessous reste cochée. Les démos sont dans le menu Démarrer, dossier ArkLight 2. Au premier lancement, Windows peut demander d'autoriser le moteur sur le réseau privé : accepter (Art-Net, tablette, OSC, Link).
en.FinishedLabel=ArkLight is installed. It opens if the box below stays checked. The demos are in the Start menu, ArkLight 2 folder. On first launch, Windows may ask to allow the engine on private networks: accept (Art-Net, tablet, OSC, Link).
fr.DeleteSettings=Supprimer aussi tes réglages d'ArkLight (langue, apparence) ? Tes shows ne sont jamais supprimés.
en.DeleteSettings=Also delete your ArkLight settings (language, appearance)? Your shows are never deleted.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#Bin}\arklight-live.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bin}\arklight-live-engine.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "{#Root}\NOTICE"; DestDir: "{app}"; DestName: "NOTICE.txt"; Flags: ignoreversion
Source: "{#Root}\scripts\build\LISEZ-MOI.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\docs\PROTOCOLE.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#Root}\docs\V6_PLAN.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#Icon}"; DestDir: "{app}"; DestName: "arklight-live.ico"; Flags: ignoreversion
; démos : les shows lisent leurs médias dans ..\media
Source: "{#Root}\shows\*.json"; DestDir: "{app}\shows"; Flags: ignoreversion
Source: "{#Root}\media\test.mov"; DestDir: "{app}\media"; Flags: ignoreversion
; FFmpeg d'ArkLight (scripts\preparer-ffmpeg.ps1) : lecture des vidéos qui ne sont pas en HAP
Source: "{#Root}\tools\ffmpeg\*"; DestDir: "{app}\ffmpeg"; Flags: ignoreversion skipifsourcedoesntexist

[InstallDelete]
; raccourcis des versions d'essai « ARKLIGHT LIVE » (0.6, 0.7), remplacés par « ArkLight 2 »
Type: filesandordirs; Name: "{userprograms}\ARKLIGHT LIVE"
Type: files; Name: "{userdesktop}\ARKLIGHT LIVE.lnk"

[Icons]
Name: "{userprograms}\ArkLight 2\ArkLight"; Filename: "{app}\arklight-live.exe"; WorkingDir: "{app}"; IconFilename: "{app}\arklight-live.ico"; Comment: "{cm:AppComment}"
Name: "{userprograms}\ArkLight 2\{cm:DemoSong}"; Filename: "{app}\arklight-live.exe"; Parameters: """{app}\shows\demo-morceau.json"""; WorkingDir: "{app}"; IconFilename: "{app}\arklight-live.ico"
Name: "{userprograms}\ArkLight 2\{cm:DemoLight}"; Filename: "{app}\arklight-live.exe"; Parameters: """{app}\shows\demo-lumiere.json"""; WorkingDir: "{app}"; IconFilename: "{app}\arklight-live.ico"
Name: "{userprograms}\ArkLight 2\{cm:DemoMapping}"; Filename: "{app}\arklight-live.exe"; Parameters: """{app}\shows\demo-mapping.json"""; WorkingDir: "{app}"; IconFilename: "{app}\arklight-live.ico"
Name: "{userprograms}\ArkLight 2\{cm:StopEngine}"; Filename: "{sys}\taskkill.exe"; Parameters: "/IM arklight-live-engine.exe /F"; Comment: "{cm:StopEngineComment}"; Flags: runminimized
Name: "{userprograms}\ArkLight 2\{cm:ReadMe}"; Filename: "{app}\LISEZ-MOI.txt"
Name: "{userdesktop}\ArkLight 2"; Filename: "{app}\arklight-live.exe"; WorkingDir: "{app}"; IconFilename: "{app}\arklight-live.ico"; Comment: "{cm:AppComment}"; Tasks: desktopicon

[Run]
Filename: "{app}\arklight-live.exe"; Parameters: """{app}\shows\demo-morceau.json"""; Description: "{cm:LaunchProgram,ArkLight}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; le moteur tourne sans fenêtre d'interface : il est arrêté avant d'effacer ses fichiers
Filename: "{sys}\taskkill.exe"; Parameters: "/IM arklight-live-engine.exe /F"; Flags: runhidden; RunOnceId: "StopEngine"
Filename: "{sys}\taskkill.exe"; Parameters: "/IM arklight-live.exe /F"; Flags: runhidden; RunOnceId: "StopUi"

[Code]
procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = wpFinished then
    WizardForm.FinishedLabel.Caption := CustomMessage('FinishedLabel');
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Code: Integer;
begin
  // une version précédente qui joue encore : arrêtée avant de remplacer ses fichiers
  if CurStep = ssInstall then
    Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM arklight-live-engine.exe /F', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Data: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    Data := ExpandConstant('{userappdata}\ARKLIGHT LIVE');
    if DirExists(Data) and not UninstallSilent and
       (MsgBox(CustomMessage('DeleteSettings') + #13#10#13#10 + Data, mbConfirmation,
               MB_YESNO or MB_DEFBUTTON2) = IDYES) then
      DelTree(Data, True, True, True);
  end;
end;
