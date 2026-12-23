; Inno Setup script: per-user setup of dsd-measure with its embedded Python (no administrator rights needed).
; Built by build-installer.sh, which stages the files in build\app and passes /DAppVersion=... on the command line.
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
[Setup]
AppId={{6B0F3C52-2D5E-4C0B-9E63-7A1D4F8A9C10}
AppName=dsd-measure
AppVersion={#AppVersion}
AppPublisher=dsd-measure
DefaultDirName={autopf}\dsd-measure
DefaultGroupName=dsd-measure
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
Compression=lzma2
SolidCompression=yes
OutputDir=..\..\dist
OutputBaseFilename=dsd-measure-{#AppVersion}-windows-x64-setup
LicenseFile=build\licences.txt
UninstallDisplayName=dsd-measure {#AppVersion}
DisableProgramGroupPage=yes
; Unsigned until a signing certificate exists; the SHA-256 of the file is published with each release.

[Tasks]
Name: "addpath"; Description: "Add dsd-measure to my PATH (for the command line)"; Flags: unchecked

[Files]
Source: "build\app\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[Icons]
Name: "{group}\dsd-measure (browser UI)"; Filename: "{app}\dsd-measure.cmd"; Parameters: "ui"; WorkingDir: "{userdocs}"; Flags: runminimized
Name: "{group}\Uninstall dsd-measure"; Filename: "{uninstallexe}"

[Registry]
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Tasks: addpath; Check: NeedsPath

[Code]
function NeedsPath(): Boolean;
var P: string;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', P) then P := '';
  Result := Pos(';' + Lowercase(ExpandConstant('{app}')) + ';', ';' + Lowercase(P) + ';') = 0;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var P, Dir, Rest, Item, Kept: string;
    I: Integer;
begin
  if CurUninstallStep <> usPostUninstall then exit;
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', P) then exit;
  Dir := Lowercase(ExpandConstant('{app}'));
  Rest := P;
  Kept := '';
  while Rest <> '' do
  begin
    I := Pos(';', Rest);
    if I = 0 then begin Item := Rest; Rest := ''; end
    else begin Item := Copy(Rest, 1, I - 1); Rest := Copy(Rest, I + 1, Length(Rest)); end;
    if (Item <> '') and (Lowercase(Item) <> Dir) then
    begin
      if Kept <> '' then Kept := Kept + ';';
      Kept := Kept + Item;
    end;
  end;
  if Kept <> P then
    RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Kept);
end;
