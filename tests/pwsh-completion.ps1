#requires -Version 7.2
param([Parameter(Mandatory)][string]$Cart)

$ErrorActionPreference = 'Stop'
$Cart = (Resolve-Path -LiteralPath $Cart).Path

function Assert-Completion([string]$Line, [string[]]$Expected, [int]$Cursor = $Line.Length) {
    $matches = (TabExpansion2 $Line $Cursor).CompletionMatches
    $actual = @($matches | ForEach-Object CompletionText | Sort-Object -CaseSensitive)
    if (($actual -join '|') -cne (($Expected | Sort-Object -CaseSensitive) -join '|')) {
        throw "Expected [$($Expected -join ', ')] from '$Line', got [$($actual -join ', ')]"
    }
}

function Write-ReleaseCache([string]$Path, [string[]]$Versions) {
    $assets = @(foreach ($version in $Versions) {
        @{ version = $version; build = 0; release = $version; url = "https://example.invalid/$version.zip" }
    })
    $json = @{ fetched = 0; assets = $assets } | ConvertTo-Json -Compress
    $memory = [IO.MemoryStream]::new()
    try {
        $zip = [IO.Compression.ZipArchive]::new($memory, 'Create', $true)
        try {
            $entry = $zip.CreateEntry('releases.json').Open()
            try { $entry.Write([Text.Encoding]::UTF8.GetBytes($json)) }
            finally { $entry.Dispose() }
        } finally { $zip.Dispose() }
        $payload = $memory.ToArray()
    } finally { $memory.Dispose() }
    $bytes = [Text.Encoding]::ASCII.GetBytes("CARTIDX$([char]1)") +
        [BitConverter]::GetBytes([uint32]$payload.Length) +
        [Security.Cryptography.SHA256]::HashData($payload) + $payload
    [IO.File]::WriteAllBytes($Path, $bytes)
}

