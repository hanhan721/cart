#requires -Version 7.2
param(
    [Parameter(Mandatory)][string]$Jdk17,
    [Parameter(Mandatory)][string]$Jdk21,
    [ValidateRange(20, 1000)][int]$Samples = 200
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$out = Join-Path $PSScriptRoot 'out'
$programs = [ordered]@{
    Go = Join-Path $out 'cart-go.exe'
    Rust = Join-Path $out 'cart-rust.exe'
    'C++' = Join-Path $out 'cart-cpp.exe'
}
foreach ($exe in $programs.Values) { $null = Get-Item -LiteralPath $exe }
foreach ($jdk in @($Jdk17, $Jdk21)) {
    if (-not [IO.Path]::IsPathFullyQualified($jdk)) { throw "Use an absolute JDK path: $jdk" }
    $null = Get-Item -LiteralPath (Join-Path $jdk 'bin/java.exe')
}
$Jdk17 = [IO.Path]::GetFullPath($Jdk17).TrimEnd('\')
$Jdk21 = [IO.Path]::GetFullPath($Jdk21).TrimEnd('\')

$fixtures = Join-Path $out 'fixtures 中文'
$legacy = Join-Path $fixtures 'Legacy'
$legacyChild = Join-Path $legacy 'src/main'
$modern = Join-Path $fixtures 'Modern'
$unmapped = Join-Path $fixtures 'Unmapped'
foreach ($dir in @($legacyChild, $modern, $unmapped)) {
    [void][IO.Directory]::CreateDirectory($dir)
}
$map = Join-Path $fixtures 'cart map.txt'
[IO.File]::WriteAllLines($map, @('# Test map', "legacy | $Jdk17", "$modern | $Jdk21"))
$invalid = Join-Path $fixtures 'invalid.txt'
[IO.File]::WriteAllText($invalid, 'broken')

function Invoke-CartProcess([string]$exe, [string[]]$arguments) {
    $start = [Diagnostics.ProcessStartInfo]::new($exe)
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.StandardOutputEncoding = [Text.Encoding]::UTF8
    foreach ($argument in $arguments) { $start.ArgumentList.Add($argument) }
    $process = [Diagnostics.Process]::Start($start)
    try {
        $result = $process.StandardOutput.ReadToEnd()
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw "CLI exited with code $($process.ExitCode)" }
        return $result
    } finally {
        $process.Dispose()
    }
}

function Update-CartBenchmarkEnvironment {
    $jdk = Invoke-CartProcess $script:activeExe @('env', '--cwd', $PWD.Path, '--map', $map) |
        ConvertFrom-Json
    if ($null -eq $jdk) {
        $env:JAVA_HOME = $saved.JavaHome
        $env:JDK_HOME = $saved.JdkHome
        $env:Path = $saved.Path
        return
    }
    $env:JAVA_HOME = $jdk
    $env:JDK_HOME = $jdk
    $env:Path = [IO.Path]::Combine($jdk, 'bin') + [IO.Path]::PathSeparator + $saved.Path
}

function Assert-Java([string]$jdk, [int]$major) {
    if ($env:JAVA_HOME -cne $jdk -or $env:JDK_HOME -cne $jdk) {
        throw "Expected JDK $jdk, found $env:JAVA_HOME"
    }
    $java = (Get-Command java.exe -CommandType Application -TotalCount 1).Source
    if ($java -cne (Join-Path $jdk 'bin/java.exe')) { throw "Unexpected java.exe: $java" }
    $version = & java.exe -version 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0 -or $version -notmatch ('version "' + $major + '(?:[."]|$)')) {
        throw "Expected Java $major, found $version"
    }
}

function Get-Stats([System.Collections.Generic.List[double]]$values) {
    $values.Sort()
    $n = $values.Count
    [ordered]@{
        P50 = [math]::Round($values[[int][math]::Ceiling($n * 0.50) - 1], 3)
        P95 = [math]::Round($values[[int][math]::Ceiling($n * 0.95) - 1], 3)
        P99 = [math]::Round($values[[int][math]::Ceiling($n * 0.99) - 1], 3)
    }
}

$saved = @{ JavaHome = $env:JAVA_HOME; JdkHome = $env:JDK_HOME; Path = $env:Path }
$hook = [EventHandler[System.Management.Automation.LocationChangedEventArgs]] {
    param($source, $eventArgs)
    end { Update-CartBenchmarkEnvironment }
}
$invoke = $ExecutionContext.SessionState.InvokeCommand
if ($invoke.LocationChangedAction) { throw 'Run this benchmark in a fresh pwsh -NoProfile process.' }
$startLocation = $PWD.Path
$noopTimes = @{}
$envTimes = @{}
$hookTimes = @{}
$baselineTimes = [System.Collections.Generic.List[double]]::new()
$names = @($programs.Keys)

try {
    foreach ($name in $names) {
        $script:activeExe = $programs[$name]
        $noopTimes[$name] = [System.Collections.Generic.List[double]]::new()
        $envTimes[$name] = [System.Collections.Generic.List[double]]::new()
        $hookTimes[$name] = [System.Collections.Generic.List[double]]::new()
        if ((Invoke-CartProcess $activeExe @('noop')).Trim() -cne 'null') {
            throw "$name noop output differs"
        }
        if ((& $activeExe env --cwd $modern --map $invalid 2>$null) -or $LASTEXITCODE -eq 0) {
            throw "$name accepted a malformed map"
        }
        $invoke.LocationChangedAction = $hook
        Set-Location -LiteralPath $legacyChild
        Assert-Java $Jdk17 17
        Set-Location -LiteralPath $modern
        Assert-Java $Jdk21 21
        Set-Location -LiteralPath $unmapped
        if ($env:JAVA_HOME -cne $saved.JavaHome -or $env:JDK_HOME -cne $saved.JdkHome -or
            $env:Path -cne $saved.Path) { throw "$name did not restore the shell environment" }
        $invoke.LocationChangedAction = $null
    }

    # Interleave implementations, rotating the first one each iteration.
    for ($i = -15; $i -lt $Samples; $i++) {
        $target, $origin = if ($i % 2 -eq 0) { $legacyChild, $modern } else { $modern, $legacyChild }
        Set-Location -LiteralPath $origin
        $start = [Diagnostics.Stopwatch]::GetTimestamp()
        Set-Location -LiteralPath $target
        if ($i -ge 0) { $baselineTimes.Add([Diagnostics.Stopwatch]::GetElapsedTime($start).TotalMilliseconds) }

        for ($slot = 0; $slot -lt $names.Count; $slot++) {
            $name = $names[($i + 15 + $slot) % $names.Count]
            $script:activeExe = $programs[$name]
            $start = [Diagnostics.Stopwatch]::GetTimestamp()
            $null = Invoke-CartProcess $activeExe @('noop')
            if ($i -ge 0) { $noopTimes[$name].Add([Diagnostics.Stopwatch]::GetElapsedTime($start).TotalMilliseconds) }

            $start = [Diagnostics.Stopwatch]::GetTimestamp()
            $null = Invoke-CartProcess $activeExe @('env', '--cwd', $target, '--map', $map)
            if ($i -ge 0) { $envTimes[$name].Add([Diagnostics.Stopwatch]::GetElapsedTime($start).TotalMilliseconds) }

            Set-Location -LiteralPath $origin
            $invoke.LocationChangedAction = $hook
            $start = [Diagnostics.Stopwatch]::GetTimestamp()
            Set-Location -LiteralPath $target
            if ($i -ge 0) { $hookTimes[$name].Add([Diagnostics.Stopwatch]::GetElapsedTime($start).TotalMilliseconds) }
            $invoke.LocationChangedAction = $null
        }
    }
} finally {
    $invoke.LocationChangedAction = $null
    $env:JAVA_HOME = $saved.JavaHome
    $env:JDK_HOME = $saved.JdkHome
    $env:Path = $saved.Path
    Set-Location -LiteralPath $startLocation
}

$results = foreach ($name in $names) {
    [ordered]@{
        Language = $name
        Bytes = (Get-Item -LiteralPath $programs[$name]).Length
        NoopMs = Get-Stats $noopTimes[$name]
        EnvMs = Get-Stats $envTimes[$name]
        HookCdMs = Get-Stats $hookTimes[$name]
    }
}
[ordered]@{
    PowerShell = $PSVersionTable.PSVersion.ToString()
    OS = [Environment]::OSVersion.Version.ToString()
    Architecture = [Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
    SamplesPerCase = $Samples
    BaselineCdMs = Get-Stats $baselineTimes
    Implementations = @($results)
} | ConvertTo-Json -Depth 5
