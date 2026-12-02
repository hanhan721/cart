#requires -Version 7.2
# Minimal prototype: inject JAVA_HOME / JDK_HOME / Path when the directory changes.
# Usage from pwsh 7.2+:  . .\activate.ps1
# Intentionally silent on stdout so it can be dot-sourced by probe.ps1.

$ErrorActionPreference = 'Stop'

if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion -lt [version]'7.2.0') {
    throw "jenv probe requires pwsh 7.2+ (current: $($PSVersionTable.PSVersion) / $($PSVersionTable.PSEdition))"
}
if (-not ([System.Management.Automation.LocationChangedEventArgs] -as [type])) {
    throw 'System.Management.Automation.LocationChangedEventArgs is not available'
}

$mapFile = Join-Path $PSScriptRoot 'jenv-map.txt'

# txt -> in-process hashtable. No daemon, no IPC, no separate program.
$Global:jenvMap = @{}
Get-Content -LiteralPath $mapFile | Where-Object { $_ -and -not $_.StartsWith('#') } | ForEach-Object {
    $dir, $jdk = $_ -split '\|', 2
    $key = [IO.Path]::GetFullPath($dir.Trim(), $PSScriptRoot).TrimEnd('\').ToLowerInvariant()
    $jdk = [Environment]::ExpandEnvironmentVariables($jdk.Trim())
    if (-not [IO.Path]::IsPathFullyQualified($jdk)) {
        throw "Set the JDK path for $dir in jenv-map.txt or its referenced environment variable."
    }
    $Global:jenvMap[$key] = $jdk
}

$Global:jenvPrefix     = $null
$Global:jenvPrevAction = $null
$Global:jenvHits       = [System.Collections.Generic.List[string]]::new()

function Global:Resolve-Jenv {
    $p = $PWD.Path
    while ($p) {
        $k = $p.TrimEnd('\').ToLowerInvariant()
        if ($Global:jenvMap.ContainsKey($k)) { return $Global:jenvMap[$k] }
        $parent = Split-Path -Path $p -Parent
        if (-not $parent -or $parent -eq $p) { break }
        $p = $parent
    }
    return $null
}

function Global:Set-JenvForCwd {
    if ($PWD.Provider.Name -ne 'FileSystem') { return }
    $jdk = Resolve-Jenv
    if (-not $jdk) { return }
    $env:JAVA_HOME = $jdk
    $env:JDK_HOME  = $jdk
    $sep = [IO.Path]::PathSeparator
    if ($Global:jenvPrefix) {
        $env:Path = $env:Path.Replace($Global:jenvPrefix + $sep, '')
    }
    $Global:jenvPrefix = Join-Path $jdk 'bin'
    $env:Path = $Global:jenvPrefix + $sep + $env:Path
    $Global:jenvHits.Add($jdk)
}

# Strong-typed delegate assigned to LocationChangedAction.
# Do NOT use Register-ObjectEvent: its action runs in a separate runspace and
# cannot modify this shell's $env:.
$hook = [EventHandler[System.Management.Automation.LocationChangedEventArgs]] {
    param($source, $eventArgs)
    end { Set-JenvForCwd }   # $PWD is already the NEW location here
}

$Global:jenvPrevAction = $ExecutionContext.SessionState.InvokeCommand.LocationChangedAction
$ExecutionContext.SessionState.InvokeCommand.LocationChangedAction =
    if ($Global:jenvPrevAction) { [Delegate]::Combine($Global:jenvPrevAction, $hook) }
    else                        { $hook }

# The event does not fire at shell startup -> initialize once manually.
Set-JenvForCwd

function Global:Disable-Jenv {
    $ExecutionContext.SessionState.InvokeCommand.LocationChangedAction = $Global:jenvPrevAction
    if ($Global:jenvPrefix) {
        $env:Path = $env:Path.Replace($Global:jenvPrefix + [IO.Path]::PathSeparator, '')
    }
    Remove-Item Env:JAVA_HOME -ErrorAction Ignore
    Remove-Item Env:JDK_HOME  -ErrorAction Ignore
}
