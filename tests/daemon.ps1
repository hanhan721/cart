#requires -Version 7.2
param(
    [Parameter(Mandatory)][string]$Cart,
    [Parameter(Mandatory)][string]$InstallRoot,
    [long]$AffinityMask,
    [string]$ChildProject,
    [string]$ColdFirstProject,
    [string]$Loader,
    [switch]$Measure
)

$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Cart).Path
$env:CART_INSTALL_ROOT = (Resolve-Path -LiteralPath $InstallRoot).Path
if ($AffinityMask) { [Diagnostics.Process]::GetCurrentProcess().ProcessorAffinity = [IntPtr]$AffinityMask }

function Assert-Java([string]$Expected, [switch]$PathOnly) {
    $java = (Get-Command java.exe -CommandType Application -TotalCount 1).Source
    if ((Split-Path -Leaf $env:JAVA_HOME) -ne $Expected -or
        $env:JAVA_HOME -ne $env:JDK_HOME -or $java -ne (Join-Path $env:JAVA_HOME 'bin/java.exe')) {
        throw "Expected Java $Expected in $PWD at line $($MyInvocation.ScriptLineNumber), got JAVA_HOME=$env:JAVA_HOME, java=$java"
    }
    if ($PathOnly) { return }
    $version = & $java -version 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0 -or $version -notmatch ('version "' + [regex]::Escape($Expected) + '"')) {
        throw "Unexpected JDK version: $version"
    }
}

if ($ColdFirstProject) {
    $neutral = Split-Path -Parent $ColdFirstProject
    Set-Location -LiteralPath $neutral
    Remove-Item -LiteralPath Env:JAVA_HOME, Env:JDK_HOME -ErrorAction Ignore
    $originalPath = $env:Path
    . $Loader
    # Exercise both cache misses before starting a JVM or warming up the shell.
    $warnings = @(Set-Location -LiteralPath $ColdFirstProject 3>&1)
    Assert-Java '21.0.1' -PathOnly
    $warnings += @(Set-Location -LiteralPath $ChildProject 3>&1)
    Assert-Java '21.0.2'
    $warnings += @(Set-Location -LiteralPath $neutral 3>&1)
    if ($warnings.Count -or $null -ne $env:JAVA_HOME -or $null -ne $env:JDK_HOME -or $env:Path -cne $originalPath) {
        throw "Cold project switching or environment restoration failed: $warnings"
    }
    return
}

if ($ChildProject) {
    Set-Location -LiteralPath $ChildProject
    $env:JAVA_HOME = 'child-original-java'
    $env:JDK_HOME = 'child-original-jdk'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    if ($Loader) {
        . $Loader
    } else {
        Invoke-Expression (& $exe init pwsh | Out-String)
    }
    $timer.Stop()
    Assert-Java '21.0.2'
    $timer.Elapsed.TotalMilliseconds
    return
}

$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
try {
    $userSid = $identity.User.Value
    $pipeName = "cart-v2-$userSid-$((Get-Process -Id $PID).SessionId)"
} finally { $identity.Dispose() }

function Connect-Probe {
    $pipe = [IO.Pipes.NamedPipeClientStream]::new('.', $pipeName, [IO.Pipes.PipeDirection]::InOut)
    try { $pipe.Connect(0); return $pipe }
    catch [TimeoutException] { $pipe.Dispose(); return $null }
}

function Find-TestDaemon {
    Get-Process -Name ([IO.Path]::GetFileNameWithoutExtension($exe)) -ErrorAction Ignore |
        Where-Object { $_.Path -eq $exe }
}

function Stop-TestDaemon {
    foreach ($process in @(Find-TestDaemon)) {
        $process.Kill()
        if (-not $process.WaitForExit(2500)) { throw 'Test daemon did not exit' }
    }
}

