[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    & (Join-Path $PSScriptRoot 'Prepare-Release.ps1')
    $config = Get-Content -LiteralPath 'src-tauri/tauri.conf.json' -Raw | ConvertFrom-Json
    $package = Get-Content -LiteralPath 'package.json' -Raw | ConvertFrom-Json
    if ($config.version -ne $package.version) { throw 'Desktop and package versions differ.' }
    $envBefore = $env:CARGO_TARGET_DIR
    try {
        $env:CARGO_TARGET_DIR = Join-Path $root '.agent/release-target'
        # Invoke the local CLI directly so package-manager wrappers cannot consume `--`.
        & node (Join-Path $root 'node_modules/@tauri-apps/cli/tauri.js') build --config src-tauri/tauri.release.conf.json --target x86_64-pc-windows-msvc -- --locked --offline --jobs 2
        if ($LASTEXITCODE -ne 0) { throw 'Desktop release build failed.' }
    } finally {
        $env:CARGO_TARGET_DIR = $envBefore
    }
    # A new staging directory prevents a previous runtime data folder entering the archive.
    $run = Join-Path $root ('.agent/releases/' + [guid]::NewGuid().ToString('N'))
    $stage = Join-Path $run 'Workspace'
    New-Item -ItemType Directory -Path $stage -Force | Out-Null
    Copy-Item -LiteralPath '.agent/release-target/x86_64-pc-windows-msvc/release/app-template.exe' -Destination $stage
    Copy-Item -LiteralPath '.agent/release-sidecars/plan-mcp-x86_64-pc-windows-msvc.exe' -Destination (Join-Path $stage 'plan-mcp.exe')
    Copy-Item -LiteralPath 'LICENSE' -Destination $stage
    Copy-Item -LiteralPath 'public/fonts/harmonyos-sans-sc/LICENSE.txt' -Destination (Join-Path $stage 'HarmonyOS-Sans-SC-LICENSE.txt')
    Copy-Item -LiteralPath 'scripts/PORTABLE-README.txt' -Destination (Join-Path $stage 'README.txt')
    $zip = Join-Path $run "Workspace-$($config.version)-windows-x64-portable.zip"
    Compress-Archive -LiteralPath $stage -DestinationPath $zip -CompressionLevel Optimal
    $installers = @(Get-ChildItem -LiteralPath '.agent/release-target/x86_64-pc-windows-msvc/release/bundle/nsis' -Filter '*.exe' -File)
    if ($installers.Count -ne 1) { throw 'Expected exactly one NSIS installer; inspect release output before publishing.' }
    $installer = Join-Path $run $installers[0].Name
    Copy-Item -LiteralPath $installers[0].FullName -Destination $installer
    @($zip, $installer) | ForEach-Object {
        $hash = Get-FileHash -LiteralPath $_ -Algorithm SHA256
        '{0}  {1}' -f $hash.Hash.ToLowerInvariant(), (Split-Path $_ -Leaf)
    } | Set-Content -LiteralPath (Join-Path $run 'SHA256SUMS.txt') -Encoding utf8
    Write-Host "Release candidates (not installed): $run"
} finally {
    Pop-Location
}