$work = Join-Path ([IO.Path]::GetTempPath()) ('cart-completion-' + [guid]::NewGuid())
$root = Join-Path $work 'tools'
$cache = Join-Path $root '.cart-downloads/releases'
$bin = Join-Path $work 'bin'
$project = Join-Path $work 'project'
$oldPath = $env:Path
$oldRoot = $env:CART_INSTALL_ROOT
try {
    foreach ($directory in $bin, $cache, $project, "$root/java/21.0.2/bin", "$root/c++/1.2/bin") {
        [void][IO.Directory]::CreateDirectory($directory)
    }
    $fixtureCart = Join-Path $bin 'cart.exe'
    Copy-Item -LiteralPath $Cart -Destination $fixtureCart
    New-Item -ItemType File -Path "$root/java/21.0.2/bin/java.exe", "$root/c++/1.2/bin/c++.exe", "$project/child-argument.txt" | Out-Null
    @'
[tools."c++"]
exe = 'bin\c++.exe'
[tools.custom]
exe = 'custom.exe'
'@ | Set-Content -LiteralPath "$root/tools.toml"
    Write-ReleaseCache "$cache/java-21.bin" @('21.0.4', '21.0.5')
    Write-ReleaseCache "$cache/java-25.bin" @('25.0.2')
    Set-Content -LiteralPath "$cache/java-17.bin" -Value 'invalid'
    $cacheHashes = (Get-ChildItem -LiteralPath $cache | Get-FileHash).Hash -join '|'
    $env:Path = $bin + [IO.Path]::PathSeparator + $env:Path
    $env:CART_INSTALL_ROOT = $root
    Push-Location -LiteralPath $project
    try {
        $fileLine = 'cart.exe exec -- child-ar'
        $childFile = (TabExpansion2 $fileLine $fileLine.Length).CompletionMatches.CompletionText
        if (!$childFile -or $childFile -notmatch 'child-argument\.txt$') { throw 'File completion fixture failed' }
        $activation = & $fixtureCart init pwsh | Out-String
        if ($LASTEXITCODE -ne 0) { throw 'cart init failed' }
        Invoke-Expression $activation
        Invoke-Expression $activation

        $global:LASTEXITCODE = 47
        foreach ($command in 'cart', 'cart.exe') {
            Assert-Completion "$command ver" @('version')
            Assert-Completion "$command -" @('--help', '-h', '--version', '-V')
            Assert-Completion "$command update --" @('--check')
            Assert-Completion "$command open t" @('terminal')
            Assert-Completion "$command init p" @('pwsh')
            Assert-Completion "$command init pwsh --d" @('--daemon')
            Assert-Completion "$command list cus" @('custom')
            Assert-Completion "$command list java --" @('--details', '--plain', '--remote')
            Assert-Completion "$command list java@" @('java@21', 'java@25')
            Assert-Completion "$command list java@21 --" @('--remote')
            Assert-Completion "$command list --plain -" @()
            Assert-Completion "$command use -g c++@" @('c++@1.2')
            Assert-Completion "$command use java@" @('java@21.0.2')
            Assert-Completion "$command use java@21 --allow" @()
            Assert-Completion "$command use java@21 -g --allow" @('--allow-env-overwrite')
            Assert-Completion "$command unuse c++" @('c++')
            Assert-Completion "$command uninstall --yes java@" @('java@21.0.2')
            Assert-Completion "$command doctor c++@" @('c++@1.2')
            Assert-Completion "$command install m" @('maven@')
            Assert-Completion "$command install g" @('go@', 'gradle@')
            Assert-Completion "$command install pn" @('pnpm@')
            Assert-Completion "$command install b" @('bun@')
            Assert-Completion "$command install java@21" @('java@21.0.4', 'java@21.0.5')
            Assert-Completion "$command install java@17" @()
            Assert-Completion "$command install java@21 --exact --" @('--reinstall')
            Assert-Completion "$command install python@" @()
            Assert-Completion "$command import java@25" @('java@25.0.2')
            Assert-Completion "$command import java@25 child-ar" @($childFile)
            Assert-Completion "$command import java@25 'package.zip' --" @('--sha256', '--sha512', '--reinstall')
            Assert-Completion "$command exec c++@" @('c++@1.2')
            Assert-Completion "$command exec c++@1.2 -" @('--')
            Assert-Completion "$command exec --" @()
            Assert-Completion "$command exec -- node -" @()
            Assert-Completion "$command exec -- child-ar" @($childFile)
            Assert-Completion "$command exec java@21 -- child-ar" @($childFile)
            Assert-Completion "$command exec '--' child-ar" @($childFile)
            $separatorLine = "$command exec -- child-ar"
            $separatorMatches = (TabExpansion2 $separatorLine ($separatorLine.IndexOf('--'))).CompletionMatches.CompletionText
            if ($separatorMatches -contains '--' -or $separatorMatches -contains 'c++@') {
                throw "Cart completed at the exec separator for $command"
            }
        }
        Assert-Completion "& '$fixtureCart' use java@" @('java@21.0.2')
        [void][IO.Directory]::CreateDirectory("$root/c++/1.3/bin")
        New-Item -ItemType File -Path "$root/c++/1.3/bin/c++.exe" | Out-Null
        Assert-Completion 'cart.exe use c++@' @('c++@1.2', 'c++@1.3')
        $finalHashes = (Get-ChildItem -LiteralPath $cache | Get-FileHash).Hash -join '|'
        if ($LASTEXITCODE -ne 47 -or $global:CartJavaSession.PipeName -or $finalHashes -cne $cacheHashes) {
            throw 'Completion changed shell status, daemon state, or the release cache'
        }
    } finally { Pop-Location }
} finally {
    $env:Path = $oldPath
    $env:CART_INSTALL_ROOT = $oldRoot
    Remove-Item -LiteralPath $work -Recurse -Force
}

'PowerShell completion passed for cart and cart.exe.'
