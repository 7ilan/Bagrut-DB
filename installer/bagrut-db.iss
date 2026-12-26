; Bagrut DB installer, for Inno Setup 6. Build: docs/BUILDING.md, "Make the installer".
; Installs for the current user only, so it needs no administrator password.
; The exam PDFs are not inside: they belong to the Ministry of Education, and the program downloads them from its site.

#define Name "Bagrut DB"
#define Exe "bagrut-db.exe"
#ifndef Source
  #define Source "..\dist\" + Exe
#endif
#define Version GetVersionNumbersString(Source)
#define Version Copy(Version, 1, RPos(".", Version) - 1)

[Setup]
; Never change AppId: it is how a newer installer finds and replaces the older version.
AppId={{6E0B4B0C-5F0D-4C0E-9A53-7C1B2D8E4F61}
AppName={#Name}
AppVersion={#Version}
AppPublisher=7ilan
AppPublisherURL=https://github.com/7ilan/Bagrut-DB
AppCopyright=(c) 2026 7ilan. All rights reserved.
AppVerName={#Name} {#Version}
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\{#Name}
DisableProgramGroupPage=yes
DisableDirPage=auto
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SetupIconFile=..\design\logo\bagrut-db.ico
UninstallDisplayIcon={app}\{#Exe}
UninstallDisplayName={#Name}
WizardStyle=modern dynamic
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
OutputDir=..\dist
OutputBaseFilename=Bagrut-DB-Setup

[Languages]
Name: "hebrew"; MessagesFile: "compiler:Languages\Hebrew.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
hebrew.DeletePdfs=למחוק גם את קובצי הבגרויות שהתוכנה הורידה?%n%nהמבחנים שבניתם וההגדרות יישארו בכל מקרה.
english.DeletePdfs=Also delete the exam files that the program downloaded?%n%nThe tests you built and your settings are kept either way.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"

[Files]
Source: "{#Source}"; DestDir: "{app}"; DestName: "{#Exe}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#Name}"; Filename: "{app}\{#Exe}"
Name: "{autodesktop}\{#Name}"; Filename: "{app}\{#Exe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#Exe}"; Description: "{cm:LaunchProgram,{#Name}}"; Flags: nowait postinstall skipifsilent

[Code]
// Downloads can be fetched again, so removing them is offered. The user's tests, in %APPDATA%\Bagrut DB, are never touched.
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Root: String;
begin
  if Step <> usPostUninstall then Exit;
  Root := ExpandConstant('{localappdata}\{#Name}');
  if not (DirExists(Root + '\pdf') or DirExists(Root + '\solutions')) then Exit;
  if SuppressibleMsgBox(CustomMessage('DeletePdfs'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) <> IDYES then Exit;
  DelTree(Root + '\pdf', True, True, True);
  DelTree(Root + '\solutions', True, True, True);
  RemoveDir(Root);
end;
