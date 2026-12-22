# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

<#
.SYNOPSIS
Cross-builds the Linux dedicated server on a Windows PC.

.DESCRIPTION
Builds a static (musl) romevi-server with cargo-zigbuild, which links with Zig instead of a Linux
toolchain. The program lands in target/x86_64-unknown-linux-musl/release/romevi-server, where
scripts/Package-Server.ps1 -Platform Linux takes it from.

Needs zig and cargo-zigbuild (cargo install --locked cargo-zigbuild) and the
x86_64-unknown-linux-musl target (rustup target add x86_64-unknown-linux-musl). A terminal opened
before they were installed may not see them: the user's saved PATH is added for the build.

.PARAMETER ZigPath
The zig executable to use, when it is not on PATH.
#>
[CmdletBinding()]
param(
    [string]$ZigPath
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$games = 'romevi-game', 'romevi', 'larp', 'larp-mnk', 'larp-multiplayer'
if (Get-Process -Name $games -ErrorAction SilentlyContinue) {
    throw 'Close the running game before building the Linux server.'
}

$repository = Split-Path -Parent $PSScriptRoot
$originalPath = $env:PATH
Push-Location $repository
try {
    # The user's saved PATH, for tools installed after this terminal opened.
    $saved = [Environment]::GetEnvironmentVariable('Path', 'User')
    if ($saved) {
        $env:PATH = "$env:PATH$([System.IO.Path]::PathSeparator)$saved"
    }
    if ($ZigPath) {
        $zig = (Resolve-Path -LiteralPath $ZigPath).ProviderPath
        $env:PATH = "$(Split-Path -Parent $zig)$([System.IO.Path]::PathSeparator)$env:PATH"
    }

    if (-not (Get-Command 'zig' -ErrorAction SilentlyContinue)) {
        throw 'zig was not found: install it, or give its path with -ZigPath.'
    }
    if (-not (Get-Command 'cargo-zigbuild' -ErrorAction SilentlyContinue)) {
        throw 'cargo-zigbuild was not found: cargo install --locked cargo-zigbuild'
    }

    & cargo zigbuild --release --locked --target x86_64-unknown-linux-musl -p romevi-server --bin romevi-server -p romevi-relay --bin romevi-relay
    if ($LASTEXITCODE -ne 0) {
        throw 'Linux server cross-build failed.'
    }
    Write-Output (Join-Path $repository 'target/x86_64-unknown-linux-musl/release/romevi-server')
} finally {
    Pop-Location
    $env:PATH = $originalPath
}
