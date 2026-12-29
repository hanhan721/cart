Register-ArgumentCompleter -Native -CommandName cart, cart.exe -ScriptBlock {
    param($wordToComplete, $commandAst, $cursorPosition)

    $tokens = $commandAst.CommandElements
    $before = @(for ($i = 1; $i -lt $tokens.Count; $i++) {
        $token = $tokens[$i]
        if ($token.Extent.EndOffset -ge $cursorPosition) { break }
        if ($token -is [System.Management.Automation.Language.StringConstantExpressionAst]) {
            $token.Value
        } else {
            $token.Extent.Text
        }
    })
    if ('--%' -cin $before) { return }

    $prefix = $wordToComplete.Trim('"', "'")
    $candidates = @()
    $target = $null
    if (!$before.Count) {
        $candidates = @('list', 'install', 'import', 'uninstall', 'use', 'unuse', 'doctor', 'init',
            'refresh', 'exec', 'version', 'update', 'open', '--help', '-h', '--version', '-V')
    } else {
        $official = @('java', 'go', 'node', 'python', 'maven', 'gradle', 'pnpm', 'bun')
        $command = $before[0]
        $arguments = @($before | Select-Object -Skip 1)
        $operands = @($arguments.Where({ !$_.StartsWith('-') }))
        switch -CaseSensitive ($command) {
            'list' {
                if ($operands.Count -gt 1 -or '--remote' -cin $arguments) { return }
                if (!$operands.Count) {
                    $target = if ($prefix.Contains('@') -and !$arguments.Count) { 'catalog' } else { 'name' }
                }
                if ('--plain' -cnotin $arguments -and (!$operands.Count -or !$operands[0].Contains('@'))) {
                    $candidates = @('-g', '--details')
                    if ('-g' -cnotin $arguments -and '--details' -cnotin $arguments) {
                        $candidates += '--plain'
                    }
                }
                if ($arguments.Count -eq 1 -and $operands.Count) {
                    $name, $series = $operands[0] -split '@', 2
                    if ($name -in $official -and ($null -eq $series -or
                        ($series -match '^\d+(\.\d+){0,3}$' -and ($name -ne 'java' -or $series -notmatch '\.')))) {
                        $candidates += '--remote'
                    }
                }
            }
            'install' {
                if (!$arguments.Count) { $target = 'catalog' }
                elseif (!$arguments[0].StartsWith('-')) { $candidates = @('--exact', '--reinstall') }
            }
            'import' {
                # Leave the ZIP path and digest to PowerShell's standard completion.
                if (!$arguments.Count) { $target = 'catalog' }
                elseif ($arguments.Count -eq 2 -or ($arguments.Count -gt 2 -and $arguments[-1] -cnotin @('--sha256', '--sha512'))) {
                    $candidates = @('--reinstall')
                    if ('--sha256' -cnotin $arguments -and '--sha512' -cnotin $arguments) {
                        $candidates += @('--sha256', '--sha512')
                    }
                }
            }
            { $_ -cin 'uninstall', 'use', 'unuse' } {
                if ($operands.Count -gt 1) { return }
                if (!$operands.Count) { $target = if ($command -ceq 'unuse') { 'name' } else { 'installed' } }
                if ($command -ceq 'uninstall') {
                    $candidates = @('--yes')
                } else {
                    $candidates = @('-g')
                    if ($command -ceq 'use' -and '-g' -cin $arguments) { $candidates += '--allow-env-overwrite' }
                }
            }
            'doctor' { if (!$arguments.Count) { $target = 'installed' } }
            'exec' {
                $separator = $tokens | Select-Object -Skip 2 | Where-Object {
                    $_.Extent.Text -ceq '--' -or ($_ -is [System.Management.Automation.Language.StringConstantExpressionAst] -and $_.Value -ceq '--')
                } | Select-Object -First 1
                if ($separator -and $separator.Extent.StartOffset -le $cursorPosition) { return }
                if (!$separator -and $arguments.Count -le 1) { $candidates = @('--') }
                if (!$arguments.Count) { $target = 'installed' }
            }
            'init' {
                if (!$arguments.Count) { $candidates = @('pwsh') }
                elseif ($arguments.Count -eq 1 -and $arguments[0] -ceq 'pwsh') { $candidates = @('--daemon') }
            }
            'update' { if (!$arguments.Count) { $candidates = @('--check') } }
            'open' { if (!$arguments.Count) { $candidates = @('terminal') } }
        }
        $candidates = @($candidates.Where({ $_ -cnotin $arguments }))
    }

    if ($target -and !$prefix.StartsWith('-')) {
        $name, $series = $prefix.ToLowerInvariant() -split '@', 2
        if ($target -eq 'catalog') {
            if ($null -eq $series) {
                $candidates += @($official | ForEach-Object { "$_@" })
            } elseif ($name -in $official -and $series -match '^[0-9.]*$') {
                try {
                    $catalog = Invoke-CartData @('--complete-catalog', $name)
                    $versions = $catalog.versions
                    if ($command -ceq 'list' -and $name -eq 'java') {
                        $versions = $versions | ForEach-Object { ($_ -split '\.', 2)[0] } | Select-Object -Unique
                    }
                    $candidates += @($versions | ForEach-Object { "$name@$_" })
                } catch {
                    # Catalog data is optional. Static completion still works without it.
                }
            }
        } else {
            # Also see changes made by cart.exe or another session since activation.
            $inventory = try { Invoke-CartData @('--inventory') } catch { $null }
            if ($target -eq 'name') {
                $candidates += $official
                if ($inventory) { $candidates += @($inventory.get_Keys() | Where-Object { $_ -notin $official }) }
            } elseif ($inventory -and $null -eq $series) {
                foreach ($tool in $inventory.get_Keys()) {
                    if ($inventory[$tool].get_Count()) { $candidates += "$tool@" }
                }
            } elseif ($inventory -and $inventory.Contains($name)) {
                $candidates += @($inventory[$name].get_Keys() | ForEach-Object { "$name@$_" })
            }
        }
    }

    foreach ($candidate in $candidates) {
        if ($candidate.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) {
            [System.Management.Automation.CompletionResult]::new($candidate)
        }
    }
}
