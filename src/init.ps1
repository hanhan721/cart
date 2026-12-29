if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion -lt [version]'7.2') {
    throw ([Text.Encoding]::UTF8.GetString([byte[]](CART_INIT_HOST_ERROR)))
}

& {
    $payload = [Text.Encoding]::UTF8.GetString([Convert]::FromHexString('CART_INIT_PAYLOAD')) |
        ConvertFrom-Json -AsHashtable
    $pipeName = if ($payload.daemon) {
        $languageFile = Join-Path (Split-Path -LiteralPath $payload.exe) 'setup/cart-language'
        $language = Get-Content -LiteralPath $languageFile -Raw -Encoding utf8 -ErrorAction Ignore
        if ($language -and $language.Trim() -ceq 'zh-CN') {
            $payload.chinese = $true
            $payload.messages = $payload.zhMessages
        }
        $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
        try {
            $session = [Diagnostics.Process]::GetCurrentProcess()
            try { "cart-v2-$($identity.User.Value)-$($session.SessionId)" }
            finally { $session.Dispose() }
        } finally { $identity.Dispose() }
    }
    if (Get-Variable -Name CartJavaSession -Scope Global -ErrorAction Ignore) {
        if (-not $global:CartJavaSession.ContainsKey('ActiveEnv')) {
            throw $payload.messages.reopen
        }
        $global:CartJavaSession.Exe = $payload.exe
        $global:CartJavaSession.PipeName = $pipeName
        $global:CartJavaSession.Installed = $payload.installed
        $global:CartJavaSession.Messages = $payload.messages
        $global:CartJavaSession.Chinese = $payload.chinese
        $global:CartJavaSession.Configs.Clear()
        Update-CartEnvironment -StartDaemon
        return
    }

    $global:CartJavaSession = @{
        Exe = $payload.exe
        PipeName = $pipeName
        Installed = $payload.installed
        Messages = $payload.messages
        Chinese = $payload.chinese
        # A cold pipe write can itself take more than 20 ms on a busy CPU.
        # Share one deadline across all cache misses in a directory change.
        DirectoryTimeoutMs = 100
        Configs = @{}
        OriginalEnv = @{}
        ActiveEnv = @{}
        ActivePathKey = ''
        AddedPaths = [string[]]@()
        PathWasUnset = $false
    }

    function global:Invoke-CartData([string[]]$Arguments) {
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
        $options = [IO.Pipes.PipeOptions]::Asynchronous
        $pipe = [IO.Pipes.NamedPipeClientStream]::new('.', $state.PipeName, [IO.Pipes.PipeDirection]::InOut, $options)
        try {
            $Token.ThrowIfCancellationRequested()
            try { $pipe.Connect(0) }
            catch [TimeoutException] {
                if (-not $StartDaemon) { throw $messages.unavailable }
                Start-CartDaemonProcess $state.Exe
                [void]$pipe.ConnectAsync(500, $Token).GetAwaiter().GetResult()
            }
            # CurrentUserOnly compares the token's default owner, which can be Administrators.
            $security = [IO.Pipes.PipesAclExtensions]::GetAccessControl($pipe)
            $owner = $security.GetOwner([Security.Principal.SecurityIdentifier])
            $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
            try {
                if ($owner -ne $identity.User) { throw $messages.pipeOwner }
            } finally { $identity.Dispose() }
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
            # The cancellable reads completed. A timer firing now must not discard the reply.
            $data = ConvertFrom-Json -AsHashtable -InputObject ([Text.Encoding]::UTF8.GetString($response, 4, $size)) -ErrorAction Stop
            if ($data -isnot [Collections.IDictionary] -or $data.ok -isnot [bool]) { throw $messages.response }
            if (-not $data.ok) { throw ($messages.daemonError -f $data.error) }
            if ($data.value -isnot [Collections.IDictionary]) { throw $messages.result }
            if ($Operation -eq 'project') {
                if ($data.value.tools -isnot [Collections.IDictionary]) { throw $messages.project }
                foreach ($version in $data.value.tools.get_Values()) {
                    if ($null -ne $version -and ($version -isnot [string] -or $version -notmatch '^\d+(\.\d+){0,3}$')) {
                        throw $messages.project
                    }
                }
            } else {
                foreach ($versions in $data.value.get_Values()) {
                    if ($versions -isnot [Collections.IDictionary]) { throw $messages.inventory }
                    foreach ($entry in $versions.get_Values()) {
                        if ($entry -isnot [Collections.IDictionary] -or
                            $entry.home -isnot [string] -or -not [IO.Path]::IsPathFullyQualified($entry.home) -or
                            $entry.exe -isnot [string] -or -not [IO.Path]::IsPathFullyQualified($entry.exe) -or
                            $entry.home_env -isnot [array]) {
                            throw $messages.inventory
                        }
                        foreach ($name in $entry.home_env) {
                            if ($name -isnot [string] -or -not $name -or $name -eq 'PATH' -or $name.Contains('=')) {
                                throw $messages.inventory
                            }
                        }
                    }
                }
            }
            return $data.value
        } finally {
            $pipe.Dispose()
        }
    }

    function global:Set-CartEnvironment([string[]]$Paths = @(), [hashtable]$Variables = @{}, [switch]$Reapply) {
        $state = $global:CartJavaSession
        $pathKey = $Paths -join [char]0
        if ($Reapply -or $state.ActivePathKey -cne $pathKey) {
            $entries = [Collections.Generic.List[string]]::new()
            if ($null -ne $env:Path) {
                $entries.AddRange($env:Path.Split([IO.Path]::PathSeparator))
            }
            foreach ($owned in $state.AddedPaths) {
                # Remove one occurrence, preserving paths already present before activation.
                [void]$entries.Remove($owned)
            }
            $pathWasUnset = $null -eq $env:Path -or
                ($state.AddedPaths.Count -gt 0 -and $state.PathWasUnset -and $entries.Count -eq 0)
            $state.AddedPaths = [string[]]@()
            $existingPrefix = $entries.Count -ge $Paths.Count
            for ($i = 0; $existingPrefix -and $i -lt $Paths.Count; $i++) {
                $existingPrefix = $entries[$i] -eq $Paths[$i]
            }
            if (-not $existingPrefix) {
                $entries.InsertRange(0, $Paths)
                $state.AddedPaths = $Paths
            }
            $state.ActivePathKey = $pathKey
            $state.PathWasUnset = $pathWasUnset
            $env:Path = if ($entries.Count -gt 0 -or -not $pathWasUnset) {
                $entries -join [IO.Path]::PathSeparator
            }
        }
        foreach ($name in @($state.OriginalEnv.get_Keys())) {
            if (-not $Variables.ContainsKey($name)) {
                # PowerShell otherwise binds a missing value to the empty string.
                [Environment]::SetEnvironmentVariable($name, ($state.OriginalEnv[$name] ?? [NullString]::Value))
                $state.OriginalEnv.Remove($name)
            }
        }
        foreach ($name in $Variables.get_Keys()) {
            if (-not $state.OriginalEnv.ContainsKey($name)) {
                $state.OriginalEnv[$name] = [Environment]::GetEnvironmentVariable($name)
            }
            if ($Reapply -or $state.ActiveEnv[$name] -cne $Variables[$name]) {
                [Environment]::SetEnvironmentVariable($name, $Variables[$name])
            }
        }
        $state.ActiveEnv = $Variables
    }

    function global:Update-CartEnvironment {
        param([switch]$StartDaemon, [switch]$Refresh, [string]$UpdatedProject, [switch]$Report)
        $state = $global:CartJavaSession
        $budget = $null
        try {
            if ($state.PipeName -and $StartDaemon) {
                $budget = [Threading.CancellationTokenSource]::new(500)
                if (-not $UpdatedProject) {
                    $state.Installed = Invoke-CartDaemonRequest inventory $env:CART_INSTALL_ROOT $budget.Token -StartDaemon -Force:$Refresh
                }
            } elseif ($Refresh) {
                $state.Installed = Invoke-CartData @('--inventory')
            }
            $selected = @{}
            if ($PWD.Provider.Name -eq 'FileSystem') {
                $directory = [IO.DirectoryInfo]::new($PWD.ProviderPath)
                while ($null -ne $directory) {
                    $file = [IO.FileInfo]::new([IO.Path]::Combine($directory.FullName, 'cart.toml'))
                    if ($file.Exists) {
                        $entry = $state.Configs[$file.FullName]
                        if ($null -eq $entry -or $entry.Modified -ne $file.LastWriteTimeUtc) {
                            $modified = $file.LastWriteTimeUtc
                            $config = if ($state.PipeName) {
                                if (-not $budget) { $budget = [Threading.CancellationTokenSource]::new($state.DirectoryTimeoutMs) }
                                if ($file.FullName -eq $UpdatedProject) {
                                    Invoke-CartDaemonRequest project $file.FullName $budget.Token -StartDaemon -Force `
                                        -InvalidateInventory $env:CART_INSTALL_ROOT
                                } else {
                                    Invoke-CartDaemonRequest project $file.FullName $budget.Token -Force:$Refresh
                                }
                            } else {
                                Invoke-CartData @('--read-project', $file.FullName)
                            }
                            $entry = @{ Modified = $modified; Tools = $config.tools }
                            $state.Configs[$file.FullName] = $entry
                        }
                        foreach ($tool in $entry.Tools.get_Keys()) {
                            if (-not $selected.ContainsKey($tool)) {
                                $selected[$tool] = $entry.Tools[$tool]
                            }
                        }
                    } else {
                        $state.Configs.Remove($file.FullName)
                    }
                    $directory = $directory.Parent
                }
            }
            $paths = [Collections.Generic.List[string]]::new()
            $seenPaths = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
            $variables = @{}
            $reloaded = $false
            $names = [string[]]@($selected.get_Keys())
            [Array]::Sort($names, [StringComparer]::Ordinal)
            foreach ($tool in $names) {
                $version = $selected[$tool]
                if ($null -eq $version) {
                    Write-Warning ('cart: ' + ($state.Messages.invalidTool -f $tool)) -WarningAction Continue
                    continue
                }
                $install = if ($state.Installed -and $state.Installed[$tool]) { $state.Installed[$tool][$version] }
                if (-not $install -and $state.PipeName -and -not $reloaded) {
                    if (-not $budget) { $budget = [Threading.CancellationTokenSource]::new($state.DirectoryTimeoutMs) }
                    $state.Installed = Invoke-CartDaemonRequest inventory $env:CART_INSTALL_ROOT $budget.Token
                    $reloaded = $true
                    $install = if ($state.Installed[$tool]) { $state.Installed[$tool][$version] }
                }
                if (-not $install) {
                    Write-Warning ('cart: ' + ($state.Messages.missingTool -f $tool, $version)) -WarningAction Continue
                    continue
                }
                if (-not [IO.File]::Exists($install.exe)) {
                    Write-Warning ('cart: ' + ($state.Messages.missingExe -f $install.exe)) -WarningAction Continue
                    continue
                }
                $bin = [IO.Path]::GetDirectoryName($install.exe)
                if ($seenPaths.Add($bin)) { $paths.Add($bin) }
                foreach ($name in $install.home_env) {
                    if (-not $variables.ContainsKey($name)) { $variables[$name] = $install.home }
                }
            }
            Set-CartEnvironment ($paths.ToArray()) $variables -Reapply:$Report
            if ($Report -and ($paths.Count -or $variables.Count)) {
                Write-Output $state.Messages.installEnvironment
                foreach ($path in $paths) { Write-Output "  PATH: $path" }
                foreach ($name in ($variables.get_Keys() | Sort-Object)) {
                    Write-Output "  $name=$($variables[$name])"
                }
            }
        } catch {
            Set-CartEnvironment
            $message = if ($budget -and $budget.IsCancellationRequested -and
                $_.Exception.GetBaseException() -is [OperationCanceledException]) {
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
            try {
                & $state.Exe refresh
            } finally {
                $refreshExit = $LASTEXITCODE
                $state.Configs.Clear()
                $state.Installed = $null
                Update-CartEnvironment -StartDaemon -Refresh
                $global:LASTEXITCODE = $refreshExit
            }
            return
        }
        $state = $global:CartJavaSession
        $nativeOptions = @()
        if (($MyInvocation.ScriptName -or $MyInvocation.PipelineLength -gt 1) -and
            $args.Count -gt 0 -and $args[0] -cin @('list', 'use', 'unuse', 'install', 'import', 'uninstall', 'doctor')) {
            $nativeOptions += '--no-cart-update-notice'
        }
        if ($args.Count -ge 2 -and $args[0] -ceq 'exec' -and $args[1] -cne '--' -and $MyInvocation.Statement) {
            # PowerShell consumes the first bare -- before binding function arguments.
            # Inspect only its position. Forward the original values without evaluating source.
            $tree = [System.Management.Automation.Language.Parser]::ParseInput(
                $MyInvocation.Statement, [ref]$null, [ref]$null)
            $parts = $tree.EndBlock.Statements[0].PipelineElements[0].CommandElements
            if ($parts.Count -gt 2 -and $parts[2].Extent.Text -ceq '--') {
                $args = @('exec', '--') + $args[1..($args.Count - 1)]
            } elseif ($parts.Count -gt 3 -and $parts[3].Extent.Text -ceq '--' -and
                      $args.Count -ge 3 -and $args[2] -cne '--') {
                $args = @('exec', $args[1], '--') + $args[2..($args.Count - 1)]
            }
        }
        $projectInstall = $args.Count -eq 1 -and $args[0] -ceq 'install'
        if ($projectInstall -and $PWD.Provider.Name -ne 'FileSystem') {
            $global:LASTEXITCODE = 1
            Write-Error $state.Messages.installFilesystem
            return
        }
        if ($projectInstall -or ($args.Count -ge 2 -and ($args[0] -ceq 'install' -or $args[0] -ceq 'import'))) {
            & $state.Exe @nativeOptions @args
            $installExit = $LASTEXITCODE
            if ($installExit -eq 0) {
                Update-CartEnvironment -StartDaemon -Refresh -Report:$projectInstall
                $global:LASTEXITCODE = $installExit
            }
            return
        }
        if ($args.Count -ge 2 -and $args[0] -ceq 'uninstall') {
            & $state.Exe @nativeOptions @args
            $uninstallExit = $LASTEXITCODE
            if ($uninstallExit -eq 0) {
                Update-CartEnvironment -StartDaemon -Refresh
                $global:LASTEXITCODE = $uninstallExit
            }
            return
        }
        if ($args.Count -eq 2 -and $args[0] -ceq 'use') {
            if ($PWD.Provider.Name -ne 'FileSystem') { throw $state.Messages.filesystem }
            $encoded = & $state.Exe --use-tool $args[1]
            if ($LASTEXITCODE -ne 0) { return }
            $result = [Text.Encoding]::UTF8.GetString([Convert]::FromHexString($encoded)) |
                ConvertFrom-Json -AsHashtable
            $state.Installed = $result.installed
            $project = [IO.Path]::Combine($PWD.ProviderPath, 'cart.toml')
            $state.Configs.Remove($project)
            $result.message
            Update-CartEnvironment -StartDaemon -UpdatedProject $project
            return
        }
        if ($args.Count -eq 2 -and $args[0] -ceq 'unuse') {
            if ($PWD.Provider.Name -ne 'FileSystem') { throw $state.Messages.filesystem }
            $encoded = & $state.Exe --unuse-tool $args[1]
            if ($LASTEXITCODE -ne 0) { return }
            $result = [Text.Encoding]::UTF8.GetString([Convert]::FromHexString($encoded)) |
                ConvertFrom-Json -AsHashtable
            $project = [IO.Path]::Combine($PWD.ProviderPath, 'cart.toml')
            $state.Configs.Remove($project)
            $result.message
            Update-CartEnvironment -StartDaemon -UpdatedProject $project
            return
        }
        & $state.Exe @nativeOptions @args
    }

    $hook = [EventHandler[System.Management.Automation.LocationChangedEventArgs]] {
        param($sender, $eventArgs)
        end { Update-CartEnvironment }
    }
    $invoke = $ExecutionContext.SessionState.InvokeCommand
    $invoke.LocationChangedAction = [Delegate]::Combine($invoke.LocationChangedAction, $hook)
    Update-CartEnvironment -StartDaemon
}

CART_INIT_COMPLETION
