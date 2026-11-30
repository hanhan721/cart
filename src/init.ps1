if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion -lt [version]'7.2') {
    throw ([Text.Encoding]::UTF8.GetString([byte[]](CART_INIT_HOST_ERROR)))
}

& {
    $payload = [Text.Encoding]::UTF8.GetString([Convert]::FromHexString('CART_INIT_PAYLOAD')) |
        ConvertFrom-Json -AsHashtable
    $pipeName = if ($payload.daemon) {
        $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
        try {
            $session = [Diagnostics.Process]::GetCurrentProcess()
            try { "cart-v1-$($identity.User.Value)-$($session.SessionId)" }
            finally { $session.Dispose() }
        } finally { $identity.Dispose() }
    }
    if (Get-Variable -Name CartJavaSession -Scope Global -ErrorAction Ignore) {
        $global:CartJavaSession.Exe = $payload.exe
        $global:CartJavaSession.PipeName = $pipeName
        $global:CartJavaSession.Installed = $payload.installed
        $global:CartJavaSession.Messages = $payload.messages
        $global:CartJavaSession.Chinese = $payload.chinese
        $global:CartJavaSession.Configs.Clear()
        Update-CartJavaEnvironment -StartDaemon
        return
    }

    $global:CartJavaSession = @{
        Exe = $payload.exe
        PipeName = $pipeName
        Installed = $payload.installed
        Messages = $payload.messages
        Chinese = $payload.chinese
        Configs = @{}
        OriginalJavaHome = $env:JAVA_HOME
        OriginalJdkHome = $env:JDK_HOME
        ActiveJdk = $null
        AddedBin = $null
        PathWasUnset = $false
    }

    function global:Invoke-CartJavaData([string[]]$Arguments) {
        $start = [Diagnostics.ProcessStartInfo]::new($global:CartJavaSession.Exe)
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.RedirectStandardOutput = $true
        $start.StandardOutputEncoding = [Text.Encoding]::UTF8
        foreach ($argument in $Arguments) { $start.ArgumentList.Add($argument) }
        $process = [Diagnostics.Process]::Start($start)
        try {
            $stdout = $process.StandardOutput.ReadToEnd()
            $process.WaitForExit()
            if (-not $stdout) { throw ($global:CartJavaSession.Messages.noData -f $process.ExitCode) }
            $result = ConvertFrom-Json -InputObject $stdout -AsHashtable -ErrorAction Stop
            if ($process.ExitCode -ne 0) { throw $result.error }
            return $result
        } finally {
            $process.Dispose()
        }
    }

    function global:Read-CartPipeBytes($Pipe, [byte[]]$Bytes, $Token, [int]$Offset, [int]$End) {
        while ($offset -lt $End) {
            $count = $Pipe.ReadAsync($Bytes, $offset, $End - $offset, $Token).GetAwaiter().GetResult()
            if ($count -eq 0) { throw $global:CartJavaSession.Messages.pipeClosed }
            $offset += $count
        }
    }

    function global:Start-CartDaemonProcess([string]$Executable) {
        if ($env:WT_SESSION) {
            # Windows Terminal may terminate the entire tab job when the tab closes.
            $startup = New-CimInstance -ClassName Win32_ProcessStartup -ClientOnly -Property @{
                CreateFlags = [uint32]8 # DETACHED_PROCESS
            } -ErrorAction Stop
            $started = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{
                CommandLine = '"' + $Executable + '" --serve'
                ProcessStartupInformation = $startup
            } -OperationTimeoutSec 1 -ErrorAction Stop
            if ($started.ReturnValue -ne 0) { throw ($global:CartJavaSession.Messages.startFailed -f $started.ReturnValue) }
            return
        }

        $processInfo = [Diagnostics.ProcessStartInfo]::new($Executable)
        $processInfo.UseShellExecute = $false
        $processInfo.CreateNoWindow = $true
        $processInfo.RedirectStandardOutput = $true
        $processInfo.RedirectStandardError = $true
        $processInfo.ArgumentList.Add('--launch')
        $process = [Diagnostics.Process]::Start($processInfo)
        $process.Dispose()
    }

    function global:Invoke-CartDaemonRequest(
        [string]$Operation, [string]$Path,
        [Threading.CancellationToken]$Token, [switch]$StartDaemon, [switch]$Force,
        [string]$InvalidateInventory
    ) {
        $state = $global:CartJavaSession
        $messages = $state.Messages
        if (-not $Path -or -not [IO.Path]::IsPathFullyQualified($Path)) {
            throw $messages.root
        }
        $options = [IO.Pipes.PipeOptions]::Asynchronous -bor [IO.Pipes.PipeOptions]::CurrentUserOnly
        $pipe = [IO.Pipes.NamedPipeClientStream]::new('.', $state.PipeName, [IO.Pipes.PipeDirection]::InOut, $options)
        try {
            $Token.ThrowIfCancellationRequested()
            try { $pipe.Connect(0) }
            catch [TimeoutException] {
                if (-not $StartDaemon) { throw $messages.unavailable }
                Start-CartDaemonProcess $state.Exe
                [void]$pipe.ConnectAsync(500, $Token).GetAwaiter().GetResult()
            }
            $request = @{ op = $Operation; path = $Path; force = [bool]$Force }
            if ($InvalidateInventory) { $request.invalidate_inventory = $InvalidateInventory }
            $json = ConvertTo-Json -Compress -InputObject $request
            $bytes = [Text.Encoding]::UTF8.GetBytes($json)
            if ($bytes.Length -gt 65536) { throw $messages.largeRequest }
            $frame = [byte[]]::new($bytes.Length + 4)
            [Array]::Copy([BitConverter]::GetBytes([uint32]$bytes.Length), $frame, 4)
            [Array]::Copy($bytes, 0, $frame, 4, $bytes.Length)
            [void]$pipe.WriteAsync($frame, 0, $frame.Length, $Token).GetAwaiter().GetResult()
            $response = [byte[]]::new(4096)
            $received = $pipe.ReadAsync($response, 0, $response.Length, $Token).GetAwaiter().GetResult()
            if ($received -lt 4) {
                Read-CartPipeBytes $pipe $response $Token $received 4
                $received = 4
            }
            $size = [BitConverter]::ToUInt32($response, 0)
            if ($size -eq 0 -or $size -gt 65536) { throw $messages.responseSize }
            $end = [int]$size + 4
            if ($received -lt $end) {
                if ($response.Length -lt $end) { [Array]::Resize([ref]$response, $end) }
                Read-CartPipeBytes $pipe $response $Token $received $end
            }
            $Token.ThrowIfCancellationRequested()
            $data = ConvertFrom-Json -AsHashtable -InputObject ([Text.Encoding]::UTF8.GetString($response, 4, $size)) -ErrorAction Stop
            if ($data -isnot [Collections.IDictionary] -or $data.ok -isnot [bool]) { throw $messages.response }
            if (-not $data.ok) { throw ($messages.daemonError -f $data.error) }
            if ($data.value -isnot [Collections.IDictionary]) { throw $messages.result }
            if ($Operation -eq 'project') {
                if (-not $data.value.Contains('java') -or ($null -ne $data.value.java -and
                    ($data.value.java -isnot [string] -or $data.value.java -notmatch '^\d+(\.\d+){0,3}$'))) {
                    throw $messages.project
                }
            } else {
                foreach ($jdk in $data.value.Values) {
                    if ($jdk -isnot [string] -or -not [IO.Path]::IsPathFullyQualified($jdk)) {
                        throw $messages.inventory
                    }
                }
            }
            return $data.value
        } finally {
            $pipe.Dispose()
        }
    }

    function global:Set-CartJavaHome([string]$Jdk) {
        $state = $global:CartJavaSession
        if ([string]$state.ActiveJdk -eq $Jdk) { return }

        if ($state.AddedBin -and $null -ne $env:Path) {
            $entries = [Collections.Generic.List[string]]::new()
            $entries.AddRange($env:Path.Split([IO.Path]::PathSeparator))
            for ($index = 0; $index -lt $entries.Count; $index++) {
                if ($entries[$index] -ceq $state.AddedBin) {
                    $entries.RemoveAt($index)
                    break
                }
            }
            $env:Path = if ($entries.Count -gt 0 -or -not $state.PathWasUnset) {
                $entries -join [IO.Path]::PathSeparator
            }
        }
        $state.AddedBin = $null
        $state.ActiveJdk = $Jdk
        if (-not $Jdk) {
            $env:JAVA_HOME = $state.OriginalJavaHome
            $env:JDK_HOME = $state.OriginalJdkHome
            return
        }

        $bin = [IO.Path]::Combine($Jdk, 'bin')
        $first = ([string]$env:Path).Split([IO.Path]::PathSeparator, 2)[0]
        if ($first -ne $bin) {
            $state.PathWasUnset = $null -eq $env:Path
            $env:Path = if ($null -eq $env:Path) { $bin } else { $bin + [IO.Path]::PathSeparator + $env:Path }
            $state.AddedBin = $bin
        }
        $env:JAVA_HOME = $Jdk
        $env:JDK_HOME = $Jdk
    }

    function global:Update-CartJavaEnvironment {
        param([switch]$StartDaemon, [switch]$Refresh, [string]$UpdatedProject)
        $state = $global:CartJavaSession
        $budget = $null
        try {
            if ($state.PipeName -and $StartDaemon) {
                $budget = [Threading.CancellationTokenSource]::new(500)
                if (-not $UpdatedProject) {
                    $state.Installed = Invoke-CartDaemonRequest inventory $env:CART_INSTALL_ROOT $budget.Token -StartDaemon -Force:$Refresh
                }
            }
            if ($PWD.Provider.Name -eq 'FileSystem') {
                $directory = [IO.DirectoryInfo]::new($PWD.ProviderPath)
                while ($null -ne $directory) {
                    $file = [IO.FileInfo]::new([IO.Path]::Combine($directory.FullName, 'cart.toml'))
                    if ($file.Exists) {
                        $entry = $state.Configs[$file.FullName]
                        if ($null -eq $entry -or $entry.Modified -ne $file.LastWriteTimeUtc) {
                            $modified = $file.LastWriteTimeUtc
                            $config = if ($state.PipeName) {
                                if (-not $budget) { $budget = [Threading.CancellationTokenSource]::new(20) }
                                if ($file.FullName -eq $UpdatedProject) {
                                    Invoke-CartDaemonRequest project $file.FullName $budget.Token -StartDaemon -Force `
                                        -InvalidateInventory $env:CART_INSTALL_ROOT
                                } else {
                                    Invoke-CartDaemonRequest project $file.FullName $budget.Token -Force:$Refresh
                                }
                            } else {
                                Invoke-CartJavaData @('--read-project', $file.FullName)
                            }
                            $entry = @{ Modified = $modified; Java = $config.java }
                            $state.Configs[$file.FullName] = $entry
                        }
                        if ($null -ne $entry.Java) {
                            $jdk = if ($state.Installed) { $state.Installed[$entry.Java] }
                            if (-not $jdk -and $state.PipeName) {
                                if (-not $budget) { $budget = [Threading.CancellationTokenSource]::new(20) }
                                $state.Installed = Invoke-CartDaemonRequest inventory $env:CART_INSTALL_ROOT $budget.Token
                                $jdk = $state.Installed[$entry.Java]
                            }
                            if (-not $jdk) { throw ($state.Messages.missingJdk -f $entry.Java) }
                            Set-CartJavaHome $jdk
                            return
                        }
                    } else {
                        $state.Configs.Remove($file.FullName)
                    }
                    $directory = $directory.Parent
                }
            }
            Set-CartJavaHome
        } catch {
            Set-CartJavaHome
            $message = if ($budget -and $budget.IsCancellationRequested) {
                $state.Messages.timeout
            } elseif ($state.Chinese -and $_.TargetObject -isnot [string]) {
                $state.Messages.operationFailed -f ('0x{0:X8}' -f $_.Exception.HResult)
            } else { $_.Exception.Message }
            Write-Warning "cart: $message" -WarningAction Continue
        } finally {
            if ($budget) { $budget.Dispose() }
        }
    }

    function global:cart {
        if ($args.Count -eq 1 -and $args[0] -eq 'refresh') {
            $state = $global:CartJavaSession
            $state.Configs.Clear()
            if ($state.PipeName) {
                Update-CartJavaEnvironment -StartDaemon -Refresh
            } else {
                $state.Installed = Invoke-CartJavaData @('--inventory')
                Update-CartJavaEnvironment
            }
            return
        }
        if ($args.Count -gt 0 -and $args[0] -eq 'use' -and $PWD.Provider.Name -ne 'FileSystem') {
            throw $global:CartJavaSession.Messages.filesystem
        }
        $state = $global:CartJavaSession
        if ($args.Count -eq 2 -and $args[0] -ceq 'use') {
            $encoded = & $state.Exe --use-java $args[1]
            if ($LASTEXITCODE -ne 0) { return }
            $result = [Text.Encoding]::UTF8.GetString([Convert]::FromHexString($encoded)) |
                ConvertFrom-Json -AsHashtable
            $state.Installed = $result.installed
            $project = [IO.Path]::Combine($PWD.ProviderPath, 'cart.toml')
            $state.Configs.Remove($project)
            $result.message
            Update-CartJavaEnvironment -StartDaemon -UpdatedProject $project
            return
        }
        & $state.Exe @args
    }

    $hook = [EventHandler[System.Management.Automation.LocationChangedEventArgs]] {
        param($sender, $eventArgs)
        end { Update-CartJavaEnvironment }
    }
    $invoke = $ExecutionContext.SessionState.InvokeCommand
    $invoke.LocationChangedAction = [Delegate]::Combine($invoke.LocationChangedAction, $hook)
    Update-CartJavaEnvironment -StartDaemon
}
