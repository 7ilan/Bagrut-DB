; Bagrut DB installer, for Inno Setup 6. Build: docs/BUILDING.md, "Make the installer".
; Installs for the current user only, so it needs no administrator password.
; The exam PDFs are not inside: they belong to the Ministry of Education, and the program downloads them from its site.

#ifndef Name
  #define Name "Bagrut DB"
#endif
#define Exe "bagrut-db.exe"
#ifndef Source
  #define Source "..\dist\" + Exe
#endif
#define Version GetVersionNumbersString(Source)
#define Version Copy(Version, 1, RPos(".", Version) - 1)

; Tests of the update use their own name and id, so that they never touch a real installation.
#ifndef Id
  #define Id "{{6E0B4B0C-5F0D-4C0E-9A53-7C1B2D8E4F61}"
#endif

[Setup]
; Never change the id: it is how a newer installer finds and replaces the older version, and src/updates.rs knows it.
AppId={#Id}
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
; Two updates at once.
SetupMutex=BagrutDBSetup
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
Name: "{autodesktop}\{#Name}"; Filename: "{app}\{#Exe}"; Tasks: desktopicon; Check: WantsDesktopIcon

[Run]
Filename: "{app}\{#Exe}"; Description: "{cm:LaunchProgram,{#Name}}"; Flags: nowait postinstall skipifsilent
; Asked for in the settings of the program, which closed for it.
Filename: "{app}\{#Exe}"; Flags: nowait; Check: WantsReopen

[Code]
function FindWindowW(ClassName, Title: String): HWND; external 'FindWindowW@user32.dll stdcall';
function IsWindowVisible(Window: HWND): Integer; external 'IsWindowVisible@user32.dll stdcall';
function GetWindowThreadProcessId(Window: HWND; var Process: DWORD): DWORD; external 'GetWindowThreadProcessId@user32.dll stdcall';

// The program updates itself with /AUTOUPDATE=1 when it closes, see crates/bagr-app/src/updates.rs.
function IsAutoUpdate: Boolean;
begin
  Result := ExpandConstant('{param:AUTOUPDATE|0}') = '1';
end;

function WantsReopen: Boolean;
begin
  Result := IsAutoUpdate and (ExpandConstant('{param:REOPEN|0}') = '1');
end;

// An icon that the user has deleted since does not come back by itself.
function WantsDesktopIcon: Boolean;
begin
  Result := not IsAutoUpdate or FileExists(ExpandConstant('{autodesktop}\{#Name}.lnk'));
end;

function IsInUse(FileName: String): Boolean;
var
  Stream: TFileStream;
begin
  Result := False;
  if not FileExists(FileName) then Exit;
  try
    Stream := TFileStream.Create(FileName, fmOpenReadWrite or fmShareExclusive);
    Stream.Free;
  except
    Result := True;
  end;
end;

// Waits for the program to end. If it was opened again in the meantime, nothing is changed; it is tried another time.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Tries: Integer;
begin
  Result := '';
  if not IsAutoUpdate then Exit;
  for Tries := 1 to 60 do
  begin
    if not IsInUse(ExpandConstant('{app}\{#Exe}')) then Exit;
    Sleep(250);
  end;
  Result := '{#Name} is open.';
end;

// Versions before 1.4.3 hang when Windows asks them to close, because it asks every window of theirs. They do close like from
// their own button, with everything saved. The name of the class tells their window from a folder with the same name.
procedure CloseProgram;
var
  Tries, Code: Integer;
  Window, Asked: HWND;
  Process: DWORD;
begin
  Asked := 0;
  for Tries := 1 to 60 do
  begin
    if not IsInUse(ExpandConstant('{app}\{#Exe}')) then Exit;
    Window := FindWindowW('Window Class', 'Bagrut DB');
    // Once is enough for each.
    if (Window <> 0) and (Window <> Asked) then PostMessage(Window, $0010, 0, 0);
    // An older installer has already made it hang: its window is gone, everything was saved, and it would stay until the
    // computer is started again.
    if (Tries = 20) and (Window <> 0) and (IsWindowVisible(Window) = 0) then
    begin
      GetWindowThreadProcessId(Window, Process);
      if Process <> 0 then
        Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /PID ' + IntToStr(Process), '', SW_HIDE, ewWaitUntilTerminated, Code);
    end;
    Asked := Window;
    Sleep(250);
  end;
end;

// Before Setup asks Windows to close what is still open.
procedure CurStepChanged(Step: TSetupStep);
begin
  if (Step = ssInstall) and not IsAutoUpdate then CloseProgram;
end;

// Downloads can be fetched again, so removing them is offered. The user's tests, in %APPDATA%\Bagrut DB, are never touched.
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Root: String;
begin
  if Step = usUninstall then CloseProgram;
  if Step <> usPostUninstall then Exit;
  Root := ExpandConstant('{localappdata}\{#Name}');
  // Installers that were waiting.
  DelTree(Root + '\update', True, True, True);
  if not (DirExists(Root + '\pdf') or DirExists(Root + '\solutions')) then Exit;
  if SuppressibleMsgBox(CustomMessage('DeletePdfs'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) <> IDYES then Exit;
  DelTree(Root + '\supplement', True, True, True);
  DeleteFile(Root + '\updates.lock');
  DelTree(Root + '\pdf', True, True, True);
  DelTree(Root + '\solutions', True, True, True);
  RemoveDir(Root);
end;
