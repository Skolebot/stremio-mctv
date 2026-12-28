#ifndef AppVersion
  #define AppVersion "1.0.5"
#endif

#ifndef BuildRoot
  #define BuildRoot "..\target\release"
#endif

#ifndef ArtifactsDir
  #define ArtifactsDir "..\artifacts"
#endif

#define AppName "Stremio TV"
#define AppExeName "stremio-native.exe"

[Setup]
AppId={{5D0F6C1E-3A84-4B7C-9A52-7C1E60B8D3F4}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Skolebot
DefaultDirName={localappdata}\Programs\stremio-mctv
DefaultGroupName=Stremio TV
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Older clients launch Setup before their shutdown has completed. Restart Manager
; still requests a graceful close first; force is the fallback for a stuck client.
CloseApplications=force
; While it is at work, the app that is opened waits for it (updater.rs).
SetupMutex=StremioTVSetup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
OutputDir={#ArtifactsDir}
OutputBaseFilename=StremioSetup-v{#AppVersion}-x64
SetupIconFile=..\app\assets\app.ico
UninstallDisplayIcon={app}\{#AppExeName}
VersionInfoVersion={#AppVersion}
VersionInfoProductName={#AppName}
VersionInfoProductVersion={#AppVersion}

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked
Name: "startup"; Description: "Start Stremio TV when I sign in"; GroupDescription: "Startup:"; Flags: unchecked

[InstallDelete]
; Clears old look files, so nothing stale is left before the new ones go in.
Type: filesandordirs; Name: "{app}\ui"
Type: files; Name: "{app}\stremio_look.dll"

[Files]
Source: "{#BuildRoot}\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BuildRoot}\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BuildRoot}\msvc-runtime\*.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BuildRoot}\licenses\mpv\LICENSE.GPL"; DestDir: "{app}\licenses\mpv"; Flags: ignoreversion
Source: "{#BuildRoot}\licenses\mpv\LICENSE.LGPL"; DestDir: "{app}\licenses\mpv"; Flags: ignoreversion
; The look, to be changed in place: when something in there is newer than the program,
; stremio_look.dll takes over (app/src/look.rs).
Source: "{#BuildRoot}\stremio_look.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#BuildRoot}\ui\*"; DestDir: "{app}\ui"; Flags: ignoreversion recursesubdirs createallsubdirs

; AppUserModelID must match SetCurrentProcessExplicitAppUserModelID in the app so
; Windows resolves the friendly name and icon shown in the media overlay / taskbar.
[Icons]
Name: "{group}\Stremio TV"; Filename: "{app}\{#AppExeName}"; WorkingDir: "{app}"; AppUserModelID: "com.skolebot.stremio-mctv"
Name: "{autodesktop}\Stremio TV"; Filename: "{app}\{#AppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon; AppUserModelID: "com.skolebot.stremio-mctv"
Name: "{userstartup}\Stremio TV"; Filename: "{app}\{#AppExeName}"; Parameters: "--start-hidden"; WorkingDir: "{app}"; Tasks: startup; AppUserModelID: "com.skolebot.stremio-mctv"

; Links (stremio://, magnet:) stay with the Stremio that has them.
[Run]
Filename: "{app}\{#AppExeName}"; Parameters: "--after-setup {param:startargs|}"; Description: "Launch Stremio TV"; WorkingDir: "{app}"; Flags: nowait postinstall; Check: OpenAfterwards

[Code]
// The app was closed before it was updated: then it stays closed, unless somebody opened it meanwhile.
function OpenAfterwards: Boolean;
var
  Wish: String;
begin
  Wish := ExpandConstant('{param:reopenfile|}');
  Result := (Wish = '') or FileExists(Wish);
  if Wish <> '' then DeleteFile(Wish);
end;
