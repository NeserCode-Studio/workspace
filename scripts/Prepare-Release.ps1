[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    if (-not $IsWindows) { throw 'Release packaging currently supports Windows x64 only.' }
    $hostInfo = & rustc -vV
    if ($LASTEXITCODE -ne 0) { throw 'rustc host detection failed.' }
    if ($hostInfo -notcontains 'host: x86_64-pc-windows-msvc') {
        throw 'Use an x86_64-pc-windows-msvc toolchain for this release workflow.'
    }
    $previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
    try {
        $flags = if ($previousFlags) { @($previousFlags -split [char]31) }
            elseif ($env:RUSTFLAGS) { @($env:RUSTFLAGS -split '\s+' | Where-Object { $_ }) }
            else { @() }
        $env:CARGO_ENCODED_RUSTFLAGS = (@($flags) + @('-C', 'target-feature=+crt-static')) -join [char]31
        & cargo build -p plan-mcp --release --locked --offline --target x86_64-pc-windows-msvc --target-dir .agent/release-mcp-target --jobs 2
        if ($LASTEXITCODE -ne 0) { throw 'MCP release build failed.' }
    } finally {
        $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    }
    $destination = Join-Path $root '.agent/release-sidecars'
    New-Item -ItemType Directory -Force -Path $destination | Out-Null
    Copy-Item -LiteralPath (Join-Path $root '.agent/release-mcp-target/x86_64-pc-windows-msvc/release/plan-mcp.exe') `
        -Destination (Join-Path $destination 'plan-mcp-x86_64-pc-windows-msvc.exe') -Force
} finally {
    Pop-Location
}
