#requires -Version 7.2
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$JdkFixtures,
    [string]$PreviousSetup,
    [string]$OldPowerShell,
    [string]$ProbeShell,
    [string]$TempRoot,
    [Parameter(Mandatory)][string]$ExpectedUserSid
)

$ErrorActionPreference = 'Stop'
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
if ($identity.User.Value -ne $ExpectedUserSid -or
    $identity.User.Value -match '-500$' -or
    ([Security.Principal.WindowsPrincipal]::new($identity)).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Use the SID of a disposable, non-admin Windows account for this test.'
}
$profileRecord = Get-ItemPropertyValue -LiteralPath "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$ExpectedUserSid" -Name ProfileImagePath
$profileRoot = [Environment]::ExpandEnvironmentVariables($profileRecord).TrimEnd('\') + '\'
$programs = [Environment]::GetFolderPath('Programs')
$desktop = [Environment]::GetFolderPath('DesktopDirectory')
foreach ($path in @($env:USERPROFILE, $env:LOCALAPPDATA, $programs, $desktop, $PROFILE.CurrentUserAllHosts)) {
    if (!$path -or !(($path.TrimEnd('\') + '\').StartsWith($profileRoot, [StringComparison]::OrdinalIgnoreCase))) {
        throw 'The isolated account must have a loaded Windows profile and matching environment and Start menu paths.'
    }
}
$Setup = (Resolve-Path -LiteralPath $Setup).Path
$JdkFixtures = (Resolve-Path -LiteralPath $JdkFixtures).Path
if ($PreviousSetup) { $PreviousSetup = (Resolve-Path -LiteralPath $PreviousSetup).Path }
$tempPrefix = if ($TempRoot) {
    $temp = (Get-Item -LiteralPath $TempRoot).FullName
    $env:TEMP = $temp
    $env:TMP = $temp
    [regex]::Escape((Join-Path $temp 'is-'))
}
$state = 'HKCU:\Software\cart-cli\Setup'
$userEnv = 'HKCU:\Environment'
$cmdSettings = 'HKCU:\Software\Microsoft\Command Processor'
$shell = Join-Path $PSHOME 'pwsh.exe'
$desktopPowerShell = Join-Path $env:SystemRoot 'System32/WindowsPowerShell/v1.0/powershell.exe'
$desktopProfile = & $desktopPowerShell -NoProfile -NonInteractive -Command '$PROFILE.CurrentUserAllHosts'
if ($LASTEXITCODE -or !$desktopProfile -or !$desktopProfile.StartsWith($profileRoot, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Windows PowerShell must use the disposable Windows profile.'
}
$work = (New-Item -ItemType Directory -Path $Work).FullName
$profileFile = if ($ProbeShell) { Join-Path $work 'probe-profile.ps1' } else { $PROFILE.CurrentUserAllHosts }
$shortcut = Join-Path $programs 'cart/Cart PowerShell.lnk'
$guiShortcut = Join-Path $programs 'cart/Cart.lnk'
$desktopShortcut = Join-Path $desktop 'Cart.lnk'
if ((Test-Path $state) -or (Test-Path -LiteralPath $profileFile) -or (Test-Path -LiteralPath $desktopProfile) -or
    (Test-Path -LiteralPath $shortcut) -or (Test-Path -LiteralPath $guiShortcut) -or (Test-Path -LiteralPath $desktopShortcut) -or
    ('AutoRun' -in (Get-Item -LiteralPath $cmdSettings -ErrorAction Ignore).Property)) {
    throw 'Run this test from an isolated Windows user account with no cart installation, PowerShell profile, or CMD AutoRun.'
}

$app = Join-Path $work "cart 中文 ' ’"
$data = Join-Path $work 'tool storage 中文'
$expectedPath = '%LOCALAPPDATA%\existing;;C:\another;'
$installRootBefore = '%LOCALAPPDATA%\previous'
$env:CART_INSTALL_ROOT = $data
if ($ProbeShell) {
    $fakeBin = (New-Item -ItemType Directory -Path (Join-Path $work 'probe-shell')).FullName
    Copy-Item -LiteralPath $ProbeShell -Destination (Join-Path $fakeBin 'pwsh.exe')
    $env:CART_TEST_PWSH = $shell
    $env:CART_TEST_PROFILE = $profileFile
    $env:CART_TEST_PWSH_VERSION = $PSVersionTable.PSVersion.ToString()
    $env:Path = "$fakeBin;$env:Path"
}
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $profileFile) | Out-Null
Set-Content -LiteralPath $profileFile -Encoding Unicode -NoNewline -Value "# 用户配置`r`n# preserved"
$originalProfile = [Convert]::ToBase64String([IO.File]::ReadAllBytes($profileFile))
if (!(Test-Path -LiteralPath $userEnv)) { New-Item -Path $userEnv | Out-Null }
New-ItemProperty -Path $userEnv -Name Path -PropertyType ExpandString -Value $expectedPath -Force | Out-Null
New-ItemProperty -Path $userEnv -Name CART_INSTALL_ROOT -PropertyType ExpandString -Value $installRootBefore -Force | Out-Null
if (!(Test-Path -LiteralPath $cmdSettings)) { New-Item -Path $cmdSettings | Out-Null }
$originalAutoRun = '@set "CART_TEST_EXISTING_AUTORUN=%LOCALAPPDATA%"'
New-ItemProperty -Path $cmdSettings -Name AutoRun -PropertyType ExpandString -Value $originalAutoRun | Out-Null

function Assert-UserSetting($Name, $Value, $Kind) {
    $key = Get-Item -LiteralPath $userEnv
    $actual = $key.GetValue($Name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $actualKind = $key.GetValueKind($Name)
    if ($actual -cne $Value -or $actualKind -ne $Kind) {
        throw "Expected $Name = [$Value] ($Kind), got [$actual] ($actualKind)"
    }
}

function Invoke-Installer([string]$Name, [string]$Installer = $Setup, [switch]$TemporaryLog, [switch]$ShimConflict, [string]$DaemonOption, [string]$Language = 'english', [string]$StartupNotice, [string]$ExpectedFailure, [switch]$SkipDesktopShortcut) {
    $log = Join-Path $work "$Name.log"
    $logging = "/LOG=`"$log`""
    if ($TemporaryLog) {
        $temp = [IO.Path]::GetTempPath()
        $existingLogs = @(Get-ChildItem -LiteralPath $temp -Filter 'Setup Log *.txt' -File).FullName
        $logging = '/LOG'
    }
    $arguments = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LANG=$Language", "/DIR=`"$app`"", $logging)
    if ($DaemonOption -ne '') { $arguments += "/CARTDAEMON=$DaemonOption" }
    if ($StartupNotice -ne '') { $arguments += "/CARTSTARTUPNOTICE=$StartupNotice" }
    if ($SkipDesktopShortcut) { $arguments += '/MERGETASKS=!desktopicon' }
    $result = Start-Process -FilePath $Installer -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
    if ($ShimConflict) {
        if ($result.ExitCode -eq 0 -or (Get-Content -Raw -LiteralPath $log) -notmatch 'already exists and is not (the Java|a) launcher|已存在，且不是此安装管理的( Java )?启动器') {
            throw "Setup did not report the shim conflict. See $log"
        }
        return
    }
    if ($ExpectedFailure) {
        if ($result.ExitCode -eq 0 -or (Get-Content -Raw -LiteralPath $log) -notmatch $ExpectedFailure) {
            throw "Setup did not report the expected failure. See $log"
        }
        return
    }
    if ($result.ExitCode -ne 0) { throw "Setup failed with exit code $($result.ExitCode). See $log" }
    if ($TemporaryLog) {
        $newLogs = @(Get-ChildItem -LiteralPath $temp -Filter 'Setup Log *.txt' -File | Where-Object {
            $_.FullName -notin $existingLogs -and (Select-String -LiteralPath $_.FullName -SimpleMatch $app -Quiet)
        })
        if ($newLogs.Count -ne 1) { throw 'Expected a single temporary log from this installation.' }
        $log = $newLogs[0].FullName
    }
    $content = Get-Content -Raw -LiteralPath $log
    if ($content -notmatch 'User privileges: None') { throw "Setup was elevated. See $log" }
    if ($tempPrefix -and $content -notmatch "Created temporary directory: $tempPrefix") {
        throw "Setup did not use the requested temporary directory. See $log"
    }
    return [pscustomobject]@{ Path = $log; Content = $content }
}

function Invoke-Uninstall([string]$Name) {
    $log = Join-Path $work "$Name.log"
    $uninstaller = Get-ChildItem -LiteralPath $app -Filter 'unins*.exe' -File | Select-Object -First 1
    if (-not $uninstaller) { throw 'Setup did not install an uninstaller.' }
    $result = Start-Process -FilePath $uninstaller.FullName -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', `
        "/LOG=`"$log`"" -WindowStyle Hidden -Wait -PassThru
    if ($result.ExitCode -ne 0) { throw "Uninstall failed with exit code $($result.ExitCode). See $log" }
    if (Test-Path -LiteralPath (Join-Path $app 'cart.exe')) { throw 'Uninstall left cart.exe installed.' }
    if (Test-Path -LiteralPath $gui) { throw 'Uninstall left cart-gui.exe installed.' }
    foreach ($launcher in $builtInShims + @($customShim)) {
        if (Test-Path -LiteralPath $launcher) { throw "Uninstall left the launcher installed: $launcher" }
    }
    if (Test-Path -LiteralPath $loader) { throw 'Uninstall left the Cart activation script installed.' }
    if (Test-Path -LiteralPath $languageFile) { throw 'Uninstall left the Cart language setting installed.' }
    if (Get-InstalledDaemon) { throw 'Uninstall left the Cart background running.' }
    Assert-UserSetting CART_INSTALL_ROOT $installRootBefore ExpandString
    Assert-UserSetting Path $expectedPath ExpandString
    Assert-CmdAutoRun $false
    if (Test-Path -LiteralPath $desktopProfile) { throw 'Uninstall left a Cart-created Windows PowerShell profile.' }
    if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($profileFile)) -ne $originalProfile) {
        throw 'Uninstall did not preserve the original profile bytes.'
    }
    if (Test-Path -LiteralPath $shortcut) { throw 'Uninstall did not remove the cart shortcut.' }
    if (Test-Path -LiteralPath $guiShortcut) { throw 'Uninstall did not remove the Cart Start menu shortcut.' }
    if (Test-Path -LiteralPath $desktopShortcut) { throw 'Uninstall did not remove the Cart desktop shortcut.' }
    if (!(Test-Path -LiteralPath (Join-Path $data 'java/keep.txt'))) { throw 'Uninstall removed tool data.' }
    if ((Get-Content -Raw -LiteralPath (Join-Path $data 'tools.toml')) -notmatch 'tools.probe' -or
        !(Test-Path -LiteralPath (Join-Path $project 'cart.toml'))) { throw 'Uninstall removed Cart rules or project config.' }
}

function Assert-CmdAutoRun([bool]$Notice) {
    $key = Get-Item -LiteralPath $cmdSettings
    $actual = $key.GetValue('AutoRun', $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $expected = $originalAutoRun
    if ($Notice) {
        $scriptPath = Join-Path $app 'setup\cart-cmd-notice.cmd'
        $expected = '@if exist "{0}" call "{0}" & {1}' -f $scriptPath, $originalAutoRun
    }
    if ($actual -cne $expected -or $key.GetValueKind('AutoRun') -ne 'ExpandString') {
        throw "CMD AutoRun does not preserve the existing value and type in startup notice mode $Notice."
    }
}

function Get-InstalledDaemon {
    Get-Process -Name cart -ErrorAction Ignore | Where-Object { $_.Path -eq $cart }
}

function Assert-InstalledActivation([bool]$Background, [switch]$Chinese) {
    $command = 'if ((Get-Command cart).CommandType -ne "Function" -or $null -eq $global:CartJavaSession.Installed) { exit 21 }; '
    $command += if ($Background) {
        'if (-not $global:CartJavaSession.PipeName) { exit 23 }'
    } else {
        'if ($global:CartJavaSession.PipeName) { exit 24 }'
    }
    $command += if ($Chinese) {
        '; if (-not $global:CartJavaSession.Chinese) { exit 25 }'
    } else {
        '; if ($global:CartJavaSession.Chinese) { exit 26 }'
    }
    if ($ProbeShell) {
        & $shell -NoLogo -NoProfile -NonInteractive -Command ('. $env:CART_TEST_PROFILE; ' + $command)
    } else {
        & $shell -NoLogo -NonInteractive -Command $command
    }
    if ($LASTEXITCODE -ne 0) { throw "Cart activation did not match background mode $Background (exit $LASTEXITCODE)." }
}

$env:PSExecutionPolicyPreference = 'RemoteSigned'
$cart = Join-Path $app 'cart.exe'
$gui = Join-Path $app 'cart-gui.exe'
$builtInShims = @('java.exe', 'node.exe', 'go.exe', 'python.exe') | ForEach-Object { Join-Path $app $_ }
$shim = Join-Path $app 'java.exe'
$customShim = Join-Path $app 'cart-probe-command.exe'
$loader = Join-Path $app 'setup/cart-daemon-init.ps1'
$languageFile = Join-Path $app 'setup/cart-language'
New-Item -ItemType Directory -Path $app | Out-Null
Set-Content -LiteralPath $shim -NoNewline -Value 'external java file'
Invoke-Installer shim-conflict -ShimConflict
if ((Get-Content -Raw -LiteralPath $shim) -cne 'external java file') { throw 'Setup overwrote the existing java.exe.' }
Remove-Item -LiteralPath $shim
$externalNode = Join-Path $app 'node.exe'
Set-Content -LiteralPath $externalNode -NoNewline -Value 'external node file'
Invoke-Installer node-shim-conflict -ShimConflict
if ((Get-Content -Raw -LiteralPath $externalNode) -cne 'external node file') { throw 'Setup overwrote the existing node.exe.' }
Remove-Item -LiteralPath $externalNode

if ($PreviousSetup) {
    Invoke-Installer previous-install -Installer $PreviousSetup | Out-Null
    if (Test-Path -LiteralPath $gui) { throw 'PreviousSetup must be a CLI-only installer.' }
    $env:CART_TEST_PREVIOUS_EXE = $cart
    & $shell -NoLogo -NoProfile -NonInteractive -Command 'Invoke-Expression (& $env:CART_TEST_PREVIOUS_EXE init pwsh --daemon | Out-String); if ($null -eq $global:CartJavaSession.Installed) { exit 27 }'
    if ($LASTEXITCODE -ne 0 -or @(Get-InstalledDaemon).Count -ne 1) { throw 'Could not start a background process from the previous Cart installation.' }
    $log = Invoke-Installer upgrade -Language chinesesimplified
    if ($log.Content -notmatch '正在停止此安装的 Cart 后台进程') { throw 'Upgrade did not report stopping the old daemon in Chinese.' }
} else {
    $log = Invoke-Installer first-install -Language chinesesimplified
}
if ($log.Content -notmatch 'Skipping Windows Defender exclusion in silent setup\.') { throw 'Silent setup did not skip the Windows Defender exclusion.' }
foreach ($guiLink in @($guiShortcut, $desktopShortcut)) {
    if (!(Test-Path -LiteralPath $guiLink) -or (New-Object -ComObject WScript.Shell).CreateShortcut($guiLink).TargetPath -ne $gui) {
        throw "Setup did not create a shortcut to the installed GUI: $guiLink"
    }
}
if ($log.Content -notmatch 'PowerShell 检测结果：7\.[0-9.]+ FullLanguage RemoteSigned') { throw 'Supported PowerShell was not reported in Chinese.' }
if ((Get-Content -Raw -LiteralPath $languageFile) -cne 'zh-CN') { throw 'Setup did not save the Chinese language choice.' }
foreach ($launcher in $builtInShims) {
    if ((Get-FileHash -LiteralPath $launcher).Hash -ne (Get-FileHash -LiteralPath $cart).Hash) { throw "Setup installed the wrong shim: $launcher" }
}
if (!(Test-Path -LiteralPath (Join-Path $data 'java'))) { throw 'Setup did not create the java directory.' }
& $cart list
if ($LASTEXITCODE -ne 0) { throw 'cart list must work with an empty tool directory.' }
Set-Content -LiteralPath (Join-Path $data 'java/keep.txt') -Value 'user data'
Assert-UserSetting Path "$app;$expectedPath" ExpandString
Assert-UserSetting CART_INSTALL_ROOT $data String
$profileText = Get-Content -Raw -LiteralPath $profileFile
if ($profileText -notmatch '# >>> cart setup >>>') { throw 'Setup did not add the profile startup block.' }

$env:Path = "$app;$env:Path"
if (!(Test-Path -LiteralPath $loader) -or (Get-InstalledDaemon)) {
    throw 'Default setup must save a shared-cache loader without starting the daemon.'
}
Assert-InstalledActivation $true -Chinese
$firstDaemon = @(Get-InstalledDaemon)
if ($firstDaemon.Count -ne 1) { throw 'The first shell did not leave exactly one background process.' }
Assert-InstalledActivation $true -Chinese
if ((Get-InstalledDaemon).Id -ne $firstDaemon[0].Id) { throw 'The next shell did not reuse the same Cart daemon.' }
$runningGui = Start-Process -FilePath $guiShortcut -PassThru
if (!$runningGui) { throw 'The shortcut did not start a test-owned Cart process.' }
try {
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        Start-Sleep -Milliseconds 100
        $runningGui.Refresh()
    } until ($runningGui.HasExited -or $runningGui.MainWindowHandle -or [DateTime]::UtcNow -ge $deadline)
    if (!$runningGui.MainWindowHandle -or $runningGui.Path -ne $gui) { throw 'The shortcut did not open the installed GUI.' }
    $hash = (Get-FileHash -LiteralPath $gui).Hash
    Invoke-Installer gui-in-use -ExpectedFailure 'Cart desktop application is running'
    if ($runningGui.HasExited -or (Get-InstalledDaemon).Id -ne $firstDaemon[0].Id -or
        (Get-FileHash -LiteralPath $gui).Hash -ne $hash) {
        throw 'Setup closed the running GUI or background, or replaced the GUI image.'
    }
    $uninstallLog = Join-Path $work 'uninstall-gui-in-use.log'
    $uninstaller = Get-ChildItem -LiteralPath $app -Filter 'unins*.exe' -File | Select-Object -First 1
    $refused = Start-Process -FilePath $uninstaller.FullName -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', `
        "/LOG=`"$uninstallLog`"" -WindowStyle Hidden -Wait -PassThru
    if ($refused.ExitCode -eq 0 -or (Get-Content -Raw -LiteralPath $uninstallLog) -notmatch 'Cart desktop application is running|Cart 桌面程序正在运行') {
        throw "Uninstaller did not report the running GUI. See $uninstallLog"
    }
} finally {
    if (!$runningGui.HasExited) {
        [void]$runningGui.CloseMainWindow()
        if (!$runningGui.WaitForExit(8000)) {
            $runningGui.Kill()
            throw 'The GUI process started by this test did not close.'
        }
    }
}
Assert-CmdAutoRun $true
$scriptOutput = & $env:ComSpec /c 'echo cmd-script-output& exit /b 37'
if ($LASTEXITCODE -ne 37 -or ($scriptOutput -join "`n") -cne 'cmd-script-output') {
    throw 'The CMD startup tip changed a scripted CMD invocation.'
}
& $env:ComSpec /d /c "where cart.exe && cart list"
if ($LASTEXITCODE -ne 0) { throw 'CMD could not find and run the installed CLI.' }
& $desktopPowerShell -NoProfile -NonInteractive -Command 'cart list; exit $LASTEXITCODE'
if ($LASTEXITCODE -ne 0) { throw 'Windows PowerShell 5.1 could not run the installed CLI.' }
if ((Get-Content -Raw -LiteralPath $desktopProfile) -notmatch 'startup-notice') {
    throw 'Setup did not configure the Windows PowerShell startup tip.'
}
$scriptOutput = & $desktopPowerShell -NoLogo -NonInteractive -Command 'Write-Output "desktop-script-output"; exit 37'
if ($LASTEXITCODE -ne 37 -or ($scriptOutput -join "`n") -cne 'desktop-script-output') {
    throw 'The startup tip changed a scripted Windows PowerShell invocation.'
}

$project = (New-Item -ItemType Directory -Path (Join-Path $work 'shim project')).FullName
$originalProcessPath = $env:Path
$originalOutputEncoding = [Console]::OutputEncoding
Push-Location -LiteralPath $project
try {
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    $env:Path = "$app;$env:SystemRoot\System32;$env:SystemRoot"
    $env:CART_INSTALL_ROOT = $JdkFixtures
    $missing = & $env:ComSpec /d /c 'java --version' 2>&1 | Out-String
    if ($LASTEXITCODE -ne 1 -or $missing -notmatch '当前目录及其父目录均未配置 Java 版本。') { throw "CMD did not get the Chinese Cart shim hint: $missing" }
    $missing = & $env:ComSpec /d /c 'go version' 2>&1 | Out-String
    if ($LASTEXITCODE -ne 1 -or $missing -notmatch '当前目录及其父目录均未配置 Go 版本。') { throw "CMD did not get the Chinese Go shim hint: $missing" }
    $missing = & $shell -NoProfile -NonInteractive -Command 'node --version; exit $LASTEXITCODE' 2>&1 | Out-String
    if ($LASTEXITCODE -ne 1 -or $missing -notmatch 'cart list node') { throw "PowerShell did not get the Node.js shim hint: $missing" }
    $selection = & $cart use java@25 | Out-String
    if ($LASTEXITCODE -ne 0 -or $selection -notmatch '已将当前项目的 Java 版本设为 OpenJDK 25\.') { throw "CLI selection was not reported in Chinese: $selection" }
    $env:CART_TEST_LOADER = $loader
    $selection = & $shell -NoProfile -NonInteractive -Command '. $env:CART_TEST_LOADER; cart use java@25' | Out-String
    if ($LASTEXITCODE -ne 0 -or $selection -notmatch '已将当前项目的 Java 版本设为 OpenJDK 25\.') { throw "PowerShell selection was not reported in Chinese: $selection" }
    $env:CART_TEST_BAD_PROJECT = (New-Item -ItemType Directory -Path (Join-Path $work 'invalid project')).FullName
    Set-Content -LiteralPath (Join-Path $env:CART_TEST_BAD_PROJECT 'cart.toml') -Value '[invalid'
    $warning = & $shell -NoProfile -NonInteractive -Command 'Set-Location -LiteralPath $env:CART_TEST_BAD_PROJECT; . $env:CART_TEST_LOADER' 3>&1 | Out-String
    if ($LASTEXITCODE -ne 0 -or $warning -notmatch '无法解析.*cart\.toml.*请检查第 1 行') { throw "PowerShell warning was not reported in Chinese: $warning" }
    $version = & $env:ComSpec /d /c 'where java.exe && java --version' | Out-String
    if ($LASTEXITCODE -ne 0 -or $version -notmatch '(?m)^openjdk 25\.') { throw "CMD did not launch the selected Java: $version" }
    $version = & $shell -NoProfile -NonInteractive -Command 'java --version; exit $LASTEXITCODE' | Out-String
    if ($LASTEXITCODE -ne 0 -or $version -notmatch '(?m)^openjdk 25\.') { throw "PowerShell did not launch the selected Java: $version" }

    $env:CART_INSTALL_ROOT = $data
    $probeBin = (New-Item -ItemType Directory -Force -Path (Join-Path $data 'probe/1.0/bin')).FullName
    Copy-Item -LiteralPath (Join-Path $env:SystemRoot 'System32/cmd.exe') -Destination (Join-Path $probeBin 'cart-probe-command.exe')
    Set-Content -LiteralPath (Join-Path $data 'tools.toml') -Value '[tools.probe]', "exe = 'bin\cart-probe-command.exe'"
    & $env:ComSpec /d /c 'cart refresh && cart use probe@1.0 && cart-probe-command /d /c exit 37'
    if ($LASTEXITCODE -ne 37) { throw "CMD did not run the custom shim and preserve the exit code: $LASTEXITCODE" }
} finally {
    Pop-Location
    [Console]::OutputEncoding = $originalOutputEncoding
    $env:Path = $originalProcessPath
    $env:CART_INSTALL_ROOT = $data
}

Invoke-Installer disable-daemon -DaemonOption '0' -StartupNotice '0' | Out-Null
Assert-CmdAutoRun $false
if (Test-Path -LiteralPath $desktopProfile) { throw 'Disabling the tip left the Windows PowerShell profile.' }
if ((Test-Path -LiteralPath $loader) -or (Get-InstalledDaemon)) { throw 'Disabling the daemon did not stop it and remove the loader.' }
if ((Get-Content -Raw -LiteralPath $languageFile) -cne 'en') { throw 'Setup did not save the English language choice on reinstall.' }
$help = & $cart unknown-command 2>&1 | Out-String
if ($LASTEXITCODE -ne 1 -or $help -notmatch 'Usage: cart') { throw "Reinstalled Cart did not use English: $help" }
Assert-InstalledActivation $false
Invoke-Installer reinstall-disabled | Out-Null
Assert-CmdAutoRun $true
if ((Get-Content -Raw -LiteralPath $desktopProfile) -notmatch 'startup-notice') {
    throw 'A default reinstall did not restore the Windows PowerShell startup tip.'
}
if (Test-Path -LiteralPath $loader) { throw 'Reinstall did not remember the disabled daemon setting.' }
Invoke-Installer enable-daemon -DaemonOption '1' -StartupNotice '1' | Out-Null
Assert-CmdAutoRun $true
if (!(Test-Path -LiteralPath $loader) -or (Get-InstalledDaemon)) { throw 'Enabling the daemon did not wait for the first shell.' }
Assert-InstalledActivation $true
Assert-UserSetting Path "$app;$expectedPath" ExpandString
foreach ($launcher in $builtInShims + @($customShim)) {
    if ((Get-FileHash -LiteralPath $launcher).Hash -ne (Get-FileHash -LiteralPath $cart).Hash) { throw "Reinstall installed the wrong shim: $launcher" }
}
if ((Get-Content -Raw -LiteralPath $profileFile) -cne $profileText) { throw 'Reinstall changed the already configured profile.' }
& $shell -NoProfile -File (Join-Path $PSScriptRoot 'pwsh.ps1') -Cart $cart -InstallRoot $JdkFixtures
if ($LASTEXITCODE -ne 0) { throw 'Installed cart failed the Java switching test.' }
& $cart refresh
if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $customShim)) { throw 'Cart could not resync the custom shim before uninstall.' }
Invoke-Uninstall first-uninstall
if (!(Test-Path -LiteralPath $log.Path)) { throw 'Uninstall removed an explicitly named setup log.' }

$env:PSExecutionPolicyPreference = 'Restricted'
$log = Invoke-Installer restricted-install -SkipDesktopShortcut
if (Test-Path -LiteralPath $desktopShortcut) { throw 'Setup created the Cart desktop shortcut after opting out.' }
if ($log.Content -notmatch 'PowerShell probe: 7\.[0-9.]+ FullLanguage Restricted') { throw 'Restricted policy was not detected.' }
if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($profileFile)) -ne $originalProfile) {
    throw 'The restricted installation changed the user profile.'
}
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
if ($link.Arguments -notmatch '^-NoLogo -NoProfile -NoExit -Command "(.*)"$') { throw 'Unexpected Cart PowerShell shortcut arguments.' }
& $link.TargetPath -NoLogo -NoProfile -NonInteractive -Command ($Matches[1] + '; if ((Get-Command cart).CommandType -ne "Function" -or (-not $global:CartJavaSession.PipeName)) { exit 22 }')
if ($LASTEXITCODE -ne 0) { throw 'The Cart PowerShell shortcut did not activate cart under Restricted policy.' }
Invoke-Uninstall restricted-uninstall

$probeDir = (New-Item -ItemType Directory -Path (Join-Path $work 'probe')).FullName
$env:Path = "$probeDir;$env:SystemRoot\System32"
$env:ProgramW6432 = $probeDir
$env:ProgramFiles = $probeDir
$log = Invoke-Installer missing-install -TemporaryLog
if ($log.Content -notmatch '(?m)PowerShell probe: *\r?$') { throw 'The missing PowerShell branch did not run.' }
Invoke-Uninstall missing-uninstall
if (Test-Path -LiteralPath $log.Path) { throw 'Uninstall left the recorded temporary setup log behind.' }

if ($OldPowerShell) {
    Copy-Item -LiteralPath $OldPowerShell -Destination (Join-Path $probeDir 'pwsh.exe')
    $log = Invoke-Installer old-install
    if ($log.Content -notmatch 'PowerShell probe: 7\.1\.') { throw 'The old PowerShell branch did not run.' }
    Invoke-Uninstall old-uninstall
}

'Installer smoke tests passed.'
