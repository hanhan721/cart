#requires -Version 7.2
# Run under mise exec from this directory so the pinned tools are on PATH.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$out = Join-Path $PSScriptRoot 'out'
[void][IO.Directory]::CreateDirectory($out)

go version
rustc --version
clang++ --version

$env:CGO_ENABLED = '0'
$env:GOTOOLCHAIN = 'local'
$env:GOCACHE = Join-Path $out 'go-cache'
$env:GOTMPDIR = Join-Path $out 'go-temp'
[void][IO.Directory]::CreateDirectory($env:GOTMPDIR)
go build -trimpath '-ldflags=-s -w' -o (Join-Path $out 'cart-go.exe') (Join-Path $PSScriptRoot 'cart.go')
$rustLinker = Join-Path (rustc --print sysroot) 'lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained/x86_64-w64-mingw32-gcc.exe'
rustc --edition=2024 -O -C strip=symbols -C panic=abort -C "linker=$rustLinker" -o (Join-Path $out 'cart-rust.exe') (Join-Path $PSScriptRoot 'cart.rs')
$cppObject = Join-Path $out 'cart-cpp.o'
clang++ -std=c++23 -O2 -municode -c -o $cppObject (Join-Path $PSScriptRoot 'cart.cpp')
clang++ -s -municode -static -o (Join-Path $out 'cart-cpp.exe') $cppObject
