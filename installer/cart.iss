[Setup]
AppId=cart-cli
AppName=cart
AppVersion={#CartVersion}
DefaultDirName={localappdata}\Programs\cart
DefaultGroupName=cart
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
ChangesEnvironment=yes
CloseApplications=no
WizardStyle=modern
SetupIconFile=..\src\gui\cart.ico
ShowLanguageDialog=yes
LanguageDetectionMethod=none
UsePreviousLanguage=no
OutputBaseFilename=cart-{#CartVersion}-windows-x64-setup
UninstallDisplayIcon={app}\cart-gui.exe

[Languages]
Name: chinesesimplified; MessagesFile: "ChineseSimplified.isl"
Name: english; MessagesFile: "compiler:Default.isl"

[Messages]
chinesesimplified.SelectLanguageTitle=选择安装语言 / Select Setup Language
chinesesimplified.SelectLanguageLabel=请选择安装语言。%nSelect the language to use during installation.

[CustomMessages]
chinesesimplified.ToolStorageTitle=工具存放位置
english.ToolStorageTitle=Tool storage
chinesesimplified.ToolStorageDescription=选择 Cart 查找工具的位置。
english.ToolStorageDescription=Choose where Cart finds managed tools.
chinesesimplified.ToolStoragePrompt=请选择一个可写入的目录，用于存放 Java、Node.js、Go 和 Python。
english.ToolStoragePrompt=Select a writable directory for Java, Node.js, Go, and Python.
chinesesimplified.ToolDirectory=工具目录
english.ToolDirectory=Tool directory
chinesesimplified.DefenderExclusion=将工具目录加入 Windows Defender 排除项
english.DefenderExclusion=Add the tool directory to Windows Defender exclusions
chinesesimplified.DefenderExclusionHint=可以加快工具首次启动和文件访问。Defender 会跳过对该目录内文件的相应扫描，应用此选项需要管理员授权。
english.DefenderExclusionHint=This can speed up initial tool startup and file access. Defender skips scanning files in this directory. Administrator approval is required.
chinesesimplified.DefenderExclusionFailed=未能添加 Windows Defender 排除项。Cart 已安装，您仍可在 Windows 安全中心添加该工具目录。
english.DefenderExclusionFailed=Setup could not add the Windows Defender exclusion. Cart is installed. You can add the tool directory in Windows Security.
chinesesimplified.PowerShellTitle=PowerShell 集成
english.PowerShellTitle=PowerShell integration
chinesesimplified.PowerShellDescription=配置 PowerShell 中的工具版本切换。
english.PowerShellDescription=Configure tool version switching in PowerShell.
chinesesimplified.EnablePowerShell=在 PowerShell 7 中自动切换工具版本
english.EnablePowerShell=Switch tool versions automatically in PowerShell 7
chinesesimplified.EnableDaemon=启用后台加速（打开 Cart 或激活终端时按需启动）
english.EnableDaemon=Use a background cache (starts on demand from Cart or PowerShell)
chinesesimplified.PowerShellDetecting=正在检测 PowerShell…
english.PowerShellDetecting=Checking PowerShell…
chinesesimplified.PowerShellDetected=检测到 PowerShell %1。
english.PowerShellDetected=Detected PowerShell %1.
chinesesimplified.PowerShellLanguageMode=自动切换需要 FullLanguage 模式。仍可使用 cart 命令行工具。
english.PowerShellLanguageMode=Automatic switching requires FullLanguage mode. The cart CLI is available.
chinesesimplified.PowerShellPolicy=当前脚本策略不允许安装程序添加启动配置。请从开始菜单打开 Cart PowerShell。
english.PowerShellPolicy=Your script policy prevents Setup from adding a startup block. Use Cart PowerShell from the Start menu.
chinesesimplified.PowerShellMissing=未找到 PowerShell 7。可以先安装 cart，再在装好 PowerShell 后配置自动切换。
english.PowerShellMissing=PowerShell 7 was not found. You can install cart now and set up automatic switching after installing PowerShell.
chinesesimplified.PowerShellTooOld=检测到 PowerShell %1。自动切换需要 PowerShell 7.2 或更新版本。
english.PowerShellTooOld=Detected PowerShell %1. Automatic switching requires PowerShell 7.2 or later.
chinesesimplified.CopyCommand=复制命令
english.CopyCommand=Copy command
chinesesimplified.OfficialDownload=官方下载
english.OfficialDownload=Official download
chinesesimplified.ReinstallToolDirectory=此安装使用工具目录 %1。若要更换，请先卸载 cart，再重新运行安装程序。
english.ReinstallToolDirectory=This installation uses %1. To choose another tool directory, uninstall and then run Setup again.
chinesesimplified.InvalidToolDirectory=请选择不含分号的绝对路径作为工具目录。
english.InvalidToolDirectory=Choose an absolute tool directory without semicolons.
chinesesimplified.AddUserPath=将 cart 添加到当前用户的 PATH
english.AddUserPath=Add cart to the current user PATH
chinesesimplified.InvalidProgramDirectory=请选择不含分号的绝对路径作为程序目录。
english.InvalidProgramDirectory=Choose an absolute program directory without semicolons.
chinesesimplified.ReinstallProgramDirectory=现有的 cart 安装使用程序目录 %1。若要更换，请先卸载 cart。
english.ReinstallProgramDirectory=An existing cart installation uses %1. Run its uninstaller before changing the program directory.
chinesesimplified.ReuseToolDirectory=安装程序必须沿用现有的工具目录。
english.ReuseToolDirectory=Setup must reuse the existing tool directory.
chinesesimplified.CannotCreateJdkDirectory=无法创建工具子目录：%1
english.CannotCreateJdkDirectory=Could not create the tool subdirectory: %1
chinesesimplified.CannotWriteJdkDirectory=无法写入工具子目录：%1
english.CannotWriteJdkDirectory=Could not write to the tool subdirectory: %1
chinesesimplified.CannotRemoveWriteTest=无法删除此目录下的临时写入测试文件：%1
english.CannotRemoveWriteTest=Cannot remove the temporary write test in: %1
chinesesimplified.CannotSaveSettings=无法保存 cart 安装设置。
english.CannotSaveSettings=Cannot save cart setup settings.
chinesesimplified.CannotReadUserPath=无法读取当前用户的 PATH。
english.CannotReadUserPath=Cannot read the user PATH.
chinesesimplified.UnsupportedUserPath=当前用户的 PATH 使用了不受支持的注册表值类型。
english.UnsupportedUserPath=The user PATH has an unsupported registry type.
chinesesimplified.CannotAddUserPath=无法将 cart 添加到当前用户的 PATH。
english.CannotAddUserPath=Cannot add cart to the user PATH.
chinesesimplified.CannotReadToolDirectory=无法读取当前的工具目录设置。
english.CannotReadToolDirectory=Cannot read the current tools directory setting.
chinesesimplified.UnsupportedToolDirectory=CART_INSTALL_ROOT 使用了不受支持的注册表值类型。
english.UnsupportedToolDirectory=CART_INSTALL_ROOT has an unsupported registry type.
chinesesimplified.CannotSetToolDirectory=无法为当前用户设置 CART_INSTALL_ROOT。
english.CannotSetToolDirectory=Cannot set CART_INSTALL_ROOT for the current user.
chinesesimplified.FinishNote=工具目录：%1%n从开始菜单打开 Cart，或重新打开终端后运行 cart list。
english.FinishNote=Tool directory: %1%nOpen Cart from the Start menu, or reopen your terminal and run cart list.
chinesesimplified.FinishPowerShellMissing=安装或升级 PowerShell 后，重新运行安装程序以启用自动切换。
english.FinishPowerShellMissing=After installing or upgrading PowerShell, run Setup again to enable automatic switching.
chinesesimplified.FinishPowerShellShortcut=从开始菜单打开 Cart PowerShell，即可使用自动切换。
english.FinishPowerShellShortcut=Open Cart PowerShell from the Start menu to use automatic switching.
chinesesimplified.UninstallCleanupTitle=卸载 cart
english.UninstallCleanupTitle=Uninstall cart
chinesesimplified.UninstallCleanupPrompt=请选择要同时清理的项目。卸载会移除 Cart 和安装器添加的终端集成，并保留已存放的工具和项目配置。
english.UninstallCleanupPrompt=Choose what else to clean up. Uninstall removes Cart and its shell integration and keeps your tools and project configuration.
chinesesimplified.UninstallCleanPath=移除安装器加入用户 PATH 的目录
english.UninstallCleanPath=Remove the directory added to your user PATH
chinesesimplified.UninstallRestoreRoot=恢复安装前的 CART_INSTALL_ROOT
english.UninstallRestoreRoot=Restore the previous CART_INSTALL_ROOT
chinesesimplified.UninstallCleanLogs=删除此安装记录的临时安装日志
english.UninstallCleanLogs=Delete temporary logs recorded by this installation
chinesesimplified.UninstallLogDeleteFailed=未能删除以下临时安装日志：%n%1
english.UninstallLogDeleteFailed=Could not delete the following temporary setup log:%n%1
chinesesimplified.JavaShimConflict=程序目录中的 %1 已存在，且不是此安装管理的 Java 启动器。请先处理该文件，或选择其他程序目录。
english.JavaShimConflict=%1 already exists and is not the Java launcher managed by this installation. Move the file or choose another program directory before continuing.
chinesesimplified.ShimConflict=程序目录中的 %1 已存在，且不是此安装管理的启动器。请先处理该文件，或选择其他程序目录。
english.ShimConflict=%1 already exists and is not a launcher managed by this installation. Move the file or choose another program directory before continuing.
chinesesimplified.CannotMaintainShims=无法更新 Cart 的自定义启动器。请检查程序目录中正在使用的文件和安装日志。
english.CannotMaintainShims=Could not update the custom Cart launchers. Check for files in use in the program directory and see the setup log.
chinesesimplified.CannotConfigureDaemon=无法配置 Cart 后台加速。请查看安装日志。
english.CannotConfigureDaemon=Could not configure the Cart background cache. See the setup log.
chinesesimplified.CannotStopDaemon=无法停止此安装的 Cart 后台。请结束该后台进程后重试。
english.CannotStopDaemon=Could not stop this installation's Cart background process. Close it, then try again.
chinesesimplified.StoppingDaemon=正在停止此安装的 Cart 后台进程…
english.StoppingDaemon=Stopping this installation's Cart background process…
chinesesimplified.DaemonStopTimeout=等待此安装的 Cart 后台进程退出超时。请结束该进程后重试。
english.DaemonStopTimeout=Timed out waiting for this installation's Cart background process. Close it, then try again.
chinesesimplified.CartExecutableInUse=Cart 正在运行，无法更新以下文件：%n%1%n%n请在任务管理器中手动结束占用该文件的 cart.exe 进程。若进程由 Codex 或 OpenCode 启动，也可以先关闭对应的 MCP 服务或客户端。
english.CartExecutableInUse=Cart is running and Setup cannot update this file:%n%1%n%nManually end the cart.exe process using this file in Task Manager. If Codex or OpenCode launched it, you can also close the corresponding MCP server or client.
chinesesimplified.CartGuiInUse=Cart 桌面程序正在运行，无法更新或卸载以下文件：%n%1%n%n请在 Cart 中完成或取消正在进行的安装任务，然后关闭窗口并重试。
english.CartGuiInUse=The Cart desktop application is running. Setup cannot update or uninstall this file:%n%1%n%nFinish or cancel any active installation in Cart, close its window, and try again.
chinesesimplified.CartGuiConflict=已有其他文件占用桌面程序路径：%n%1%n%n请移走该文件，再重试安装。
english.CartGuiConflict=An existing file is using the Cart desktop application path:%n%1%n%nMove that file before retrying Setup.
chinesesimplified.RetryInstallation=处理完成后，点击“重试”继续安装。
english.RetryInstallation=When ready, click Retry to continue.
chinesesimplified.PowerShellProbeLog=PowerShell 检测结果：%1 %2 %3
english.PowerShellProbeLog=PowerShell probe: %1 %2 %3
chinesesimplified.ProfileRemoveLog=无法移除 Cart 的 PowerShell 启动配置块：%1
english.ProfileRemoveLog=Could not remove the cart startup block from %1
chinesesimplified.TempLogRecordFailed=无法记录供卸载时清理的临时安装日志。
english.TempLogRecordFailed=Could not record the temporary setup log for uninstall.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#SetupHelper}"; Flags: dontcopy
Source: "{#CartExe}"; DestName: "cart-daemon-stop.exe"; Flags: dontcopy
Source: "{#CartExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#CartGuiExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#CartExe}"; DestDir: "{app}"; DestName: "java.exe"; Flags: ignoreversion
Source: "{#CartExe}"; DestDir: "{app}"; DestName: "go.exe"; Flags: ignoreversion
Source: "{#CartExe}"; DestDir: "{app}"; DestName: "python.exe"; Flags: ignoreversion
Source: "{#CartExe}"; DestDir: "{app}"; DestName: "node.exe"; Flags: ignoreversion
Source: "{#SetupHelper}"; DestDir: "{app}\setup"; Flags: ignoreversion
Source: "cart-cmd-notice.cmd"; DestDir: "{app}\setup"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\cart\Cart"; Filename: "{app}\cart-gui.exe"; WorkingDir: "{%USERPROFILE}"
Name: "{userdesktop}\Cart"; Filename: "{app}\cart-gui.exe"; WorkingDir: "{%USERPROFILE}"; Tasks: desktopicon
Name: "{userprograms}\cart\Cart PowerShell"; Filename: "{code:PowerShellExecutable}"; Parameters: "-NoLogo -NoProfile -NoExit -Command ""{code:ActivationCode}"""; WorkingDir: "{%USERPROFILE}"; Check: WantShortcut

[Run]
Filename: "{app}\cart-gui.exe"; WorkingDir: "{%USERPROFILE}"; Description: "{cm:LaunchProgram,Cart}"; Flags: nowait postinstall skipifsilent runascurrentuser

[Registry]
Root: HKCU; Subkey: "Software\cart-cli\Setup"; Flags: uninsdeletekey

[UninstallDelete]
Type: files; Name: "{app}\setup\cart-daemon-init.ps1"
Type: files; Name: "{app}\setup\cart-language"

[Code]
const
  StateKey = 'Software\cart-cli\Setup';
  TemporaryLogsKey = 'Software\cart-cli\Setup\TemporaryLogs';
  TemporaryLogMarker = 'cart setup: disposable temporary install log';
  EnvironmentKey = 'Environment';
  CommandProcessorKey = 'Software\Microsoft\Command Processor';
  CmdAutoRun = 'AutoRun';
  DataVariable = 'CART_INSTALL_ROOT';
  PowerShellSection = 'PowerShell';
  LegacyPowerShellSection = 'LegacyPowerShell';
  DesktopPowerShellSection = 'WindowsPowerShell';
  SupportedPowerShell = '$PSVersionTable.PSEdition -eq ''Core'' -and $PSVersionTable.PSVersion -ge [version]''7.2''';
  OfficialPowerShell = 'https://learn.microsoft.com/powershell/scripting/install/install-powershell-on-windows';
  StablePackage = ' --id Microsoft.PowerShell --exact --source winget';
  HKeyCurrentUser = $80000001;
  RegSz = 1;
  RegExpandSz = 2;
  StringTypesNoExpand = $10000006;
  WmCopy = $0301;
  WmClose = $0010;
  ProcessQueryLimitedInformation = $1000;
  FileWriteData = $0002;
  ShareReadWriteDelete = $0007;
  OpenExisting = 3;
  ErrorSharingViolation = 32;
  ErrorUserMappedFile = 1224;

var
  DataPage: TInputDirWizardPage;
  PowerShellPage: TWizardPage;
  PowerShellStatus: TNewStaticText;
  PowerShellProgress: TNewProgressBar;
  PowerShellProbed: Boolean;
  EnableProfile, EnableDaemon, EnableDefenderExclusion: TNewCheckBox;
  ProbeExe, ProbeVersion, ProbeProfile, ProbePolicy, ProbeLanguage: String;
  ProbeIni: String;
  HasPowerShell, ProfileEnabled, StartupNoticeEnabled: Boolean;
  PreviousApp, PreviousData: String;
  CommandBox: TNewEdit;
  FinishNote: String;
  CleanPath, CleanRoot, CleanLogs: Boolean;
  DaemonStopTimedOut: Boolean;

function SetupLocale: String;
begin
  if ActiveLanguage = 'chinesesimplified' then
    Result := 'zh-CN'
  else
    Result := 'en';
end;

procedure RecordTemporarySetupLog;
var
  LogFile: String;
  I: Integer;
begin
  LogFile := ExpandConstant('{log}');
  if LogFile = '' then
    exit;
  { Leave logs saved to an explicit /LOG=filename alone. }
  for I := 1 to ParamCount do
    if Pos('/LOG=', Uppercase(ParamStr(I))) = 1 then
      exit;

  Log(TemporaryLogMarker);
  if not RegWriteStringValue(HKCU, TemporaryLogsKey, LogFile, '') then
    Log(CustomMessage('TempLogRecordFailed'));
end;

procedure RemoveTemporarySetupLogs;
var
  Files: TArrayOfString;
  I: Integer;
  Content: AnsiString;
begin
  if not RegGetValueNames(HKCU, TemporaryLogsKey, Files) then
    exit;
  for I := 0 to GetArrayLength(Files) - 1 do begin
    { A different installer may have reused the temporary filename. }
    if LoadStringFromFile(Files[I], Content) and (Pos(TemporaryLogMarker, Content) > 0) then
      if not DeleteFile(Files[I]) and FileExists(Files[I]) then
        SuppressibleMsgBox(FmtMessage(CustomMessage('UninstallLogDeleteFailed'), [Files[I]]),
          mbInformation, MB_OK, IDOK);
  end;
end;

function RegGetValueW(Key: LongWord; SubKey, Name: String; Flags: LongWord;
  var ValueType: LongWord; Data: LongWord; var DataSize: LongWord): Longint;
  external 'RegGetValueW@advapi32.dll stdcall';

function RegSetKeyValueW(Key: LongWord; SubKey, Name: String; ValueType: LongWord;
  Value: String; DataSize: LongWord): Longint;
  external 'RegSetKeyValueW@advapi32.dll stdcall';

function CreateFileW(Filename: String; Access, ShareMode: LongWord; Security: THandle;
  Creation, Flags: LongWord; Template: THandle): THandle;
  external 'CreateFileW@kernel32.dll stdcall';

function CloseHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function SetEnvironmentVariableW(Name, Value: String): Longint;
  external 'SetEnvironmentVariableW@kernel32.dll stdcall';

function FindWindowExW(Parent, AfterWindow: HWND; ClassName, Title: String): HWND;
  external 'FindWindowExW@user32.dll stdcall';

function GetWindowThreadProcessId(Window: HWND; var ProcessId: LongWord): LongWord;
  external 'GetWindowThreadProcessId@user32.dll stdcall';

function OpenProcess(Access: LongWord; InheritHandle: Longint; ProcessId: LongWord): THandle;
  external 'OpenProcess@kernel32.dll stdcall';

function QueryFullProcessImageNameW(Process: THandle; Flags: LongWord;
  Buffer: String; var Size: LongWord): Longint;
  external 'QueryFullProcessImageNameW@kernel32.dll stdcall';

function PostMessageW(Window: HWND; Message: LongWord; WParam, LParam: Longint): Longint;
  external 'PostMessageW@user32.dll stdcall';

function UserStringType(const SubKey, Name: String): LongWord;
var
  Size: LongWord;
begin
  Result := 0;
  Size := 0;
  if RegGetValueW(HKeyCurrentUser, SubKey, Name, StringTypesNoExpand, Result, 0, Size) <> 0 then
    Result := 0;
end;

function WriteEnv(const Name, Value: String; ValueType: LongWord): Boolean;
begin
  if ValueType = 0 then
    ValueType := RegExpandSz;
  Result := RegSetKeyValueW(HKeyCurrentUser, EnvironmentKey, Name, ValueType, Value + #0, (Length(Value) + 1) * 2) = 0;
end;

function StateText(const Name: String): String;
begin
  Result := '';
  RegQueryStringValue(HKCU, StateKey, Name, Result);
end;

function StateNumber(const Name: String): LongWord;
begin
  Result := 0;
  RegQueryDWordValue(HKCU, StateKey, Name, Result);
end;

procedure SaveText(const Name, Value: String);
begin
  if not RegWriteStringValue(HKCU, StateKey, Name, Value) then
    RaiseException(CustomMessage('CannotSaveSettings'));
end;

procedure SaveNumber(const Name: String; Value: LongWord);
begin
  if not RegWriteDWordValue(HKCU, StateKey, Name, Value) then
    RaiseException(CustomMessage('CannotSaveSettings'));
end;

function DataRoot: String;
begin
  Result := RemoveBackslashUnlessRoot(Trim(DataPage.Values[0]));
end;

function IsAbsoluteDirectory(const Path: String): Boolean;
begin
  Result := (((Length(Path) >= 3) and (Path[2] = ':') and (Path[3] = '\')) or
    (Copy(Path, 1, 2) = '\\')) and (Pos(';', Path) = 0);
end;

function FindCharacter(const Text, Character: String; First: Integer): Integer;
var
  Index: Integer;
begin
  { Pos can return an ANSI byte offset. Copy and Delete index UTF-16 strings. }
  for Index := First to Length(Text) do
    if Copy(Text, Index, 1) = Character then begin
      Result := Index;
      exit;
    end;
  Result := 0;
end;

function NextPathEntry(var Remaining: String; var HasEntry: Boolean): String;
var
  Delimiter: Integer;
begin
  Delimiter := FindCharacter(Remaining, ';', 1);
  HasEntry := Delimiter > 0;
  if HasEntry then begin
    Result := Copy(Remaining, 1, Delimiter - 1);
    Delete(Remaining, 1, Delimiter);
  end else
    Result := Remaining;
end;

function ExpandPathEntry(Entry: String): String;
var
  Close: Integer;
  Value: String;
begin
  Result := '';
  while Entry <> '' do begin
    if Entry[1] = '%' then begin
      Close := FindCharacter(Entry, '%', 2);
      if Close > 2 then begin
        Value := GetEnv(Copy(Entry, 2, Close - 2));
        if Value = '' then
          Value := Copy(Entry, 1, Close);
        Result := Result + Value;
        Delete(Entry, 1, Close);
        continue;
      end;
    end;
    Result := Result + Copy(Entry, 1, 1);
    Delete(Entry, 1, 1);
  end;
end;

function PathContains(Remaining, Directory: String; ValueType: LongWord): Boolean;
var
  More: Boolean;
  Entry: String;
begin
  Result := True;
  repeat
    Entry := NextPathEntry(Remaining, More);
    if CompareText(Entry, Directory) = 0 then
      exit;
    Entry := RemoveQuotes(Trim(Entry));
    if (ValueType = RegExpandSz) and (Pos('%', Entry) > 0) then
      Entry := ExpandPathEntry(Entry);
    StringChangeEx(Entry, '/', '\', True);
    if CompareText(RemoveBackslashUnlessRoot(Entry), Directory) = 0 then
      exit;
  until not More;
  Result := False;
end;

procedure AddUserPath(const Directory: String);
var
  Current, Updated: String;
  ValueType: LongWord;
begin
  Current := '';
  ValueType := UserStringType(EnvironmentKey, 'Path');
  if ValueType <> 0 then begin
    if not RegQueryStringValue(HKCU, EnvironmentKey, 'Path', Current) then
      RaiseException(CustomMessage('CannotReadUserPath'));
  end else if RegValueExists(HKCU, EnvironmentKey, 'Path') then
    RaiseException(CustomMessage('UnsupportedUserPath'));
  if PathContains(Current, Directory, ValueType) then
    exit;
  Updated := Directory;
  if Current <> '' then
    Updated := Updated + ';' + Current;
  if not WriteEnv('Path', Updated, ValueType) then
    RaiseException(CustomMessage('CannotAddUserPath'));
  SaveText('PathEntry', Directory);
  SaveNumber('PathCreated', Ord(ValueType = 0));
end;

procedure RemoveUserPath;
var
  OwnedEntry, Remaining, Entry, Updated: String;
  More, Removed, Kept: Boolean;
begin
  OwnedEntry := StateText('PathEntry');
  if (OwnedEntry = '') or not RegQueryStringValue(HKCU, EnvironmentKey, 'Path', Remaining) then
    exit;
  Updated := '';
  Removed := False;
  Kept := False;
  repeat
    Entry := NextPathEntry(Remaining, More);
    if (not Removed) and (Entry = OwnedEntry) then
      Removed := True
    else begin
      if Kept then
        Updated := Updated + ';';
      Updated := Updated + Entry;
      Kept := True;
    end;
  until not More;
  if Removed then begin
    if (Updated = '') and (StateNumber('PathCreated') = 1) then
      RegDeleteValue(HKCU, EnvironmentKey, 'Path')
    else
      WriteEnv('Path', Updated, UserStringType(EnvironmentKey, 'Path'));
  end;
end;

procedure SetDataRoot(const Root: String);
var
  Current: String;
  ValueType: LongWord;
begin
  Current := '';
  ValueType := UserStringType(EnvironmentKey, DataVariable);
  if ValueType <> 0 then begin
    if not RegQueryStringValue(HKCU, EnvironmentKey, DataVariable, Current) then
      RaiseException(CustomMessage('CannotReadToolDirectory'));
  end else if RegValueExists(HKCU, EnvironmentKey, DataVariable) then
    RaiseException(CustomMessage('UnsupportedToolDirectory'));
  if Current = Root then
    exit;
  SaveText('PreviousRoot', Current);
  SaveNumber('PreviousRootType', ValueType);
  if not WriteEnv(DataVariable, Root, RegSz) then
    RaiseException(CustomMessage('CannotSetToolDirectory'));
  SaveText('OwnedRoot', Root);
end;

procedure RestoreDataRoot;
var
  Current, OwnedRoot: String;
  PreviousType: LongWord;
begin
  OwnedRoot := StateText('OwnedRoot');
  if (OwnedRoot = '') or not RegQueryStringValue(HKCU, EnvironmentKey, DataVariable, Current) or
    (Current <> OwnedRoot) then
    exit;
  PreviousType := StateNumber('PreviousRootType');
  if PreviousType = 0 then
    RegDeleteValue(HKCU, EnvironmentKey, DataVariable)
  else
    WriteEnv(DataVariable, StateText('PreviousRoot'), PreviousType);
end;

function PowerShellExecutable(Param: String): String;
begin
  Result := ProbeExe;
end;

function PowerShellLiteral(Value: String): String;
begin
  StringChangeEx(Value, '''', '''''', True);
  StringChangeEx(Value, #$2018, #$2018#$2018, True);
  StringChangeEx(Value, #$2019, #$2019#$2019, True);
  StringChangeEx(Value, #$201A, #$201A#$201A, True);
  StringChangeEx(Value, #$201B, #$201B#$201B, True);
  Result := '''' + Value + '''';
end;

function AddDefenderExclusion(const Directory: String): Boolean;
var
  Path, PowerShell, Params: String;
  Status: Integer;
begin
  Result := False;
  Path := RemoveBackslashUnlessRoot(ExpandFileName(Directory));
  { Defender interprets wildcards and environment variables in exclusion paths. }
  if ((Length(Path) = 3) and (Path[2] = ':')) or (Pos('%', Path) > 0) or
    (Pos('*', Path) > 0) or (Pos('?', Path) > 0) or (Pos('"', Path) > 0) then begin
    Log('Cannot add a literal Windows Defender tool directory exclusion for: ' + Path);
    exit;
  end;

  PowerShell := ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe');
  Params := '-NoLogo -NoProfile -NonInteractive -Command "$ErrorActionPreference = ''Stop''; ' +
    '$env:PSModulePath = $PSHOME + ''\Modules''; ' +
    'Import-Module ($PSHOME + ''\Modules\Defender\Defender.psd1''); ' +
    '$path = ' + PowerShellLiteral(Path) + '; ' +
    'if ((Defender\Get-MpPreference).ExclusionPath -notcontains $path) ' +
      '{ Defender\Add-MpPreference -ExclusionPath $path }; ' +
    'if ((Defender\Get-MpPreference).ExclusionPath -notcontains $path) { exit 1 }"';
  if not ShellExec('runas', PowerShell, Params, ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Status) then begin
    Log('Could not launch the Windows Defender exclusion request: ' + SysErrorMessage(Status));
    exit;
  end;
  Result := Status = 0;
  if Result then
    Log('Windows Defender tool directory exclusion is set for: ' + Path)
  else
    Log('Windows Defender exclusion setup exited with code ' + IntToStr(Status) + ': ' + Path);
end;

function ActivationCode(Param: String): String;
var
  Exe, Loader: String;
begin
  Exe := PowerShellLiteral(ExpandConstant('{app}\cart.exe'));
  Loader := PowerShellLiteral(ExpandConstant('{app}\setup\cart-daemon-init.ps1'));
  Result := '& { if (Test-Path -LiteralPath ' + Loader + ') { $cartInit = Get-Content -LiteralPath ' + Loader +
    ' -Raw -Encoding utf8 -ErrorAction SilentlyContinue; if ($cartInit) { Invoke-Expression $cartInit; ' +
    'if ($null -ne $global:CartJavaSession.Installed) { return } } }; ' +
    'if (Test-Path -LiteralPath ' + Exe + ') { $cartInit = & ' + Exe +
    ' init pwsh | Out-String; if ($LASTEXITCODE -eq 0 -and $cartInit) { Invoke-Expression $cartInit } } }';
end;

function WantShortcut: Boolean;
begin
  Result := HasPowerShell and (ProbeLanguage = 'FullLanguage');
end;

function EditProfile(const Action, Path, Code, PreviousCode: String): Boolean;
var
  Status: Integer;
  Args: String;
  Output: TExecOutput;
begin
  Args := Action + ' "' + Path + '" "' + Code + '"';
  if PreviousCode <> '' then
    Args := Args + ' "' + PreviousCode + '"';
  Result := ExecAndCaptureOutput(ExpandConstant('{app}\setup\cart-setup-helper.exe'),
    Args, '', SW_HIDE, ewWaitUntilTerminated, Status, Output) and
    (Status = 0);
  if not Result and (GetArrayLength(Output.StdErr) > 0) then
    Log(Output.StdErr[0]);
end;

procedure RemoveProfile(const State: String);
var
  Path, Code, Action: String;
begin
  Path := StateText(State + 'Path');
  Code := StateText(State + 'Code');
  if (Path = '') or (Code = '') then
    exit;
  Action := 'profile-remove';
  if StateNumber(State + 'Created') = 1 then
    Action := 'profile-remove-created';
  if EditProfile(Action, Path, Code, '') then begin
    RegDeleteValue(HKCU, StateKey, State + 'Path');
    RegDeleteValue(HKCU, StateKey, State + 'Code');
    RegDeleteValue(HKCU, StateKey, State + 'Created');
  end else
    Log(FmtMessage(CustomMessage('ProfileRemoveLog'), [Path]));
end;

function SetProfile(const State, Path, Code: String): Boolean;
var
  Action, PreviousCode, PreviousProfile: String;
  Created: Boolean;
begin
  Result := False;
  PreviousProfile := StateText(State + 'Path');
  if (PreviousProfile <> '') and (PreviousProfile <> Path) then begin
    RemoveProfile(State);
    if StateText(State + 'Path') <> '' then
      exit;
  end;
  Created := not FileExists(Path);
  PreviousCode := StateText(State + 'Code');
  Action := 'profile-add';
  if (PreviousProfile = Path) and (PreviousCode <> '') and (PreviousCode <> Code) then
    Action := 'profile-replace'
  else
    PreviousCode := '';
  Result := EditProfile(Action, Path, Code, PreviousCode);
  if Result then begin
    SaveText(State + 'Path', Path);
    SaveText(State + 'Code', Code);
    if PreviousProfile <> Path then
      SaveNumber(State + 'Created', Ord(Created));
  end;
end;

function CanEditProfile(const Language, Policy: String): Boolean;
begin
  Result := (Language = 'FullLanguage') and (Policy <> 'Restricted') and (Policy <> 'AllSigned');
end;

function PowerShellNotice: String;
begin
  Result := 'if ($Host.Name -eq ''ConsoleHost'') { & { $cartArgs = [Environment]::GetCommandLineArgs(); ' +
    'if ($cartArgs.Count -eq 1 -or ($cartArgs.Count -eq 2 -and $cartArgs[1] -match ''^[-/]NoLogo$'')) { ' +
    '& ' + PowerShellLiteral(ExpandConstant('{app}\setup\cart-setup-helper.exe')) + ' startup-notice } } }';
end;

procedure ConfigureLegacyProfile(const Section, State, CorePath: String);
var
  Path, Language, Policy: String;
begin
  Path := GetIniString(Section, 'Profile', '', ProbeIni);
  Language := GetIniString(Section, 'Language', '', ProbeIni);
  Policy := GetIniString(Section, 'Policy', '', ProbeIni);
  if StartupNoticeEnabled and (Path <> '') and (CompareText(Path, CorePath) <> 0) and CanEditProfile(Language, Policy) then
    SetProfile(State, Path, 'if (-not (' + SupportedPowerShell + ')) { ' + PowerShellNotice + ' }')
  else
    RemoveProfile(State);
end;

procedure ConfigureProfiles;
var
  Code, CorePath: String;
begin
  CorePath := '';
  if WantShortcut then
    SaveNumber('ShortcutOwned', 1);
  if WantShortcut and EnableProfile.Checked then begin
    CorePath := ProbeProfile;
    if CanEditProfile(ProbeLanguage, ProbePolicy) then begin
      if CompareText(StateText('LegacyProfilePath'), CorePath) = 0 then
        RemoveProfile('LegacyProfile');
      Code := 'if (' + SupportedPowerShell + ') { ' + ActivationCode('') + ' }';
      if StartupNoticeEnabled then
        Code := Code + ' else { ' + PowerShellNotice + ' }';
      ProfileEnabled := SetProfile('Profile', CorePath, Code);
    end;
  end else begin
    RemoveProfile('Profile');
  end;
  if not WantShortcut and (StateNumber('ShortcutOwned') = 1) then begin
    DeleteFile(ExpandConstant('{userprograms}\cart\Cart PowerShell.lnk'));
    RegDeleteValue(HKCU, StateKey, 'ShortcutOwned');
  end;
  ConfigureLegacyProfile(LegacyPowerShellSection, 'LegacyProfile', CorePath);
  ConfigureLegacyProfile(DesktopPowerShellSection, 'DesktopProfile', CorePath);
end;

function WriteCmdAutoRun(const Value: String; ValueType: LongWord): Boolean;
begin
  if ValueType = RegExpandSz then
    Result := RegWriteExpandStringValue(HKCU, CommandProcessorKey, CmdAutoRun, Value)
  else
    Result := RegWriteStringValue(HKCU, CommandProcessorKey, CmdAutoRun, Value);
end;

procedure RemoveCmdNotice;
var
  Prefix, Current, Remaining: String;
  Removed: Boolean;
begin
  Prefix := StateText('CmdNoticePrefix');
  if (Prefix = '') or not RegQueryStringValue(HKCU, CommandProcessorKey, CmdAutoRun, Current) then
    exit;
  if Current = Prefix then begin
    if StateNumber('CmdNoticeHadValue') = 0 then
      Removed := RegDeleteValue(HKCU, CommandProcessorKey, CmdAutoRun)
    else
      Removed := WriteCmdAutoRun('', UserStringType(CommandProcessorKey, CmdAutoRun));
  end else if Copy(Current, 1, Length(Prefix) + 3) = Prefix + ' & ' then begin
    Remaining := Copy(Current, Length(Prefix) + 4, Length(Current));
    Removed := WriteCmdAutoRun(Remaining, UserStringType(CommandProcessorKey, CmdAutoRun));
  end else begin
    Log('The CMD AutoRun value changed after the Cart startup tip was installed.');
    exit;
  end;
  if Removed then begin
    RegDeleteValue(HKCU, StateKey, 'CmdNoticePrefix');
    RegDeleteValue(HKCU, StateKey, 'CmdNoticeHadValue');
  end else
    Log('Could not remove the Cart startup tip from CMD AutoRun.');
end;

procedure ConfigureCmdNotice;
var
  Script, Prefix, Current, Updated: String;
  ValueType: LongWord;
  HadValue: Boolean;
begin
  if not StartupNoticeEnabled then begin
    RemoveCmdNotice;
    exit;
  end;
  Script := ExpandConstant('{app}\setup\cart-cmd-notice.cmd');
  if (Pos('%', Script) > 0) or (Pos('!', Script) > 0) then begin
    Log('Skipping CMD startup tip because the installation path contains CMD expansion characters.');
    exit;
  end;
  Current := '';
  HadValue := RegValueExists(HKCU, CommandProcessorKey, CmdAutoRun);
  if HadValue and not RegQueryStringValue(HKCU, CommandProcessorKey, CmdAutoRun, Current) then begin
    Log('Skipping CMD startup tip because the existing CMD AutoRun value is not a readable string.');
    exit;
  end;
  Prefix := '@if exist "' + Script + '" call "' + Script + '"';
  if Pos(Prefix, Current) > 0 then
    exit;
  ValueType := UserStringType(CommandProcessorKey, CmdAutoRun);
  Updated := Prefix;
  if Current <> '' then
    Updated := Updated + ' & ' + Current;
  SaveText('CmdNoticePrefix', Prefix);
  SaveNumber('CmdNoticeHadValue', Ord(HadValue));
  if not WriteCmdAutoRun(Updated, ValueType) then
    Log('Could not write the Cart startup tip to CMD AutoRun.');
end;

procedure ConfigureDaemon;
var
  Exe, Loader: String;
  Output: TExecOutput;
  Status: Integer;
begin
  Exe := ExpandConstant('{app}\cart.exe');
  Loader := ExpandConstant('{app}\setup\cart-daemon-init.ps1');
  if EnableDaemon.Checked then begin
    if not ExecAndCaptureOutput(ExpandConstant('{app}\setup\cart-setup-helper.exe'),
      'daemon-loader "' + Exe + '" "' + Loader + '"', '', SW_HIDE, ewWaitUntilTerminated, Status, Output) or
      (Status <> 0) then begin
      if GetArrayLength(Output.StdErr) > 0 then
        Log(Output.StdErr[0]);
      RaiseException(CustomMessage('CannotConfigureDaemon'));
    end;
  end else if FileExists(Loader) and not DeleteFile(Loader) then
    RaiseException(CustomMessage('CannotConfigureDaemon'));
  SaveNumber('DaemonRequested', Ord(EnableDaemon.Checked));
end;

procedure SaveLanguage;
var
  Status: Integer;
begin
  if not ExecAndLogOutput(ExpandConstant('{app}\setup\cart-setup-helper.exe'),
    'set-language "' + ExpandConstant('{app}\setup\cart-language') + '" ' + SetupLocale,
    '', SW_HIDE, ewWaitUntilTerminated, Status, nil) or (Status <> 0) then
    RaiseException(CustomMessage('CannotSaveSettings'));
end;

procedure DaemonStopOutput(const Line: String; const Error, FirstLine: Boolean);
begin
  if not Error and (Line = 'cart-daemon-stopping') then begin
    Log(CustomMessage('StoppingDaemon'));
    if not IsUninstaller and (WizardForm.CurPageID = wpPreparing) then
      WizardForm.PreparingLabel.Caption := CustomMessage('StoppingDaemon');
  end else if not Error and (Line = 'cart-daemon-stop-timeout') then begin
    DaemonStopTimedOut := True;
    Log(CustomMessage('DaemonStopTimeout'));
  end else
    Log(Line);
end;

function DaemonStopFailure: String;
begin
  if DaemonStopTimedOut then
    Result := CustomMessage('DaemonStopTimeout')
  else
    Result := CustomMessage('CannotStopDaemon');
end;

function StopInstalledDaemon(Directory: String): Boolean;
var
  Exe, Controller, Args: String;
  Status: Integer;
begin
  DaemonStopTimedOut := False;
  Exe := AddBackslash(Directory) + 'cart.exe';
  Result := (Directory = '') or not FileExists(Exe);
  if Result then
    exit;
  if IsUninstaller then begin
    Controller := Exe;
    Args := '--stop-installed-daemon';
  end else begin
    Controller := ExpandConstant('{tmp}\cart-daemon-stop.exe');
    if not FileExists(Controller) then
      ExtractTemporaryFile('cart-daemon-stop.exe');
    Args := '--stop-installed-daemon "' + Exe + '" ' + SetupLocale;
  end;
  Result := ExecAndLogOutput(Controller, Args, '', SW_HIDE, ewWaitUntilTerminated, Status, @DaemonStopOutput) and
    (Status = 0);
end;

procedure ProbePowerShell;
var
  Status: Integer;
  Helper: String;
begin
  ExtractTemporaryFile('cart-setup-helper.exe');
  Helper := ExpandConstant('{tmp}\cart-setup-helper.exe');
  ProbeIni := ExpandConstant('{tmp}\pwsh.ini');
  if Exec(Helper, 'probe "' + ProbeIni + '" ' + SetupLocale, '', SW_HIDE, ewWaitUntilTerminated, Status) and (Status = 0) then begin
    ProbeExe := GetIniString(PowerShellSection, 'Executable', '', ProbeIni);
    ProbeVersion := GetIniString(PowerShellSection, 'Version', '', ProbeIni);
    ProbeProfile := GetIniString(PowerShellSection, 'Profile', '', ProbeIni);
    ProbePolicy := GetIniString(PowerShellSection, 'Policy', '', ProbeIni);
    ProbeLanguage := GetIniString(PowerShellSection, 'Language', '', ProbeIni);
    HasPowerShell := GetIniString(PowerShellSection, 'Supported', '0', ProbeIni) = '1';
  end;
  Log(FmtMessage(CustomMessage('PowerShellProbeLog'), [ProbeVersion, ProbeLanguage, ProbePolicy]));
end;

procedure CopyCommand(Sender: TObject);
begin
  CommandBox.SelectAll;
  SendMessage(CommandBox.Handle, WmCopy, 0, 0);
end;

procedure OpenPowerShellHelp(Sender: TObject);
var
  ErrorCode: Integer;
begin
  if not ShellExec('open', OfficialPowerShell, '', '', SW_SHOWNORMAL, ewNoWait, ErrorCode) then
    MsgBox(OfficialPowerShell, mbInformation, MB_OK);
end;

procedure ShowPowerShellOptions(Page: TWizardPage);
var
  CopyButton, HelpButton: TNewButton;
  Command: String;
begin
  EnableProfile.Visible := HasPowerShell;
  EnableDaemon.Visible := True;
  if HasPowerShell then begin
    PowerShellStatus.Caption := FmtMessage(CustomMessage('PowerShellDetected'), [ProbeVersion]);
    if ProbeLanguage <> 'FullLanguage' then begin
      PowerShellStatus.Caption := PowerShellStatus.Caption + ' ' + CustomMessage('PowerShellLanguageMode');
      EnableProfile.Enabled := False;
    end else if (ProbePolicy = 'Restricted') or (ProbePolicy = 'AllSigned') then
      PowerShellStatus.Caption := PowerShellStatus.Caption + ' ' + CustomMessage('PowerShellPolicy');
    EnableDaemon.SetBounds(0, ScaleY(84), PowerShellPage.SurfaceWidth, ScaleY(22));
    exit;
  end;

  if ProbeVersion = '' then begin
    PowerShellStatus.Caption := CustomMessage('PowerShellMissing');
    Command := 'winget install' + StablePackage;
  end else begin
    PowerShellStatus.Caption := FmtMessage(CustomMessage('PowerShellTooOld'), [ProbeVersion]);
    Command := 'winget upgrade' + StablePackage;
  end;

  CommandBox := TNewEdit.Create(Page);
  CommandBox.Parent := Page.Surface;
  CommandBox.ReadOnly := True;
  CommandBox.Text := Command;
  CommandBox.SetBounds(0, ScaleY(56), Page.SurfaceWidth, ScaleY(24));

  CopyButton := TNewButton.Create(Page);
  CopyButton.Parent := Page.Surface;
  CopyButton.Caption := CustomMessage('CopyCommand');
  CopyButton.SetBounds(0, ScaleY(88), ScaleX(112), ScaleY(24));
  CopyButton.OnClick := @CopyCommand;
  HelpButton := TNewButton.Create(Page);
  HelpButton.Parent := Page.Surface;
  HelpButton.Caption := CustomMessage('OfficialDownload');
  HelpButton.SetBounds(ScaleX(122), ScaleY(88), ScaleX(125), ScaleY(24));
  HelpButton.OnClick := @OpenPowerShellHelp;
end;

procedure ActivatePowerShellPage(Page: TWizardPage);
var
  BackEnabled, NextEnabled, CancelEnabled: Boolean;
begin
  if PowerShellProbed then
    exit;

  BackEnabled := WizardForm.BackButton.Enabled;
  NextEnabled := WizardForm.NextButton.Enabled;
  CancelEnabled := WizardForm.CancelButton.Enabled;
  WizardForm.BackButton.Enabled := False;
  WizardForm.NextButton.Enabled := False;
  WizardForm.CancelButton.Enabled := False;
  PowerShellProgress.Visible := not WizardSilent;
  try
    try
      ProbePowerShell;
    except
      Log('PowerShell detection failed: ' + GetExceptionMessage);
    end;
    ShowPowerShellOptions(Page);
    PowerShellProbed := True;
  finally
    PowerShellProgress.Visible := False;
    WizardForm.BackButton.Enabled := BackEnabled;
    WizardForm.NextButton.Enabled := NextEnabled;
    WizardForm.CancelButton.Enabled := CancelEnabled;
  end;
end;

procedure CancelPowerShellPage(Page: TWizardPage; var Cancel, Confirm: Boolean);
begin
  if PowerShellProgress.Visible then
    Cancel := False;
end;

procedure InitializeWizard;
var
  DefenderHint: TNewStaticText;
  InitialData: String;
begin
  PreviousApp := StateText('AppDir');
  PreviousData := StateText('DataDir');
  StartupNoticeEnabled := ExpandConstant('{param:CARTSTARTUPNOTICE|}') <> '0';
  InitialData := PreviousData;
  if InitialData = '' then begin
    InitialData := GetEnv(DataVariable);
    if not IsAbsoluteDirectory(InitialData) then
      InitialData := ExpandConstant('{localappdata}\cart\data');
  end;
  DataPage := CreateInputDirPage(wpSelectDir, CustomMessage('ToolStorageTitle'),
    CustomMessage('ToolStorageDescription'), CustomMessage('ToolStoragePrompt'), False, '');
  DataPage.Add(CustomMessage('ToolDirectory'));
  DataPage.Values[0] := InitialData;
  EnableDefenderExclusion := TNewCheckBox.Create(DataPage);
  EnableDefenderExclusion.Parent := DataPage.Surface;
  EnableDefenderExclusion.Caption := CustomMessage('DefenderExclusion');
  EnableDefenderExclusion.SetBounds(0, DataPage.Edits[0].Top + DataPage.Edits[0].Height + ScaleY(16),
    DataPage.SurfaceWidth, ScaleY(22));
  EnableDefenderExclusion.Checked := not RegValueExists(HKCU, StateKey, 'DefenderExclusionRequested') or
    (StateNumber('DefenderExclusionRequested') <> 0);

  DefenderHint := TNewStaticText.Create(DataPage);
  DefenderHint.Parent := DataPage.Surface;
  DefenderHint.Caption := CustomMessage('DefenderExclusionHint');
  DefenderHint.AutoSize := False;
  DefenderHint.WordWrap := True;
  DefenderHint.SetBounds(ScaleX(16), EnableDefenderExclusion.Top + EnableDefenderExclusion.Height + ScaleY(4),
    DataPage.SurfaceWidth - ScaleX(16), ScaleY(60));

  PowerShellPage := CreateCustomPage(DataPage.ID, CustomMessage('PowerShellTitle'),
    CustomMessage('PowerShellDescription'));
  PowerShellPage.OnActivate := @ActivatePowerShellPage;
  PowerShellPage.OnCancelButtonClick := @CancelPowerShellPage;
  PowerShellStatus := TNewStaticText.Create(PowerShellPage);
  PowerShellStatus.Parent := PowerShellPage.Surface;
  PowerShellStatus.Caption := CustomMessage('PowerShellDetecting');
  PowerShellStatus.AutoSize := False;
  PowerShellStatus.WordWrap := True;
  PowerShellStatus.SetBounds(0, 0, PowerShellPage.SurfaceWidth, ScaleY(54));

  PowerShellProgress := TNewProgressBar.Create(PowerShellPage);
  PowerShellProgress.Parent := PowerShellPage.Surface;
  PowerShellProgress.Visible := False;
  PowerShellProgress.Style := npbstMarquee;
  PowerShellProgress.SetBounds(0, ScaleY(32), PowerShellPage.SurfaceWidth, ScaleY(14));

  EnableProfile := TNewCheckBox.Create(PowerShellPage);
  EnableProfile.Parent := PowerShellPage.Surface;
  EnableProfile.Caption := CustomMessage('EnablePowerShell');
  EnableProfile.SetBounds(0, ScaleY(58), PowerShellPage.SurfaceWidth, ScaleY(22));
  EnableProfile.Checked := (PreviousApp = '') or (StateNumber('IntegrationRequested') <> 0);
  EnableProfile.Visible := False;

  EnableDaemon := TNewCheckBox.Create(PowerShellPage);
  EnableDaemon.Parent := PowerShellPage.Surface;
  EnableDaemon.Caption := CustomMessage('EnableDaemon');
  EnableDaemon.SetBounds(0, ScaleY(116), PowerShellPage.SurfaceWidth, ScaleY(22));
  EnableDaemon.Checked := not RegValueExists(HKCU, StateKey, 'DaemonRequested') or (StateNumber('DaemonRequested') <> 0);
  EnableDaemon.Visible := False;
  case ExpandConstant('{param:CARTDAEMON|}') of
    '0': EnableDaemon.Checked := False;
    '1': EnableDaemon.Checked := True;
  end;
end;

function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo,
  MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
begin
  Result := MemoDirInfo + NewLine + NewLine + CustomMessage('ToolDirectory') + NewLine + Space + DataRoot +
    NewLine + NewLine + CustomMessage('AddUserPath');
  if not WizardSilent and EnableDefenderExclusion.Checked then
    Result := Result + NewLine + CustomMessage('DefenderExclusion');
end;

function BuiltInShim(Index: Integer): String;
begin
  case Index of
    0: Result := 'java';
    1: Result := 'go';
    2: Result := 'python';
    3: Result := 'node';
  end;
end;

function CanInstallShim(const Filename, Tool: String): Boolean;
var
  InstalledHash: String;
begin
  Result := not FileExists(Filename) and not DirExists(Filename);
  if Result then
    exit;
  { The registry key comparison is case-insensitive, including the legacy JavaShimHash. }
  InstalledHash := StateText(Tool + 'ShimHash');
  if (PreviousApp = '') or (InstalledHash = '') then
    exit;
  try
    Result := CompareText(GetSHA256OfFile(Filename), InstalledHash) = 0;
  except
    Result := False;
  end;
end;

function BuiltInShimConflict(const Directory: String): String;
var
  Index: Integer;
  Tool, Filename, MessageId: String;
begin
  Result := '';
  for Index := 0 to 3 do begin
    Tool := BuiltInShim(Index);
    Filename := AddBackslash(Directory) + Tool + '.exe';
    if not CanInstallShim(Filename, Tool) then begin
      MessageId := 'ShimConflict';
      if Tool = 'java' then
        MessageId := 'JavaShimConflict';
      Result := FmtMessage(CustomMessage(MessageId), [Filename]);
      exit;
    end;
  end;
end;

function MaintainCustomShims(const Action: String): Boolean;
var
  Directory, Exe: String;
  ResultCode: Integer;
begin
  Directory := ExpandConstant('{app}');
  if not FileExists(AddBackslash(Directory) + 'setup\cart-shims.json') then begin
    Result := True;
    exit;
  end;
  Exe := AddBackslash(Directory) + 'cart.exe';
  Result := Exec(Exe, Action, Directory, SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := Result and (ResultCode = 0);
  if not Result then
    Log(Action + ' exited with ' + IntToStr(ResultCode));
end;

function CartExecutableInUse(const Filename: String): Boolean;
var
  Handle: THandle;
  ErrorCode: Integer;
begin
  { A running executable's image mapping denies write access. Open without modifying it. }
  Handle := CreateFileW(Filename, FileWriteData, ShareReadWriteDelete, 0, OpenExisting, 0, 0);
  Result := False;
  if Handle <> THandle(-1) then
    CloseHandle(Handle)
  else begin
    ErrorCode := DLLGetLastError;
    Result := (ErrorCode = ErrorSharingViolation) or (ErrorCode = ErrorUserMappedFile);
  end;
end;

function IsGuiWindowForFile(Window: HWND; const Filename: String): Boolean;
var
  ProcessId, Size: LongWord;
  Process: THandle;
  ImagePath: String;
begin
  Result := False;
  if GetWindowThreadProcessId(Window, ProcessId) = 0 then
    exit;
  Process := OpenProcess(ProcessQueryLimitedInformation, 0, ProcessId);
  if Process = 0 then
    exit;
  try
    Size := 32768;
    SetLength(ImagePath, Size);
    if QueryFullProcessImageNameW(Process, 0, ImagePath, Size) <> 0 then
      Result := CompareText(Copy(ImagePath, 1, Size), Filename) = 0;
  finally
    CloseHandle(Process);
  end;
end;

procedure RequestGuiClose(const Filename: String);
var
  Window, NextWindow: HWND;
  Index: Integer;
  Requested: Boolean;
begin
  Requested := False;
  Window := FindWindowExW(0, 0, 'CartReviewWindow', 'Cart');
  for Index := 1 to 256 do begin
    if Window = 0 then
      break;
    NextWindow := FindWindowExW(0, Window, 'CartReviewWindow', 'Cart');
    if IsGuiWindowForFile(Window, Filename) then
      if PostMessageW(Window, WmClose, 0, 0) <> 0 then
        Requested := True;
    Window := NextWindow;
  end;
  if Requested then begin
    Log('Requested graceful Cart GUI shutdown: ' + Filename);
    for Index := 1 to 50 do begin
      if not CartExecutableInUse(Filename) then
        exit;
      Sleep(100);
    end;
  end;
end;

function GuiInstallProblem(const Directory: String; CloseRunningGui: Boolean): String;
var
  Filename, Hash: String;
begin
  Result := '';
  Filename := AddBackslash(Directory) + 'cart-gui.exe';
  if not (FileExists(Filename) or DirExists(Filename)) then
    exit;
  Hash := StateText('GuiHash');
  try
    if (Hash <> '') and (CompareText(Hash, GetSHA256OfFile(Filename)) = 0) then begin
      if CartExecutableInUse(Filename) then begin
        if CloseRunningGui then
          RequestGuiClose(Filename);
        if CartExecutableInUse(Filename) then
          Result := FmtMessage(CustomMessage('CartGuiInUse'), [Filename]);
      end;
      exit;
    end;
  except
    Log('Could not verify ownership of ' + Filename);
  end;
  Result := FmtMessage(CustomMessage('CartGuiConflict'), [Filename]);
end;

function CheckInstallation: String;
var
  Directory, TestFile, CartExe: String;
begin
  Result := '';
  Directory := WizardDirValue;
  CartExe := AddBackslash(Directory) + 'cart.exe';
  if not IsAbsoluteDirectory(Directory) then
    Result := CustomMessage('InvalidProgramDirectory')
  else if (PreviousApp <> '') and (CompareText(Directory, PreviousApp) <> 0) then
    Result := FmtMessage(CustomMessage('ReinstallProgramDirectory'), [PreviousApp]);
  if Result = '' then
    Result := BuiltInShimConflict(Directory);
  if Result <> '' then
    exit;
  if not IsAbsoluteDirectory(DataRoot) then
    Result := CustomMessage('InvalidToolDirectory')
  else if (PreviousData <> '') and (CompareText(DataRoot, PreviousData) <> 0) then
    Result := CustomMessage('ReuseToolDirectory')
  else begin
    Directory := AddBackslash(DataRoot) + 'java';
    if not ForceDirectories(Directory) then begin
      Result := FmtMessage(CustomMessage('CannotCreateJdkDirectory'), [Directory]);
      exit;
    end;
    TestFile := GenerateUniqueName(AddBackslash(Directory), '.cart-write-test');
    if (TestFile = '') or not SaveStringToFile(TestFile, '', False) then
      Result := FmtMessage(CustomMessage('CannotWriteJdkDirectory'), [Directory])
    else if not DeleteFile(TestFile) then
      Result := FmtMessage(CustomMessage('CannotRemoveWriteTest'), [Directory]);
    if Result = '' then
      Result := GuiInstallProblem(WizardDirValue, True);
    if Result = '' then begin
      if not StopInstalledDaemon(PreviousApp) then
        Result := DaemonStopFailure
      else if CartExecutableInUse(CartExe) then
        Result := FmtMessage(CustomMessage('CartExecutableInUse'), [CartExe]);
    end;
  end;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Problem: String;
begin
  Result := True;
  if CurPageID = DataPage.ID then begin
    if (PreviousData <> '') and (CompareText(DataRoot, PreviousData) <> 0) then begin
      MsgBox(FmtMessage(CustomMessage('ReinstallToolDirectory'), [PreviousData]), mbError, MB_OK);
      Result := False;
    end else if not IsAbsoluteDirectory(DataRoot) then begin
      MsgBox(CustomMessage('InvalidToolDirectory'), mbError, MB_OK);
      Result := False;
    end;
  end else if (CurPageID = wpReady) and not WizardSilent then begin
    Problem := CheckInstallation;
    Result := Problem = '';
    if not Result then begin
      Log(Problem);
      WizardForm.ReadyMemo.Lines.Text := Problem + #13#10#13#10 + CustomMessage('RetryInstallation');
      WizardForm.NextButton.Caption := SetupMessage(msgRetryCancelRetry);
    end;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if WizardSilent then
    Result := CheckInstallation
  else
    Result := GuiInstallProblem(WizardDirValue, False);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Index: Integer;
  Tool: String;
begin
  if CurStep = ssDone then
    RecordTemporarySetupLog;
  if CurStep <> ssPostInstall then
    exit;
  SetDataRoot(DataRoot);
  AddUserPath(ExpandConstant('{app}'));
  SaveText('AppDir', ExpandConstant('{app}'));
  SaveText('GuiHash', GetSHA256OfFile(ExpandConstant('{app}\cart-gui.exe')));
  for Index := 0 to 3 do begin
    Tool := BuiltInShim(Index);
    SaveText(Tool + 'ShimHash', GetSHA256OfFile(ExpandConstant('{app}') + '\' + Tool + '.exe'));
  end;
  SaveText('DataDir', DataRoot);
  SaveNumber('IntegrationRequested', Ord(EnableProfile.Checked));
  SaveNumber('StartupNoticeRequested', Ord(StartupNoticeEnabled));
  SaveLanguage;
  if not MaintainCustomShims('--upgrade-shims') then
    SuppressibleMsgBox(CustomMessage('CannotMaintainShims'), mbError, MB_OK, IDOK);
  ConfigureDaemon;
  ConfigureProfiles;
  ConfigureCmdNotice;

  FinishNote := FmtMessage(CustomMessage('FinishNote'), [DataRoot]);
  if not HasPowerShell then
    FinishNote := FinishNote + #13#10#13#10 + CustomMessage('FinishPowerShellMissing')
  else if WantShortcut and EnableProfile.Checked and not ProfileEnabled then
    FinishNote := FinishNote + #13#10#13#10 + CustomMessage('FinishPowerShellShortcut');
  if WizardSilent then
    Log('Skipping Windows Defender exclusion in silent setup.')
  else begin
    SaveNumber('DefenderExclusionRequested', Ord(EnableDefenderExclusion.Checked));
    if EnableDefenderExclusion.Checked then
      if not AddDefenderExclusion(DataRoot) then
        FinishNote := FinishNote + #13#10#13#10 + CustomMessage('DefenderExclusionFailed');
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
var
  RunListTop: Integer;
begin
  if CurPageID = wpFinished then begin
    if SetEnvironmentVariableW(DataVariable, DataRoot) = 0 then
      Log('Could not set CART_INSTALL_ROOT for the Cart launch.');
    WizardForm.FinishedLabel.Caption := FinishNote;
    WizardForm.AdjustLabelHeight(WizardForm.FinishedLabel);
    RunListTop := WizardForm.FinishedLabel.Top + WizardForm.FinishedLabel.Height + ScaleY(12);
    WizardForm.IncTopDecHeight(WizardForm.RunList, RunListTop - WizardForm.RunList.Top);
  end;
end;

function CleanupCheckBox(Form: TSetupForm; Y: Integer; const MessageName: String;
  Available: Boolean): TNewCheckBox;
begin
  Result := TNewCheckBox.Create(Form);
  Result.Parent := Form;
  Result.Caption := CustomMessage(MessageName);
  Result.SetBounds(ScaleX(12), ScaleY(Y), Form.ClientWidth - ScaleX(24), ScaleY(24));
  Result.Enabled := Available;
  Result.Checked := Available;
end;

function InitializeUninstall: Boolean;
var
  Form: TSetupForm;
  Prompt: TNewStaticText;
  PathOption, RootOption, LogsOption: TNewCheckBox;
  ContinueButton, CancelButton: TNewButton;
  Files: TArrayOfString;
  ButtonWidth: Integer;
begin
  if CartExecutableInUse(ExpandConstant('{app}\cart-gui.exe')) then begin
    Log(FmtMessage(CustomMessage('CartGuiInUse'), [ExpandConstant('{app}\cart-gui.exe')]));
    SuppressibleMsgBox(FmtMessage(CustomMessage('CartGuiInUse'), [ExpandConstant('{app}\cart-gui.exe')]),
      mbError, MB_OK, IDOK);
    Result := False;
    exit;
  end;
  CleanPath := StateText('PathEntry') <> '';
  CleanRoot := StateText('OwnedRoot') <> '';
  CleanLogs := RegGetValueNames(HKCU, TemporaryLogsKey, Files) and (GetArrayLength(Files) > 0);
  Result := True;
  if UninstallSilent then begin
    Result := StopInstalledDaemon(StateText('AppDir'));
    exit;
  end;

#if Ver >= EncodeVer(6, 6, 0)
  Form := CreateCustomForm(416, 175, True, True);
#else
  Form := CreateCustomForm;
  Form.ClientWidth := ScaleX(416);
  Form.ClientHeight := ScaleY(175);
#endif
  try
    Form.Caption := CustomMessage('UninstallCleanupTitle');
    Prompt := TNewStaticText.Create(Form);
    Prompt.Parent := Form;
    Prompt.AutoSize := False;
    Prompt.WordWrap := True;
    Prompt.Caption := CustomMessage('UninstallCleanupPrompt');
    Prompt.SetBounds(ScaleX(12), ScaleY(12), Form.ClientWidth - ScaleX(24), ScaleY(42));

    PathOption := CleanupCheckBox(Form, 57, 'UninstallCleanPath', CleanPath);
    RootOption := CleanupCheckBox(Form, 81, 'UninstallRestoreRoot', CleanRoot);
    LogsOption := CleanupCheckBox(Form, 105, 'UninstallCleanLogs', CleanLogs);

    ContinueButton := TNewButton.Create(Form);
    ContinueButton.Parent := Form;
    ContinueButton.Caption := SetupMessage(msgButtonNext);
    ContinueButton.Default := True;
    ContinueButton.ModalResult := mrOk;
    CancelButton := TNewButton.Create(Form);
    CancelButton.Parent := Form;
    CancelButton.Caption := SetupMessage(msgButtonCancel);
    CancelButton.Cancel := True;
    CancelButton.ModalResult := mrCancel;
    ButtonWidth := Form.CalculateButtonWidth([ContinueButton.Caption, CancelButton.Caption]);
    ContinueButton.SetBounds(Form.ClientWidth - 2 * ButtonWidth - ScaleX(18), ScaleY(140), ButtonWidth, ScaleY(24));
    CancelButton.SetBounds(Form.ClientWidth - ButtonWidth - ScaleX(12), ScaleY(140), ButtonWidth, ScaleY(24));

    Result := Form.ShowModal = mrOk;
    if Result then begin
      CleanPath := PathOption.Checked;
      CleanRoot := RootOption.Checked;
      CleanLogs := LogsOption.Checked;
    end;
  finally
    Form.Free;
  end;
  if Result and not StopInstalledDaemon(StateText('AppDir')) then begin
    MsgBox(DaemonStopFailure, mbError, MB_OK);
    Result := False;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then begin
    if not MaintainCustomShims('--remove-shims') then
      RaiseException(CustomMessage('CannotMaintainShims'));
    RemoveCmdNotice;
    RemoveProfile('Profile');
    RemoveProfile('LegacyProfile');
    RemoveProfile('DesktopProfile');
    if CleanPath then
      RemoveUserPath;
    if CleanRoot then
      RestoreDataRoot;
    if CleanLogs then
      RemoveTemporarySetupLogs;
  end;
end;
