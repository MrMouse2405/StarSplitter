; Compile with package.ps1, which supplies a clean runtime-only PluginRoot.
[Setup]
AppId={{C3442512-489A-4F6C-8FCD-3C0CE7B35B2A}
AppName=StarSplitter for OBS Studio
AppVersion={#AppVersion}
AppPublisher=MrMouse2405
AppPublisherURL=https://github.com/MrMouse2405/StarSplitter
VersionInfoVersion={#AppVersion}.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
#ifdef TestRoot
#define ProfileDir TestRoot + "\profile\starsplitter"
PrivilegesRequired=lowest
DefaultDirName={#TestRoot}\plugin
CreateUninstallRegKey=no
#else
#define ProfileDir "{userappdata}\obs-studio\plugin_config\starsplitter"
PrivilegesRequired=admin
DefaultDirName={commonappdata}\obs-studio\plugins\starsplitter
#endif
DisableDirPage=yes
DisableProgramGroupPage=yes
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
Uninstallable=yes
UninstallFilesDir={app}\uninstall
UninstallDisplayIcon={app}\data\app\StarSplitter.exe
CloseApplications=no
RestartApplications=no

[Files]
Source: "{#PluginRoot}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[UninstallDelete]
Type: files; Name: "{#ProfileDir}\playlists.json"
Type: dirifempty; Name: "{#ProfileDir}"

[Messages]
FinishedLabel=StarSplitter is installed. Start OBS Studio and open Tools > StarSplitter.
ConfirmUninstall=Remove StarSplitter and delete your saved playlists and headphone selection? Your audio and lyrics files will stay on disk.

#ifndef TestRoot
[Code]
function OBSRunning: Boolean;
var
  Locator, Services, Processes: Variant;
begin
  Result := False;
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Services := Locator.ConnectServer('.', 'root\CIMV2');
    Processes := Services.ExecQuery('SELECT Name FROM Win32_Process WHERE Name="obs64.exe" OR Name="StarSplitter.exe"');
    Result := Processes.Count > 0;
  except
    Log(GetExceptionMessage);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if OBSRunning then
    Result := 'Close OBS Studio before installing StarSplitter.';
end;

function InitializeUninstall: Boolean;
begin
  Result := not OBSRunning;
  if not Result then
    SuppressibleMsgBox('Close OBS Studio before uninstalling StarSplitter.', mbError, MB_OK, IDOK);
end;
#endif