function Start-TestServer([string]$Behavior) {
    Start-Job -ArgumentList $pipeName, $userSid, $Behavior -ScriptBlock {
        param($Name, $UserSid, $Behavior)
        $sid = [Security.Principal.SecurityIdentifier]::new($UserSid)
        $security = [IO.Pipes.PipeSecurity]::new()
        $security.SetOwner($sid)
        $security.SetAccessRule([IO.Pipes.PipeAccessRule]::new($sid, 'FullControl', 'Allow'))
        $server = [IO.Pipes.NamedPipeServerStreamAcl]::Create(
            $Name, 'InOut', 1, 'Byte', 'Asynchronous', 0, 0, $security)
        $deadline = [Threading.CancellationTokenSource]::new(4000)
        try {
            'ready'
            $server.WaitForConnectionAsync($deadline.Token).GetAwaiter().GetResult()
            $header = [byte[]]::new(4)
            $offset = 0
            while ($offset -lt $header.Length) {
                $count = $server.ReadAsync($header, $offset, $header.Length - $offset, $deadline.Token).GetAwaiter().GetResult()
                if ($count -eq 0) { return }
                $offset += $count
            }
            $body = [byte[]]::new([BitConverter]::ToUInt32($header, 0))
            $offset = 0
            while ($offset -lt $body.Length) {
                $count = $server.ReadAsync($body, $offset, $body.Length - $offset, $deadline.Token).GetAwaiter().GetResult()
                if ($count -eq 0) { return }
                $offset += $count
            }
            if ($Behavior -eq 'delayed') {
                $reply = [Text.Encoding]::UTF8.GetBytes('{"ok":true,"value":{"tools":{"java":"21.0.2"}}}')
                $bytes = [BitConverter]::GetBytes($reply.Length) + $reply
                Start-Sleep -Milliseconds 35
                $server.Write($bytes, 0, $bytes.Length)
            } elseif ($Behavior -eq 'malformed') {
                $bytes = [byte[]]@(0, 0, 0, 0)
                $server.Write($bytes, 0, $bytes.Length)
            }
            Start-Sleep -Milliseconds 350
        } finally {
            $deadline.Dispose()
            $server.Dispose()
        }
    }
}

function Assert-Fallback($Destination, [string]$ExpectedWarning) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $warnings = @(Set-Location -LiteralPath $Destination 3>&1)
    $timer.Stop()
    if ($PWD.Path -ne $Destination -or $env:JAVA_HOME -ne 'original-java' -or
        $env:JDK_HOME -ne 'original-jdk' -or $env:Path -cne $originalPath -or
        ($warnings -join ' ') -notmatch $ExpectedWarning) {
        throw "Expected fallback with '$ExpectedWarning'; pwd=$PWD; JAVA_HOME=$env:JAVA_HOME; JDK_HOME=$env:JDK_HOME; pathRestored=$($env:Path -ceq $originalPath); warnings=$warnings"
    }
    return [math]::Round($timer.Elapsed.TotalMilliseconds, 3)
}

