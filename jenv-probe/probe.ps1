#requires -Version 7.2
# Automated feasibility check for the LocationChanged-based JAVA_HOME injection prototype.
# Runs in a fresh pwsh process:  pwsh -NoProfile -File .\probe.ps1
$ErrorActionPreference = 'Stop'

$here      = $PSScriptRoot
$legacy    = Join-Path $here 'projects\legacy'
$legacySub = Join-Path $legacy 'src\main'
$modern    = Join-Path $here 'projects\modern'

[IO.Directory]::CreateDirectory($legacySub) | Out-Null
[IO.Directory]::CreateDirectory($modern)    | Out-Null

$report = [ordered]@{}
$report.PSVersion = $PSVersionTable.PSVersion.ToString()
$report.PSEdition = $PSVersionTable.PSEdition

$checks = [System.Collections.Generic.List[object]]::new()
function Assert([string]$name, [bool]$cond, [string]$actual) {
    $checks.Add([pscustomobject]@{ Name = $name; Pass = $cond; Actual = $actual })
}

# ---- clean start ----------------------------------------------------------
Set-Location -LiteralPath $here
Assert 'clean start: JAVA_HOME unset' ($null -eq $env:JAVA_HOME) "JAVA_HOME=$env:JAVA_HOME"

# ---- baseline: Set-Location with NO handler -------------------------------
Set-Location -LiteralPath $legacy
$baseline = Measure-Command {
    1..50 | ForEach-Object {
        Set-Location -LiteralPath $modern
        Set-Location -LiteralPath $legacy
    }
}
$report.BaselineMsPerCd = [math]::Round($baseline.TotalMilliseconds / 100, 3)

# ---- simulate a pre-existing handler (zoxide / oh-my-posh) ---------------
$Global:jenvSentinel = 0
$sentinel = [EventHandler[System.Management.Automation.LocationChangedEventArgs]] {
    param($s, $e)
    end { $Global:jenvSentinel++ }
}
$ExecutionContext.SessionState.InvokeCommand.LocationChangedAction = $sentinel

$report.JavaHomeBeforeActivation = $env:JAVA_HOME

# ---- activate the prototype ----------------------------------------------
. (Join-Path $here 'activate.ps1')

$key17 = [IO.Path]::GetFullPath($legacy).TrimEnd('\').ToLowerInvariant()
$key21 = [IO.Path]::GetFullPath($modern).TrimEnd('\').ToLowerInvariant()
$jdk17 = $Global:jenvMap[$key17]
$jdk21 = $Global:jenvMap[$key21]
$report.MappingsLoaded = $Global:jenvMap.Count
$report.Jdk17 = $jdk17
$report.Jdk21 = $jdk21

# The event does NOT fire at registration time; manual init must have done it.
Assert 'manual init injects startup dir JDK' ($env:JAVA_HOME -eq $jdk17) "JAVA_HOME=$env:JAVA_HOME"

# ---- core behaviour -------------------------------------------------------
Set-Location -LiteralPath $legacySub
$report.DollarQuestionAfterCd = $?
Assert 'child dir inherits via parent lookup' ($env:JAVA_HOME -eq $jdk17) "JAVA_HOME=$env:JAVA_HOME"

Set-Location -LiteralPath $modern
Assert 'switch to modern -> JDK21' ($env:JAVA_HOME -eq $jdk21) "JAVA_HOME=$env:JAVA_HOME"
Assert 'JDK_HOME mirrors JAVA_HOME' ($env:JDK_HOME -eq $jdk21) "JDK_HOME=$env:JDK_HOME"
$firstPath = $env:Path.Split([IO.Path]::PathSeparator)[0]
Assert 'PATH starts with JDK21 bin' ($firstPath -eq (Join-Path $jdk21 'bin')) "first=$firstPath"
Assert 'pre-existing handler preserved' ($Global:jenvSentinel -ge 2) "sentinel=$Global:jenvSentinel"
Assert 'event actually fired' ($Global:jenvHits.Count -gt 0) "hits=$($Global:jenvHits.Count)"

# ---- idempotent PATH after repeated switches -----------------------------
1..10 | ForEach-Object {
    Set-Location -LiteralPath $legacy
    Set-Location -LiteralPath $modern
}
$prefix = (Join-Path $jdk21 'bin') + [IO.Path]::PathSeparator
$occurrences = ([regex]::Matches($env:Path, [regex]::Escape($prefix))).Count
Assert 'PATH prefix idempotent (no growth)' ($occurrences -eq 1) "occurrences=$occurrences"

# ---- real java.exe from injected JAVA_HOME --------------------------------
$javaExe = Join-Path $env:JAVA_HOME 'bin\java.exe'
Assert 'java.exe exists at JAVA_HOME' (Test-Path -LiteralPath $javaExe) $javaExe
$ver = (& $javaExe -version 2>&1 | Out-String).Trim()
$report.JavaVersionFirstLine = ($ver -split "`r?`n")[0]
Assert 'java -version matches mapped JDK' ($ver -match 'version "21') (($ver -split "`r?`n")[0])
$report.GetCommandJavaSource = (Get-Command java -ErrorAction SilentlyContinue).Source

# ---- timing with hook enabled --------------------------------------------
Set-Location -LiteralPath $legacy
$t = Measure-Command {
    1..50 | ForEach-Object {
        Set-Location -LiteralPath $modern
        Set-Location -LiteralPath $legacy
    }
}
$report.WithHookMsPerCd = [math]::Round($t.TotalMilliseconds / 100, 3)
$report.OverheadMsPerCd = [math]::Round($report.WithHookMsPerCd - $report.BaselineMsPerCd, 3)

$samples = @()
foreach ($i in 1..100) {
    $samples += (Measure-Command { Set-Location -LiteralPath $modern }).TotalMilliseconds
    $samples += (Measure-Command { Set-Location -LiteralPath $legacy }).TotalMilliseconds
}
$sorted = @($samples | Sort-Object)
$report.SampleCount = $sorted.Count
$report.P50ms = [math]::Round($sorted[99], 3)
$report.P95ms = [math]::Round($sorted[189], 3)
$report.MaxMs = [math]::Round($sorted[-1], 3)

# ---- summary --------------------------------------------------------------
$report.Checks   = @($checks)
$report.Failed   = @($checks | Where-Object { -not $_.Pass } | Select-Object -ExpandProperty Name)
$report.AllPassed = ($report.Failed.Count -eq 0)

$report | ConvertTo-Json -Depth 5
