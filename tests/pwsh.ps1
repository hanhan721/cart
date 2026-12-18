#requires -Version 7.2
param(
    [Parameter(Mandatory)][string]$Cart,
    [Parameter(Mandatory)][string]$InstallRoot,
    [long]$AffinityMask,
    [string]$ChildDir
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$Cart = (Resolve-Path -LiteralPath $Cart).Path
$env:CART_INSTALL_ROOT = (Resolve-Path -LiteralPath $InstallRoot).Path
if ($AffinityMask) {
    [Diagnostics.Process]::GetCurrentProcess().ProcessorAffinity = [IntPtr]$AffinityMask
}

function Get-CartInit {
    $activation = & $Cart init pwsh | Out-String
    if ($LASTEXITCODE -ne 0) { throw 'cart init failed' }
    return $activation
}

function Assert-Java($Version) {
    $actual = & (Get-Command java.exe -CommandType Application -TotalCount 1).Source -version 2>&1 | Out-String
    if ($actual -notmatch ('version "' + [regex]::Escape($Version) + '"')) {
        throw "Expected Java $Version, got $actual"
    }
    if ($env:JAVA_HOME -ne $env:JDK_HOME) { throw 'JAVA_HOME and JDK_HOME disagree' }
}

if ($ChildDir) {
    Remove-Item -LiteralPath Env:JAVA_HOME -ErrorAction Ignore
    $env:JDK_HOME = ''
    $originalJdk = $env:JDK_HOME
    Set-Location -LiteralPath $ChildDir
    Invoke-Expression (Get-CartInit)
    Assert-Java '25.0.2'
    Set-Location -LiteralPath (Split-Path -Parent $ChildDir)
    if ($null -ne $env:JAVA_HOME -or $env:JDK_HOME -cne $originalJdk) {
        throw 'Leaving the project did not restore the original unset and empty Java variables'
    }
    exit 0
}

function Write-Project($Path, $Version) {
    @"
[tools]
java = { distribution = "openjdk", version = "$Version" }
"@ | Set-Content -Encoding utf8NoBOM -LiteralPath (Join-Path $Path 'cart.toml')
}

function Get-P95($Samples) {
    $sorted = @($Samples | Sort-Object)
    [math]::Round($sorted[[int][math]::Ceiling($sorted.Count * 0.95) - 1], 3)
}

$work = Join-Path (Split-Path -Parent $Cart) ("pwsh-" + [guid]::NewGuid())
$project = Join-Path $work "project 中文 ' ’"
$child = Join-Path $project 'child'
$other = Join-Path $work 'other'
[void][IO.Directory]::CreateDirectory($child)
[void][IO.Directory]::CreateDirectory($other)
Write-Project $project '21.0.1'
Write-Project $other '25.0.2'

$versions = & $Cart list --plain | Out-String
foreach ($version in '21.0.1', '21.0.2', '25.0.2') {
    if (-not $versions.Contains("java@$version`t")) { throw "Missing OpenJDK $version" }
}

$baseline = foreach ($index in 1..200) {
    Set-Location -LiteralPath $other
    (Measure-Command { Set-Location -LiteralPath $project }).TotalMilliseconds
}
Set-Location -LiteralPath $work
$env:JAVA_HOME = 'external-java'
$env:JDK_HOME = 'external-jdk'
$originalPath = $env:Path
Invoke-Expression (Get-CartInit)
Invoke-Expression (Get-CartInit)
$event = $ExecutionContext.SessionState.InvokeCommand.LocationChangedAction
if ($event.GetInvocationList().Count -ne 1) { throw 'Reactivation registered a second hook' }
Set-Location -LiteralPath $project
Assert-Java '21.0.1'
Set-Location -LiteralPath $child
Assert-Java '21.0.1'
$projectFile = Join-Path $project 'cart.toml'
$originalWriteTime = [IO.File]::GetLastWriteTimeUtc($projectFile)
Write-Project $project '25.0.2'
[IO.File]::SetLastWriteTimeUtc($projectFile, $originalWriteTime)
cart refresh
Assert-Java '25.0.2'
Write-Project $project '21.0.1'
Write-Project $child '25.0.2'
cart refresh
Assert-Java '25.0.2'
$env:JAVA_HOME = 'external-override'
$env:Path = $originalPath
$installOutput = cart install | Out-String
if ($LASTEXITCODE -ne 0) { throw 'Project installation failed' }
Assert-Java '25.0.2'
$expectedHome = Join-Path $env:CART_INSTALL_ROOT 'java\25.0.2'
foreach ($line in 'java@25.0.2', "PATH: $expectedHome\bin", "JAVA_HOME=$expectedHome", "JDK_HOME=$expectedHome") {
    if (-not $installOutput.Contains($line)) { throw "Project installation did not report $line" }
}
Remove-Item -LiteralPath (Join-Path $child 'cart.toml')
Set-Location -LiteralPath $project
Set-Location -LiteralPath $child
Assert-Java '21.0.1'

Set-Location -LiteralPath $project
cart use java@21
Assert-Java '21.0.2'
$before = Get-Content -Raw -LiteralPath $projectFile
cart use java@999 2>$null
if ($LASTEXITCODE -eq 0 -or (Get-Content -Raw -LiteralPath $projectFile) -cne $before) {
    throw 'Failed cart use changed the project'
}
Assert-Java '21.0.2'
pwsh -NoProfile -File $PSCommandPath -Cart $Cart -InstallRoot $env:CART_INSTALL_ROOT -ChildDir $other
if ($LASTEXITCODE -ne 0) { throw 'Second terminal failed to select its JDK' }
Assert-Java '21.0.2'
Set-Location -LiteralPath $work
if ($env:JAVA_HOME -ne 'external-java' -or $env:JDK_HOME -ne 'external-jdk' -or $env:Path -cne $originalPath) {
    throw 'The original shell environment was not restored'
}

$realExecutable = $global:CartJavaSession.Exe
$global:CartJavaSession.Exe = Join-Path $work 'missing-cart.exe'
try {
    Set-Location -LiteralPath $project
    Assert-Java '21.0.2'
} finally {
    $global:CartJavaSession.Exe = $realExecutable
}

$invalid = Join-Path $work 'invalid'
[void][IO.Directory]::CreateDirectory($invalid)
Write-Project $invalid '999.0.1'
Set-Location -LiteralPath $invalid
if ($env:JAVA_HOME -ne 'external-java' -or $env:Path -cne $originalPath) {
    throw 'A missing JDK left the previous project environment active'
}
Set-Content -LiteralPath (Join-Path $invalid 'cart.toml') -Value '[tools'
Set-Location -LiteralPath $project
Set-Location -LiteralPath $invalid
if ($env:JAVA_HOME -ne 'external-java' -or $env:Path -cne $originalPath) {
    throw 'Invalid TOML left the previous project environment active'
}

$warm = foreach ($index in 1..200) {
    Set-Location -LiteralPath $other
    (Measure-Command { Set-Location -LiteralPath $project }).TotalMilliseconds
}
$cold = foreach ($index in 1..40) {
    Set-Location -LiteralPath $other
    $global:CartJavaSession.Configs.Clear()
    (Measure-Command { Set-Location -LiteralPath $project }).TotalMilliseconds
}
$changed = foreach ($index in 1..40) {
    Set-Location -LiteralPath $other
    $version = if ($index % 2) { '21.0.1' } else { '21.0.2' }
    Write-Project $project $version
    [IO.File]::SetLastWriteTimeUtc($projectFile, [datetime]'2026-01-01' + [timespan]::FromSeconds($index))
    (Measure-Command { Set-Location -LiteralPath $project }).TotalMilliseconds
    if ((Split-Path -Leaf $env:JAVA_HOME) -ne $version) { throw 'Changed project config did not apply' }
}

[ordered]@{
    Verified = $true
    AffinityMask = $AffinityMask
    BaselineP95Ms = Get-P95 $baseline
    WarmP95Ms = Get-P95 $warm
    FirstDiscoveryP95Ms = Get-P95 $cold
    ConfigChangedP95Ms = Get-P95 $changed
} | ConvertTo-Json
if ((Get-P95 $warm) -ge 20) { throw 'Warm cd P95 exceeded 20 ms' }

$multi = Join-Path $work 'multi'
$nested = Join-Path $multi 'nested'
$tools = Join-Path $work 'multi-tools'
$java = Join-Path $tools 'java\21.0.2\bin\java.exe'
$node = Join-Path $tools 'node\22.14.0\node.exe'
$compiler = Join-Path $tools 'c++\1.1\bin\c++.exe'
$compilerAlternate = Join-Path $tools 'c++\1.1\other\c++.exe'
foreach ($exe in $java, $node, $compiler, $compilerAlternate) {
    [void][IO.Directory]::CreateDirectory((Split-Path -Parent $exe))
    Copy-Item -LiteralPath $Cart -Destination $exe
}
[void][IO.Directory]::CreateDirectory($nested)
$maven = Join-Path $tools 'maven\3.9.9\bin\mvn.cmd'
[void][IO.Directory]::CreateDirectory((Split-Path -Parent $maven))
Set-Content -LiteralPath $maven -Value '@echo %~1^|%~2^|%~3'
$env:CART_TEST_MAVEN_HOME = 'external-maven'
Write-Project $multi '21.0.2'
@'
[tools]
node = { version = "22.14.0" }
"c++" = { version = "1.1" }
maven = { version = "3.9.9" }
'@ | Set-Content -LiteralPath (Join-Path $nested 'cart.toml')
$rules = Join-Path $tools 'tools.toml'
@'
[tools."c++"]
exe = 'bin\c++.exe'
home_env = ["CART_TEST_COMPILER_HOME"]
[tools.maven]
exe = 'bin\mvn.cmd'
home_env = ["CART_TEST_MAVEN_HOME"]
'@ | Set-Content -LiteralPath $rules
$env:CART_TEST_COMPILER_HOME = 'external-compiler'
Set-Location -LiteralPath $work
$env:CART_INSTALL_ROOT = $tools
cart refresh
Set-Location -LiteralPath $nested
if ((cart exec maven@3.9.9 -- mvn --version) -cne '--version||' -or $LASTEXITCODE) {
    throw 'Versioned cart exec did not forward the Maven command'
}
if ((cart exec -- mvn 'two words' -- --version) -cne 'two words|--|--version' -or $LASTEXITCODE) {
    throw 'Project cart exec changed child arguments'
}
if ((cart exec maven@3 '--' mvn --version) -cne '--version||' -or $LASTEXITCODE) {
    throw 'Quoted exec separator must pass through once'
}
if ((Get-Command java.exe).Source -ne $java -or (Get-Command node.exe).Source -ne $node -or
    (Get-Command mvn.cmd).Source -ne $maven -or
    $env:CART_TEST_MAVEN_HOME -ne (Join-Path $tools 'maven\3.9.9') -or
    (Get-Command c++.exe).Source -ne $compiler -or
    $env:CART_TEST_COMPILER_HOME -ne (Join-Path $tools 'c++\1.1')) {
    throw 'Parent and child projects did not activate Java, Node.js, and the custom tool together'
}
(Get-Content -Raw -LiteralPath $rules).Replace('bin\c++.exe', 'other\c++.exe') | Set-Content -LiteralPath $rules
cart refresh
if ((Get-Command c++.exe).Source -ne $compilerAlternate) { throw 'Refresh did not reload the changed tool rule' }
Remove-Item -LiteralPath $node
cart refresh
if ((Get-Command java.exe).Source -ne $java -or (Get-Command c++.exe).Source -ne $compilerAlternate -or
    $env:Path.Split([IO.Path]::PathSeparator) -contains (Split-Path -Parent $node)) {
    throw 'A missing Node executable changed the other tools or stayed on PATH'
}
Set-Location -LiteralPath $work
if ($env:Path -cne $originalPath -or $env:JAVA_HOME -ne 'external-java' -or
    $env:JDK_HOME -ne 'external-jdk' -or $env:CART_TEST_MAVEN_HOME -ne 'external-maven' -or
    $env:CART_TEST_COMPILER_HOME -ne 'external-compiler') {
    throw 'Leaving a multi-tool project did not restore the session environment'
}

Set-Location -LiteralPath $multi
if ($env:JAVA_HOME -ne (Join-Path $tools 'java\21.0.2') -or (Get-Command java.exe).Source -ne $java) {
    throw 'The multi project did not activate Java before unuse'
}
cart unuse java
if ($env:JAVA_HOME -ne 'external-java' -or $env:JDK_HOME -ne 'external-jdk' -or
    $env:Path.Split([IO.Path]::PathSeparator) -contains (Split-Path -Parent $java)) {
    throw 'cart unuse did not deactivate the project Java in this session'
}
if ((Get-Content -Raw -LiteralPath (Join-Path $multi 'cart.toml')) -match 'java') {
    throw 'cart unuse left java in the project configuration'
}