function Write-Project($Path, $Version, $Tick) {
    $file = Join-Path $Path 'cart.toml'
    $text = "[tools]`njava = { distribution = `"openjdk`", version = `"$Version`" }`n"
    [IO.File]::WriteAllText($file, $text)
    [IO.File]::SetLastWriteTimeUtc($file, [datetime]'2026-01-01' + [timespan]::FromSeconds($Tick))
}

function Get-Stats($Durations) {
    $sorted = @($Durations | Sort-Object)
    return [ordered]@{
        Samples = $sorted.Count
        P50Ms = [math]::Round($sorted[[int][math]::Ceiling($sorted.Count * 0.50) - 1], 3)
        P95Ms = [math]::Round($sorted[[int][math]::Ceiling($sorted.Count * 0.95) - 1], 3)
    }
}

$existing = Connect-Probe
if ($existing) { $existing.Dispose(); throw 'Run the daemon test with no cart daemon active in this Windows session' }
$work = Join-Path (Split-Path -Parent $exe) ("daemon-test-" + [guid]::NewGuid())
$first = Join-Path $work 'first'
$second = Join-Path $work 'second'
$uncached = Join-Path $work 'uncached'
foreach ($dir in @($first, $second, $uncached)) { [void][IO.Directory]::CreateDirectory($dir) }
Write-Project $first '21.0.1' 1
Write-Project $second '21.0.2' 2
Write-Project $uncached '21.0.2' 3
$loaderFile = Join-Path $work 'activate.ps1'
& $exe init pwsh --daemon | Set-Content -LiteralPath $loaderFile -Encoding utf8
if ($LASTEXITCODE -ne 0) { throw 'Could not generate cart loader' }
Set-Location -LiteralPath $first
$env:JAVA_HOME = 'original-java'
$env:JDK_HOME = 'original-jdk'
$originalPath = $env:Path

try {
    $firstActivation = pwsh -NoProfile -File $PSCommandPath -Cart $exe -InstallRoot $env:CART_INSTALL_ROOT -ChildProject $second -Loader $loaderFile
    if ($LASTEXITCODE -ne 0) { throw "The first terminal could not start the daemon: $firstActivation" }
    $startedByChild = @(Find-TestDaemon)
    if ($startedByChild.Count -ne 1) { throw 'The daemon did not survive its launching terminal' }
    . $loaderFile
    Assert-Java '21.0.1'
    $initial = @(Find-TestDaemon)
    if ($initial.Count -ne 1 -or $initial[0].Id -ne $startedByChild[0].Id) {
        throw 'The next terminal did not reuse the surviving daemon'
    }
    $childTime = pwsh -NoProfile -File $PSCommandPath -Cart $exe -InstallRoot $env:CART_INSTALL_ROOT -ChildProject $second -Loader $loaderFile
    $after = @(Find-TestDaemon)
    if ($LASTEXITCODE -ne 0 -or $after.Count -ne 1 -or $after[0].Id -ne $initial[0].Id) {
        throw 'Another terminal did not reuse the same daemon'
    }
    Assert-Java '21.0.1'
    Set-Location -LiteralPath $second; Assert-Java '21.0.2'
    Write-Project $second '21.0.1' 2
    cart refresh
    Assert-Java '21.0.1'
    Write-Project $second '21.0.2' 4
    Set-Location -LiteralPath $first
    Set-Location -LiteralPath $second; Assert-Java '21.0.2'

    if ($Measure) {
        $newShells = @{
            daemon = [Collections.Generic.List[double]]::new()
            legacy = [Collections.Generic.List[double]]::new()
        }
        foreach ($index in 1..20) {
            $kinds = if ($index % 2) { 'daemon', 'legacy' } else { 'legacy', 'daemon' }
            foreach ($kind in $kinds) {
                $child = @('-NoProfile', '-File', $PSCommandPath, '-Cart', $exe,
                    '-InstallRoot', $env:CART_INSTALL_ROOT, '-ChildProject', $second)
                if ($kind -eq 'daemon') { $child += @('-Loader', $loaderFile) }
                $time = & pwsh @child
                if ($LASTEXITCODE -ne 0) { throw "Activation benchmark failed: $kind" }
                $newShells[$kind].Add([double]$time)
            }
        }
        $scenarios = [ordered]@{}
        $failureCount = 0
        $timeoutCount = 0
        foreach ($case in 'warm', 'first-discovery', 'changed') {
            $durations = foreach ($index in 1..80) {
                Set-Location -LiteralPath $first
                $expected = '21.0.2'
                $destination = $second
                if ($case -eq 'first-discovery') {
                    $destination = Join-Path $work ("new-$index")
                    [void][IO.Directory]::CreateDirectory($destination)
                    Write-Project $destination $expected (100 + $index)
                } elseif ($case -eq 'changed') {
                    $expected = if ($index % 2 -eq 0) { '21.0.2' } else { '21.0.1' }
                    Write-Project $second $expected (200 + $index)
                }
                $start = [Diagnostics.Stopwatch]::GetTimestamp()
                $warnings = @(Set-Location -LiteralPath $destination 3>&1)
                [Diagnostics.Stopwatch]::GetElapsedTime($start).TotalMilliseconds
                if (($warnings -join ' ') -match 'daemon request timed out') { $timeoutCount++ }
                if ((Split-Path -Leaf $env:JAVA_HOME) -ne $expected) { $failureCount++ }
            }
            $scenarios[$case] = Get-Stats $durations
        }
        $initial[0].Refresh()
        [ordered]@{
            AffinityMask = $AffinityMask
            ActivationWithDaemon = Get-Stats $newShells.daemon
            ActivationLegacy = Get-Stats $newShells.legacy
            Cd = $scenarios
            UnappliedCd = $failureCount
            TimedOutCd = $timeoutCount
            TotalCdSamples = 240
            PrivateMiB = [math]::Round($initial[0].PrivateMemorySize64 / 1MB, 2)
            WorkingSetMiB = [math]::Round($initial[0].WorkingSet64 / 1MB, 2)
        } | ConvertTo-Json -Depth 5
        if ($scenarios.warm.P95Ms -ge 20) { throw 'Warm cd P95 exceeded 20 ms' }
        return
    }

    Stop-TestDaemon
    pwsh -NoProfile -File $PSCommandPath -Cart $exe -InstallRoot $env:CART_INSTALL_ROOT `
        -Loader $loaderFile -ColdFirstProject $first -ChildProject $second
    if ($LASTEXITCODE -ne 0) { throw 'Cold daemon project switching failed' }
    Stop-TestDaemon
    $offline = Assert-Fallback $uncached 'daemon is unavailable'
    $faults = foreach ($behavior in 'stall', 'malformed', 'delayed') {
        Set-Location -LiteralPath $first
        Assert-Java '21.0.1'
        $job = Start-TestServer $behavior
        try {
            $ready = $false
            foreach ($index in 1..60) {
                if (@(Receive-Job $job -Keep) -contains 'ready') { $ready = $true; break }
                Start-Sleep -Milliseconds 50
            }
            if (-not $ready) { throw 'Fault provider did not start' }
            if ($behavior -eq 'delayed') {
                $warnings = @(Set-Location -LiteralPath $uncached 3>&1)
                if ($warnings.Count) { throw "Delayed project reply failed: $warnings" }
                Assert-Java '21.0.2'
            } elseif ($behavior -eq 'malformed') {
                $budget = [Threading.CancellationTokenSource]::new(500)
                try {
                    try {
                        $null = Invoke-CartDaemonRequest project (Join-Path $uncached 'cart.toml') $budget.Token
                        throw 'A malformed daemon response was accepted'
                    } catch {
                        if ($_.Exception.Message -notmatch 'Invalid cart daemon response size') { throw }
                    }
                } finally { $budget.Dispose() }
                $null
            } else {
                Assert-Fallback $uncached 'daemon request timed out'
            }
        } finally {
            $null = Wait-Job $job -Timeout 5
            Remove-Job $job -Force
        }
    }
    $null = Set-Location -LiteralPath $uncached 3>&1
    cart refresh
    Assert-Java '21.0.2'
    if (@(Find-TestDaemon).Count -ne 1) { throw 'cart refresh did not restart the daemon' }

    $customRoot = Join-Path $work 'custom-tools'
    $java = Join-Path $customRoot 'java\21.0.2\bin\java.exe'
    $keys = Join-Path $customRoot 'keys\1.0\bin\keys.exe'
    $alternate = Join-Path $customRoot 'keys\1.0\other\keys.exe'
    foreach ($file in $java, $keys, $alternate) {
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent $file))
        Copy-Item -LiteralPath $exe -Destination $file
    }
    $nested = Join-Path $uncached 'nested'
    [void][IO.Directory]::CreateDirectory($nested)
    Set-Content -LiteralPath (Join-Path $nested 'cart.toml') -Value '[tools]', 'keys = { version = "1.0" }'
    $rules = Join-Path $customRoot 'tools.toml'
    Set-Content -LiteralPath $rules -Value '[tools.keys]', "exe = 'bin\keys.exe'"
    $env:CART_INSTALL_ROOT = $customRoot
    cart refresh
    Set-Location -LiteralPath $nested
    if ((Get-Command java.exe).Source -ne $java -or (Get-Command keys.exe).Source -ne $keys) {
        throw 'Daemon activation did not combine inherited Java with the custom tool'
    }
    Set-Content -LiteralPath $rules -Value '[tools.keys]', "exe = 'other\keys.exe'"
    cart refresh
    if ((Get-Command keys.exe).Source -ne $alternate) { throw 'Daemon refresh did not reload rules' }
    Set-Location -LiteralPath $work
    if ($env:Path -cne $originalPath -or $env:JAVA_HOME -ne 'original-java' -or $env:JDK_HOME -ne 'original-jdk') {
        throw 'Daemon activation did not restore the original environment'
    }
    [ordered]@{ Verified = $true; OfflineMs = $offline; StallMs = $faults[0]; MalformedResponseRejected = $true; MultiToolRefresh = $true } |
        ConvertTo-Json -Compress
} finally {
    Stop-TestDaemon
}
