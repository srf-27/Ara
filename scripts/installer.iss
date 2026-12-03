#ifndef VCRuntime
  #error Specify the x64 Visual C++ redistributable DLL with -dVCRuntime=path\to\vcruntime140.dll
#endif
#if LowerCase(ExtractFileName(VCRuntime)) != "vcruntime140.dll"
  #error VCRuntime must point to vcruntime140.dll
#endif

[Setup]
AppId=srf-27.Ara
AppName=Ara
AppVersion=0.1.0
DefaultDirName={localappdata}\Ara
DisableDirPage=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0
OutputDir=..\target\dist
OutputBaseFilename=Ara-Setup-x64
SetupIconFile=..\ara-gui\assets\ara.ico
UninstallDisplayIcon={app}\ara-gui.exe
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
#if FileExists(AddBackslash(CompilerPath) + "Languages\ChineseSimplified.isl")
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
#endif

[Files]
Source: "..\target\dist\ara\ara.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\dist\ara\ara-gui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\dist\ara\ara-server.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\dist\ara\wintun.dll"; DestDir: "{app}"
Source: "{#VCRuntime}"; DestDir: "{app}"; DestName: "vcruntime140.dll"
Source: "..\target\dist\ara\ara.toml.example"; DestDir: "{app}"; DestName: "ara.toml"; Flags: onlyifdoesntexist uninsneveruninstall
Source: "..\LICENSE"; DestDir: "{app}\licenses"; DestName: "Ara.txt"; Flags: ignoreversion
Source: "..\ara\vendor\WINTUN-LICENSE.txt"; DestDir: "{app}\licenses"; DestName: "Wintun.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Ara"; Filename: "{app}\ara-gui.exe"; WorkingDir: "{app}"; IconFilename: "{app}\ara-gui.exe"
