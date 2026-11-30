#requires -Version 7.2
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$JdkFixtures,
    [string]$PreviousSetup,
    [string]$OldPowerShell,
    [string]$ProbeShell,
    [string]$TempRoot
)

$ErrorActionPreference = 'Stop'
$Setup = (Resolve-Path -LiteralPath $Setup).Path
$JdkFixtures = (Resolve-Path -LiteralPath $JdkFixtures).Path
if ($PreviousSetup) { $PreviousSetup = (Resolve-Path -LiteralPath $PreviousSetup).Path }
$tempPrefix = if ($TempRoot) {
    $temp = (Get-Item -LiteralPath $TempRoot).FullName
    $env:TEMP = $temp
    $env:TMP = $temp
    [regex]::Escape((Join-Path $temp 'is-'))
}
$work = (New-Item -ItemType Directory -Path $Work).FullName
$state = 'HKCU:\Software\cart-cli\Setup'
$userEnv = 'HKCU:\Environment'
$shell = Join-Path $PSHOME 'pwsh.exe'
$profileFile = if ($ProbeShell) { Join-Path $work 'probe-profile.ps1' } else { $PROFILE.CurrentUserAllHosts }
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'cart/Cart PowerShell.lnk'
if ((Test-Path $state) -or (Test-Path -LiteralPath $profileFile) -or (Test-Path -LiteralPath $shortcut)) {
    throw 'Run this test from an isolated Windows user account with no cart installation or PowerShell profile.'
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

function Assert-UserSetting($Name, $Value, $Kind) {
    $key = Get-Item -LiteralPath $userEnv
    $actual = $key.GetValue($Name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $actualKind = $key.GetValueKind($Name)
    if ($actual -cne $Value -or $actualKind -ne $Kind) {
        throw "Expected $Name = [$Value] ($Kind), got [$actual] ($actualKind)"
    }
}

function Invoke-Installer([string]$Name, [string]$Installer = $Setup, [switch]$TemporaryLog, [switch]$ShimConflict) {
    $log = Join-Path $work "$Name.log"
    $logging = "/LOG=`"$log`""
    if ($TemporaryLog) {
        $temp = [IO.Path]::GetTempPath()
        $existingLogs = @(Get-ChildItem -LiteralPath $temp -Filter 'Setup Log *.txt' -File).FullName
        $logging = '/LOG'
    }
    $result = Start-Process -FilePath $Installer -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', `
        "/DIR=`"$app`"", $logging -WindowStyle Hidden -Wait -PassThru
    if ($ShimConflict) {
        if ($result.ExitCode -eq 0 -or (Get-Content -Raw -LiteralPath $log) -notmatch 'already exists and is not the Java launcher|已存在，且不是此安装管理的 Java 启动器') {
            throw "Setup did not report the Java shim conflict. See $log"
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
    if (Test-Path -LiteralPath $shim) { throw 'Uninstall left the Java shim installed.' }
    Assert-UserSetting CART_INSTALL_ROOT $installRootBefore ExpandString
    Assert-UserSetting Path $expectedPath ExpandString
    if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($profileFile)) -ne $originalProfile) {
        throw 'Uninstall did not preserve the original profile bytes.'
    }
    if (Test-Path -LiteralPath $shortcut) { throw 'Uninstall did not remove the cart shortcut.' }
    if (!(Test-Path -LiteralPath (Join-Path $data 'java/keep.txt'))) { throw 'Uninstall removed tool data.' }
}

$env:PSExecutionPolicyPreference = 'RemoteSigned'
$shim = Join-Path $app 'java.exe'
New-Item -ItemType Directory -Path $app | Out-Null
Set-Content -LiteralPath $shim -NoNewline -Value 'external java file'
Invoke-Installer shim-conflict -ShimConflict
if ((Get-Content -Raw -LiteralPath $shim) -cne 'external java file') { throw 'Setup overwrote the existing java.exe.' }
Remove-Item -LiteralPath $shim

if ($PreviousSetup) {
    Invoke-Installer previous-install -Installer $PreviousSetup | Out-Null
    if (Test-Path -LiteralPath $shim) { throw 'The previous installer already contains a Java shim.' }
    $log = Invoke-Installer upgrade
} else {
    $log = Invoke-Installer first-install
}
if ($log.Content -notmatch 'PowerShell probe: 7\.[0-9.]+ FullLanguage RemoteSigned') { throw 'Supported PowerShell was not detected.' }
$cart = Join-Path $app 'cart.exe'
if ((Get-FileHash -LiteralPath $shim).Hash -ne (Get-FileHash -LiteralPath $cart).Hash) { throw 'Setup installed the wrong Java shim.' }
if (!(Test-Path -LiteralPath (Join-Path $data 'java'))) { throw 'Setup did not create the java directory.' }
& $cart list
if ($LASTEXITCODE -ne 0) { throw 'cart list must work with an empty tool directory.' }
Set-Content -LiteralPath (Join-Path $data 'java/keep.txt') -Value 'user data'
Assert-UserSetting Path "$app;$expectedPath" ExpandString
Assert-UserSetting CART_INSTALL_ROOT $data String
$profileText = Get-Content -Raw -LiteralPath $profileFile
if ($profileText -notmatch '# >>> cart setup >>>') { throw 'Setup did not add the profile startup block.' }

$env:Path = "$app;$env:Path"
$assertActivated = 'if ((Get-Command cart).CommandType -ne "Function") { exit 21 }'
if ($ProbeShell) {
    & $shell -NoLogo -NoProfile -NonInteractive -Command ('. $env:CART_TEST_PROFILE; ' + $assertActivated)
} else {
    & $shell -NoLogo -NonInteractive -Command $assertActivated
}
if ($LASTEXITCODE -ne 0) { throw 'A new PowerShell session did not activate cart.' }
& $env:ComSpec /d /c "where cart.exe && cart list"
if ($LASTEXITCODE -ne 0) { throw 'CMD could not find and run the installed CLI.' }
$desktopPowerShell = Join-Path $env:SystemRoot 'System32/WindowsPowerShell/v1.0/powershell.exe'
& $desktopPowerShell -NoProfile -NonInteractive -Command 'cart list; exit $LASTEXITCODE'
if ($LASTEXITCODE -ne 0) { throw 'Windows PowerShell 5.1 could not run the installed CLI.' }

$project = (New-Item -ItemType Directory -Path (Join-Path $work 'shim project')).FullName
$originalProcessPath = $env:Path
Push-Location -LiteralPath $project
try {
    $env:Path = "$app;$env:SystemRoot\System32;$env:SystemRoot"
    $env:CART_INSTALL_ROOT = $JdkFixtures
    $missing = & $env:ComSpec /d /c 'java --version' 2>&1 | Out-String
    if ($LASTEXITCODE -ne 1 -or $missing -notmatch 'cart use java@25') { throw "CMD did not get the Cart shim hint: $missing" }
    & $cart use java@25
    if ($LASTEXITCODE -ne 0) { throw 'Could not configure the shim test project.' }
    $version = & $env:ComSpec /d /c 'where java.exe && java --version' | Out-String
    if ($LASTEXITCODE -ne 0 -or $version -notmatch '(?m)^openjdk 25\.') { throw "CMD did not launch the selected Java: $version" }
    $version = & $shell -NoProfile -NonInteractive -Command 'java --version; exit $LASTEXITCODE' | Out-String
    if ($LASTEXITCODE -ne 0 -or $version -notmatch '(?m)^openjdk 25\.') { throw "PowerShell did not launch the selected Java: $version" }
} finally {
    Pop-Location
    $env:Path = $originalProcessPath
    $env:CART_INSTALL_ROOT = $data
}

Invoke-Installer reinstall | Out-Null
Assert-UserSetting Path "$app;$expectedPath" ExpandString
if ((Get-FileHash -LiteralPath $shim).Hash -ne (Get-FileHash -LiteralPath $cart).Hash) { throw 'Reinstall installed the wrong Java shim.' }
if ((Get-Content -Raw -LiteralPath $profileFile) -cne $profileText) { throw 'Reinstall changed the already configured profile.' }
& $shell -NoProfile -File (Join-Path $PSScriptRoot 'pwsh.ps1') -Cart $cart -InstallRoot $JdkFixtures
if ($LASTEXITCODE -ne 0) { throw 'Installed cart failed the Java switching test.' }
Invoke-Uninstall first-uninstall
if (!(Test-Path -LiteralPath $log.Path)) { throw 'Uninstall removed an explicitly named setup log.' }

$env:PSExecutionPolicyPreference = 'Restricted'
$log = Invoke-Installer restricted-install
if ($log.Content -notmatch 'PowerShell probe: 7\.[0-9.]+ FullLanguage Restricted') { throw 'Restricted policy was not detected.' }
if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($profileFile)) -ne $originalProfile) {
    throw 'The restricted installation changed the user profile.'
}
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
if ($link.Arguments -notmatch '^-NoLogo -NoProfile -NoExit -Command "(.*)"$') { throw 'Unexpected Cart PowerShell shortcut arguments.' }
& $link.TargetPath -NoLogo -NoProfile -NonInteractive -Command ($Matches[1] + '; if ((Get-Command cart).CommandType -ne "Function") { exit 22 }')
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
