param([string]$ZigPath)
$ErrorActionPreference = 'Stop'
if (Get-Process leonida-game,darner,larp,larp-mnk,larp-multiplayer -ErrorAction SilentlyContinue) { throw 'Close the running game before building the Linux server.' }
$repo = Split-Path -Parent $PSScriptRoot
$savedPath = $env:PATH
try {
    # A running terminal can have an older PATH than the installed toolchain.
    $env:PATH = $savedPath + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
    if ($ZigPath) {
        $zig = (Resolve-Path -LiteralPath $ZigPath).Path
        $env:PATH = (Split-Path -Parent $zig) + ';' + $env:PATH
    }
    Get-Command zig -ErrorAction Stop | Out-Null
    Get-Command cargo-zigbuild -ErrorAction Stop | Out-Null
    Push-Location $repo
    try {
        cargo zigbuild --release --locked --target x86_64-unknown-linux-musl -p darner-session-server --bin leonida-server
        if ($LASTEXITCODE -ne 0) { throw 'Linux server cross-build failed.' }
    } finally { Pop-Location }
} finally { $env:PATH = $savedPath }
