#ifndef VCRuntime
  #error Specify the x64 Visual C++ redistributable DLL with -dVCRuntime=path\to\vcruntime140.dll
#endif
#if LowerCase(ExtractFileName(VCRuntime)) != "vcruntime140.dll"
  #error VCRuntime must point to vcruntime140.dll
#endif
#ifndef Payload
  #error Build the Windows payload with scripts\build-windows.ps1
#endif
#ifndef AraVersion
  #define AraVersion "0.2.0"
#endif

[Setup]
AppId=srf-27.Ara
AppName=Ara
AppVersion={#AraVersion}
VersionInfoVersion={#AraVersion}
DefaultDirName={localappdata}\Ara
DisableDirPage=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.19041
OutputDir=..\target\dist
OutputBaseFilename=Ara-Setup-x64
SetupIconFile=..\ara-gui\assets\ara.ico
UninstallDisplayIcon={app}\ara-gui.exe
UninstallLogging=yes
RestartApplications=no
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
#if FileExists(AddBackslash(CompilerPath) + "Languages\ChineseSimplified.isl")
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
#endif

[Files]
Source: "{#Payload}\*"; DestDir: "{app}"; Excludes: "ara.toml.example,vcruntime140.dll"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#VCRuntime}"; DestDir: "{app}"; DestName: "vcruntime140.dll"
Source: "{#Payload}\ara.toml.example"; DestDir: "{app}"; DestName: "ara.toml"; Flags: onlyifdoesntexist uninsneveruninstall

[Icons]
Name: "{autoprograms}\Ara"; Filename: "{app}\ara-gui.exe"; WorkingDir: "{app}"; IconFilename: "{app}\ara-gui.exe"

[CustomMessages]
english.ClearLocal=Clear local configuration and device identity?%n%nThis removes ara.toml and the default device key. Ara will generate a new device public key after reinstall.
english.StillRunning=Close this Ara process and retry. Ara could not finish shutting down:%n%1%n%2
english.CleanupFailed=Some items could not be removed:%n%1
#if FileExists(AddBackslash(CompilerPath) + "Languages\ChineseSimplified.isl")
chinesesimplified.ClearLocal=清除本机配置和设备身份？%n%n这会删除 ara.toml 和默认设备密钥。重装后 Ara 将生成新的设备公钥。
chinesesimplified.StillRunning=Ara 未能正常退出。请关闭此安装中的进程后重试。%n%1%n%2
chinesesimplified.CleanupFailed=以下项目未能清理。%n%1
#endif

[Code]
const
  AraShutdown = $8417;
  QueryAndWait = $00101000;
  WaitTimeout = 258;
  InvalidAttributes = $FFFFFFFF;
  ReparsePoint = $400;

function FindWindowEx(Parent, Previous: HWND; ClassName, WindowName: LongWord): HWND;
  external 'FindWindowExW@user32.dll stdcall';
function GetWindowThreadProcessId(Wnd: HWND; var ProcessId: LongWord): LongWord;
  external 'GetWindowThreadProcessId@user32.dll stdcall';
function GetWindowText(Wnd: HWND; Buffer: String; Length: Integer): Integer;
  external 'GetWindowTextW@user32.dll stdcall';
function OpenProcess(Access: LongWord; Inherit: Boolean; ProcessId: LongWord): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function QueryProcessPath(Handle: THandle; Flags: LongWord; Buffer: String; var Length: LongWord): Boolean;
  external 'QueryFullProcessImageNameW@kernel32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Milliseconds: LongWord): LongWord;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';
function PostWindowMessage(Wnd: HWND; Msg, WParam, LParam: LongWord): Boolean;
  external 'PostMessageW@user32.dll stdcall';
function FileAttributes(FileName: String): LongWord;
  external 'GetFileAttributesW@kernel32.dll stdcall';
function DeleteOwnedFile(FileName: String): Boolean;
  external 'DeleteFileW@kernel32.dll stdcall';
function WinError: LongWord;
  external 'GetLastError@kernel32.dll stdcall';

function CloseInstalledAra: String;
var
  Wnd: HWND;
  Pid, PathLength, VersionMS, VersionLS, MessageId, WaitResult, ErrorCode: LongWord;
  Handle: THandle;
  ExePath, DesktopPath, LauncherPath, Reason, Title: String;
begin
  Result := '';
  DesktopPath := ExpandConstant('{app}\Ara.Desktop.exe');
  LauncherPath := ExpandConstant('{app}\ara-gui.exe');
  Wnd := 0;
  repeat
    Wnd := FindWindowEx(0, Wnd, 0, 0);
    if Wnd = 0 then Exit;
    SetLength(Title, 256);
    if GetWindowText(Wnd, Title, 256) <> 3 then Continue;
    if Copy(Title, 1, 3) <> 'Ara' then Continue;
    GetWindowThreadProcessId(Wnd, Pid);
    Handle := OpenProcess(QueryAndWait, False, Pid);
    if Handle = 0 then Continue;
    try
      PathLength := 32768;
      SetLength(ExePath, PathLength);
      if not QueryProcessPath(Handle, 0, ExePath, PathLength) then Continue;
      SetLength(ExePath, PathLength);
      if (CompareText(ExePath, DesktopPath) <> 0) and (CompareText(ExePath, LauncherPath) <> 0) then Continue;
      MessageId := AraShutdown;
      if (CompareText(ExePath, LauncherPath) = 0) or
        (not GetVersionNumbers(ExePath, VersionMS, VersionLS)) or (VersionMS < 2) then
        MessageId := $0010;
      if not PostWindowMessage(Wnd, MessageId, 0, 0) then begin
        ErrorCode := WinError;
        Reason := SysErrorMessage(ErrorCode);
      end else begin
        WaitResult := WaitForSingleObject(Handle, 12000);
        if WaitResult = 0 then begin
          Wnd := 0;
          Continue;
        end;
        if WaitResult = WaitTimeout then ErrorCode := WaitTimeout else ErrorCode := WinError;
        Reason := SysErrorMessage(ErrorCode);
      end;
      Result := FmtMessage(CustomMessage('StillRunning'), [ExePath, Reason]);
      Exit;
    finally
      CloseHandle(Handle);
    end;
  until False;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := CloseInstalledAra;
end;

function InitializeUninstall: Boolean;
var
  Failure: String;
begin
  Failure := CloseInstalledAra;
  Result := Failure = '';
  if not Result then SuppressibleMsgBox(Failure, mbError, MB_OK, IDOK);
end;

procedure RemoveFile(FileName: String; var Failures: String);
var
  Code: LongWord;
  Line: String;
begin
  if DeleteOwnedFile(FileName) then Exit;
  Code := WinError;
  if (Code = 2) or (Code = 3) then Exit;
  Line := FileName + ' (' + IntToStr(Code) + ') ' + SysErrorMessage(Code);
  Log(Line);
  Failures := Failures + Line + #13#10;
end;

function ClearRequested: Boolean;
var
  I: Integer;
begin
  Result := False;
  if UninstallSilent then begin
    for I := 1 to ParamCount do
      if CompareText(ParamStr(I), '/CLEARLOCALDATA') = 0 then Result := True;
  end else
    Result := MsgBox(CustomMessage('ClearLocal'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Preferences, Failures, LogPath, Entry, LastItem: String;
  Content: AnsiString;
  Attr: LongWord;
  Lines: TStringList;
  I: Integer;
begin
  if Step <> usPostUninstall then Exit;
  Failures := '';
  Preferences := ExpandConstant('{userappdata}\Ara\desktop-settings.json');
  Attr := FileAttributes(Preferences);
  if (Attr <> InvalidAttributes) and ((Attr and ReparsePoint) = 0) and
    LoadStringFromFile(Preferences, Content) and (Pos('{"Owner":"srf-27.Ara",', Content) = 1) then
    RemoveFile(Preferences, Failures);
  if ClearRequested then begin
    RemoveFile(ExpandConstant('{app}\ara.toml'), Failures);
    RemoveFile(ExpandConstant('{userappdata}\Ara\identity.key'), Failures);
    RemoveDir(ExpandConstant('{app}'));
  end;
  LogPath := ExpandConstant('{log}');
  if (LogPath <> '') and FileExists(LogPath) then begin
    Lines := TStringList.Create;
    try
      Lines.LoadFromFile(LogPath);
      for I := 0 to Lines.Count - 1 do begin
        Entry := Lines[I];
        if Pos('Deleting file: ', Entry) > 0 then
          LastItem := Copy(Entry, Pos('Deleting file: ', Entry) + Length('Deleting file: '), Length(Entry));
        if (Pos('Failed to delete the file;', Entry) > 0) and (LastItem <> '') then
          Failures := Failures + LastItem + ' ' + Trim(Copy(Entry, Pos('Failed to delete the file;', Entry), Length(Entry))) + #13#10;
      end;
    finally
      Lines.Free;
    end;
  end;
  if Failures <> '' then
    SuppressibleMsgBox(FmtMessage(CustomMessage('CleanupFailed'), [Failures]), mbError, MB_OK, IDOK);
end;
