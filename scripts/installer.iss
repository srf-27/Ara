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
  #define AraVersion "0.2.1"
#endif

[Setup]
AppId=srf-27.Ara
AppName=Ara
AppVersion={#AraVersion}
VersionInfoVersion={#AraVersion}
DefaultDirName={localappdata}\Ara
DisableDirPage=no
UsePreviousAppDir=no
ShowLanguageDialog=auto
SetupMutex=srf-27.Ara.Setup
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
english.ExistingInstall=Ara is already installed at %1. Run this installer again to update that installation.
english.MachineInstall=A system-wide installation of Ara was found at %1. Use its original installer or uninstall it before installing Ara for this user.
english.UpdateTargetChanged=The registered Ara installation changed. Open the installed copy of Ara and start the update again.
english.InstalledTitle=Ara is already installed
english.InstalledDetails=Version %1%nInstalled in %2
english.UnknownVersion=Unknown
english.UpgradeInstalled=Update Ara to %1
english.RepairInstalled=Repair the existing installation
english.UninstallInstalled=Uninstall Ara
english.CloseSetup=Close
english.UninstallerMissing=Could not locate the Ara uninstaller in %1.
english.UninstallerFailed=Could not start the Ara uninstaller: %1
english.StillRunning=Close this Ara process and retry. Ara could not finish shutting down:%n%1%n%2
english.CleanupFailed=Some items could not be removed:%n%1
#if FileExists(AddBackslash(CompilerPath) + "Languages\ChineseSimplified.isl")
chinesesimplified.ClearLocal=清除本机配置和设备身份？%n%n这会删除 ara.toml 和默认设备密钥。重装后 Ara 将生成新的设备公钥。
chinesesimplified.ExistingInstall=Ara 已安装在 %1。请重新运行安装器以更新现有安装。
chinesesimplified.MachineInstall=在 %1 找到了为所有用户安装的 Ara。请使用原安装器更新，或卸载该版本后再为当前用户安装。
chinesesimplified.UpdateTargetChanged=Ara 的安装登记已更改。请打开已安装的 Ara，然后重新启动更新。
chinesesimplified.InstalledTitle=Ara 已安装
chinesesimplified.InstalledDetails=版本 %1%n安装位置 %2
chinesesimplified.UnknownVersion=未知
chinesesimplified.UpgradeInstalled=更新 Ara 至 %1
chinesesimplified.RepairInstalled=修复现有安装
chinesesimplified.UninstallInstalled=卸载 Ara
chinesesimplified.CloseSetup=关闭
chinesesimplified.UninstallerMissing=在 %1 找不到 Ara 的卸载器。
chinesesimplified.UninstallerFailed=无法启动 Ara 卸载器：%1
chinesesimplified.StillRunning=Ara 未能正常退出。请关闭此安装中的进程后重试。%n%1%n%2
chinesesimplified.CleanupFailed=以下项目未能清理。%n%1
#endif

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\srf-27.Ara_is1';
  AraShutdown = $8417;
  QueryAndWait = $00101000;
  WaitTimeout = 258;
  InvalidAttributes = $FFFFFFFF;
  ReparsePoint = $400;

var
  UpgradeDirectory, UpdateTarget: String;

function RegisteredDirectory(Root: Integer): String;
var
  Path, Drive: String;
begin
  Result := '';
  if not RegQueryStringValue(Root, UninstallKey, 'InstallLocation', Path) or (Path = '') then
    RegQueryStringValue(Root, UninstallKey, 'Inno Setup: App Path', Path);
  Drive := ExtractFileDrive(Path);
  if (Drive <> '') and (Copy(Path, Length(Drive) + 1, 1) = '\') then
    Result := RemoveBackslashUnlessRoot(ExpandFileName(Path));
end;

function HasAraFiles(Directory: String): Boolean;
begin
  Result := (Directory <> '') and
    (FileExists(AddBackslash(Directory) + 'Ara.Desktop.exe') or
     FileExists(AddBackslash(Directory) + 'ara-gui.exe'));
end;

function ExistingDirectory(Root64, Root32: Integer): String;
begin
  Result := RegisteredDirectory(Root64);
  if not HasAraFiles(Result) then Result := RegisteredDirectory(Root32);
  if not HasAraFiles(Result) then Result := '';
end;

function UserRegistrationRoot: Integer;
begin
  Result := HKCU64;
  if CompareText(RegisteredDirectory(Result), UpgradeDirectory) <> 0 then Result := HKCU32;
end;

procedure StartExistingUninstaller;
var
  Command, Uninstaller, Name: String;
  QuoteEnd, ErrorCode: Integer;
begin
  Command := '';
  if CompareText(RegisteredDirectory(UserRegistrationRoot), UpgradeDirectory) = 0 then
    RegQueryStringValue(UserRegistrationRoot, UninstallKey, 'UninstallString', Command);
  Uninstaller := '';
  if Copy(Command, 1, 1) = '"' then begin
    Delete(Command, 1, 1);
    QuoteEnd := Pos('"', Command);
    if QuoteEnd > 1 then Uninstaller := Copy(Command, 1, QuoteEnd - 1);
  end;
  if Uninstaller = '' then Uninstaller := AddBackslash(UpgradeDirectory) + 'unins000.exe';
  Name := LowerCase(ExtractFileName(Uninstaller));
  if (CompareText(ExtractFileDir(Uninstaller), UpgradeDirectory) <> 0) or
    (Length(Name) <> 12) or (Copy(Name, 1, 5) <> 'unins') or
    (StrToIntDef(Copy(Name, 6, 3), -1) < 0) or (ExtractFileExt(Name) <> '.exe') or
    not FileExists(Uninstaller) or not FileExists(ChangeFileExt(Uninstaller, '.dat')) then begin
    MsgBox(FmtMessage(CustomMessage('UninstallerMissing'), [UpgradeDirectory]), mbError, MB_OK);
    Exit;
  end;
  if not ExecAsOriginalUser(Uninstaller, '', UpgradeDirectory, SW_SHOWNORMAL, ewNoWait, ErrorCode) then
    MsgBox(FmtMessage(CustomMessage('UninstallerFailed'), [SysErrorMessage(ErrorCode)]), mbError, MB_OK);
end;

function HandleExistingInstallation: Boolean;
var
  Installed, Details, UpgradeLabel: String;
  Version, PackageVersion: Int64;
  Order, Choice: Integer;
begin
  Installed := '';
  if CompareText(RegisteredDirectory(UserRegistrationRoot), UpgradeDirectory) = 0 then
    RegQueryStringValue(UserRegistrationRoot, UninstallKey, 'DisplayVersion', Installed);
  if Installed = '' then
    GetVersionNumbersString(AddBackslash(UpgradeDirectory) + 'Ara.Desktop.exe', Installed);
  UpgradeLabel := '';
  if StrToVersion(Installed, Version) and StrToVersion('{#AraVersion}', PackageVersion) then begin
    Order := ComparePackedVersion(PackageVersion, Version);
    if Order > 0 then UpgradeLabel := FmtMessage(CustomMessage('UpgradeInstalled'), ['{#AraVersion}']);
    { Installations without saved maintenance data can be repaired in place. }
    if (Order = 0) and (GetPreviousData('Maintenance', '') = '') then
      UpgradeLabel := CustomMessage('RepairInstalled');
  end;
  Result := UpgradeLabel <> '';
  if WizardSilent or (UpdateTarget <> '') then Exit;
  if Installed = '' then Installed := CustomMessage('UnknownVersion');
  Details := FmtMessage(CustomMessage('InstalledDetails'), [Installed, UpgradeDirectory]);
  if Result then begin
    Choice := TaskDialogMsgBox(CustomMessage('InstalledTitle'), Details, mbConfirmation, MB_YESNOCANCEL, [
      UpgradeLabel, CustomMessage('UninstallInstalled'), CustomMessage('CloseSetup')], 0);
    Result := Choice = IDYES;
    if Choice = IDNO then StartExistingUninstaller;
  end else begin
    Choice := TaskDialogMsgBox(CustomMessage('InstalledTitle'), Details, mbConfirmation, MB_OKCANCEL, [
      CustomMessage('UninstallInstalled'), CustomMessage('CloseSetup')], 0);
    if Choice = IDOK then StartExistingUninstaller;
  end;
end;

function InitializeSetup: Boolean;
var
  MachineDirectory, DefaultDirectory: String;
begin
  UpgradeDirectory := ExistingDirectory(HKCU64, HKCU32);
  UpdateTarget := ExpandConstant('{param:AraUpdate|}');
  if (UpdateTarget <> '') and (CompareText(UpgradeDirectory, UpdateTarget) <> 0) then begin
    SuppressibleMsgBox(CustomMessage('UpdateTargetChanged'), mbError, MB_OK, IDOK);
    Result := False;
    Exit;
  end;
  if UpgradeDirectory = '' then begin
    MachineDirectory := ExistingDirectory(HKLM64, HKLM32);
    if MachineDirectory <> '' then begin
      SuppressibleMsgBox(FmtMessage(CustomMessage('MachineInstall'), [MachineDirectory]), mbError, MB_OK, IDOK);
      Result := False;
      Exit;
    end;
    DefaultDirectory := ExpandConstant('{localappdata}\Ara');
    if HasAraFiles(DefaultDirectory) and FileExists(DefaultDirectory + '\unins000.exe') and
      FileExists(DefaultDirectory + '\unins000.dat') then UpgradeDirectory := DefaultDirectory;
  end;
  Result := True;
  if UpgradeDirectory <> '' then Result := HandleExistingInstallation;
end;

procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  SetPreviousData(PreviousDataKey, 'Maintenance', '1');
end;

procedure InitializeWizard;
begin
  if UpgradeDirectory <> '' then WizardForm.DirEdit.Text := UpgradeDirectory;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := (PageID = wpSelectDir) and (UpgradeDirectory <> '');
end;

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
var
  Existing, Destination: String;
begin
  Destination := RemoveBackslashUnlessRoot(ExpandFileName(WizardDirValue));
  Existing := ExistingDirectory(HKCU64, HKCU32);
  if (UpdateTarget <> '') and (CompareText(Existing, UpdateTarget) <> 0) then begin
    Result := CustomMessage('UpdateTargetChanged');
    Exit;
  end;
  if Existing = '' then Existing := UpgradeDirectory;
  if (Existing <> '') and (CompareText(Existing, Destination) <> 0) then begin
    Result := FmtMessage(CustomMessage('ExistingInstall'), [Existing]);
    Exit;
  end;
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

procedure RemoveOwnedRegistration(Root: Integer; var Failures: String);
var
  Directory: String;
begin
  Directory := RegisteredDirectory(Root);
  if (Directory <> '') and (CompareText(Directory, RemoveBackslashUnlessRoot(ExpandConstant('{app}'))) = 0) then
    if not RegDeleteKeyIncludingSubkeys(Root, UninstallKey) then begin
      Log('Failed to delete ' + UninstallKey);
      Failures := Failures + 'HKCU\' + UninstallKey + #13#10;
    end;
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
  RemoveOwnedRegistration(HKCU64, Failures);
  RemoveOwnedRegistration(HKCU32, Failures);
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
