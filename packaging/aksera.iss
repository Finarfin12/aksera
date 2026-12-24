#ifndef AppVersion
  #define AppVersion "0.10.0"
#endif
#ifndef StageDir
  #define StageDir "..\target\dist\stage"
#endif
#ifndef OutDir
  #define OutDir "..\target\dist"
#endif

[Setup]
AppId={{7E8B4A2D-5C19-4F3A-9D0E-1A2B3C4D5E6F}
AppName=Aksera
AppVersion={#AppVersion}
AppVerName=Aksera {#AppVersion}
AppPublisher=Finarfin12
AppPublisherURL=https://finarfin12.github.io/aksera/
AppSupportURL=https://github.com/Finarfin12/aksera
DefaultDirName={localappdata}\Programs\Aksera
DefaultGroupName=Aksera
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\assets\branding\aksera.ico
UninstallDisplayIcon={app}\aksera.exe
UninstallDisplayName=Aksera
CloseApplications=yes
AppMutex=AkseraSingleInstance
OutputDir={#OutDir}
OutputBaseFilename=Aksera_{#AppVersion}_x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ShowLanguageDialog=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "id"; MessagesFile: "Indonesian.isl"

[CustomMessages]
en.LaunchAksera=Launch Aksera
id.LaunchAksera=Buka Aksera
en.CreateDesktopIcon=Create a desktop shortcut
id.CreateDesktopIcon=Buat pintasan di desktop
en.PurgeUserDataPrompt=Also delete Aksera settings, history, and API keys?
id.PurgeUserDataPrompt=Hapus juga pengaturan, riwayat, dan kunci API Aksera?

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Aksera"; Filename: "{app}\aksera.exe"
Name: "{autodesktop}\Aksera"; Filename: "{app}\aksera.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\aksera.exe"; Description: "{cm:LaunchAksera}"; Flags: nowait postinstall skipifsilent

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ExePath: String;
  Params: String;
  ResultCode: Integer;
begin
  if CurUninstallStep = usUninstall then
  begin
    ExePath := ExpandConstant('{app}\aksera.exe');
    if FileExists(ExePath) then
    begin
      Params := '--uninstall-cleanup';
      if not UninstallSilent then
      begin
        if MsgBox(CustomMessage('PurgeUserDataPrompt'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        begin
          Params := '--uninstall-cleanup --purge-user-data';
        end;
      end;
      Exec(ExePath, Params, '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    end;
  end;
end;