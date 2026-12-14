#requires -Version 7.2
param([string]$Iscc)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$repo = Split-Path -Parent $PSScriptRoot

if (-not $Iscc) {
    $command = Get-Command ISCC.exe -CommandType Application -ErrorAction Ignore | Select-Object -First 1
    $Iscc = @(
        $command.Source
        (Join-Path $repo 'target/inno-setup/ISCC.exe')
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6/ISCC.exe')
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 7/ISCC.exe')
        (Join-Path $env:ProgramFiles 'Inno Setup 7/ISCC.exe')
        (Join-Path $env:LOCALAPPDATA 'Programs/Inno Setup 6/ISCC.exe')
        (Join-Path $env:LOCALAPPDATA 'Programs/Inno Setup 7/ISCC.exe')
    ) | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
}
if (-not $Iscc) { throw 'Install Inno Setup 6.5 or later, or pass -Iscc <path to ISCC.exe>.' }
$Iscc = (Resolve-Path -LiteralPath $Iscc).Path

$target = 'x86_64-pc-windows-gnu'
$build = Join-Path $repo 'target/installer-build'
$output = Join-Path $repo 'target/installer'
$helper = Join-Path $build 'cart-setup-helper.exe'
New-Item -ItemType Directory -Force -Path $build, $output | Out-Null

$previousLinker = $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER
Push-Location -LiteralPath $repo
try {
    $sysroot = & rustc --print sysroot
    if ($LASTEXITCODE -ne 0) { throw 'Could not locate the Rust toolchain pinned in rust-toolchain.toml.' }
    $linker = Join-Path $sysroot "lib/rustlib/$target/bin/self-contained/x86_64-w64-mingw32-gcc.exe"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $linker
    & cargo build --locked --release --bins --target $target --target-dir $build
    if ($LASTEXITCODE -ne 0) { throw 'Building Cart executables failed.' }

    & rustc --edition=2024 --target $target -C "linker=$linker" -C opt-level=s -C strip=symbols `
        (Join-Path $PSScriptRoot 'helper.rs') -o $helper
    if ($LASTEXITCODE -ne 0) { throw 'Building the setup helper failed.' }

    $metadata = & cargo metadata --format-version 1 --no-deps --locked
    if ($LASTEXITCODE -ne 0) { throw 'Reading the cart version failed.' }
    $version = ($metadata | ConvertFrom-Json).packages.Where({ $_.name -eq 'cart' })[0].version
    $cart = Join-Path $build "$target/release/cart.exe"
    $gui = Join-Path $build "$target/release/cart-gui.exe"
    & $Iscc "/DCartVersion=$version" "/DCartExe=$cart" "/DCartGuiExe=$gui" "/DSetupHelper=$helper" "/O$output" (Join-Path $PSScriptRoot 'cart.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Inno Setup failed to build the installer.' }
    Get-Item -LiteralPath (Join-Path $output "cart-$version-windows-x64-setup.exe")
} finally {
    Pop-Location
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $previousLinker
}
