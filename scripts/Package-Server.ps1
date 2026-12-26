# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

<#
.SYNOPSIS
Packages a built dedicated server: a folder, and a zip of it beside the folder.

.DESCRIPTION
Run after a release build of romevi-server (on Windows `cargo build --release`, for Linux the
musl build, for example from scripts/Build-Linux.ps1). The package holds:

- the program, the relay an owner can host (romevi-relay), and the starter files
  server.example.toml, permissions.example.toml, secrets.example.toml and relay.example.toml;
- LICENSE, NOTICE.md, ADDITIONAL-TERMS.md, the LICENSES folder and THIRD-PARTY-LICENSES.txt (made
  by cargo-about from Cargo.lock);
- docs/HOSTING.md as README.md (the rest of the documentation lives on the docs site);
- the assistant skills (.claude/skills/...) and their .mcp.json;
- tools/server-mcp/: the MCP server that lets an assistant drive a development server (its .mjs
  files, without the tests);
- resources/: the repository's own resources (scripts and text only) and the example resources;
- manifest.json: the protocol, the platform, and every other file with its size and SHA-256.

Works under PowerShell 7 on Windows and on Linux (the release workflow runs it on both). It never
writes into an existing folder, so a host's data cannot be overwritten. The zip's path is the
script's output.

.PARAMETER Platform
Windows or Linux: which build to package.

.PARAMETER OutputDirectory
The package folder to make; it must not exist. Default:
target/packages/romevi-server-<platform>-<date-time> in the repository.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('Windows', 'Linux')]
    [string]$Platform,

    [string]$OutputDirectory
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# A running game may hold files the build uses; packaging then is a mistake.
$games = 'romevi-game', 'romevi', 'larp', 'larp-mnk', 'larp-multiplayer'
if (Get-Process -Name $games -ErrorAction SilentlyContinue) {
    throw 'Close the game before packaging a server build.'
}

$repository = Split-Path -Parent $PSScriptRoot
$platformName = $Platform.ToLowerInvariant()

if ($Platform -eq 'Windows') {
    $program = Join-Path $repository 'target/release/romevi-server.exe'
    $relay = Join-Path $repository 'target/release/romevi-relay.exe'
    $target = 'x86_64-pc-windows-msvc'
} else {
    $program = Join-Path $repository 'target/x86_64-unknown-linux-musl/release/romevi-server'
    $relay = Join-Path $repository 'target/x86_64-unknown-linux-musl/release/romevi-relay'
    $target = 'x86_64-unknown-linux-musl'
}
if (-not [System.IO.File]::Exists($program)) {
    throw "Build the $Platform server first."
}
if (-not [System.IO.File]::Exists($relay)) {
    throw "Build the $Platform relay (romevi-relay) first."
}

if (-not $OutputDirectory) {
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $OutputDirectory = Join-Path $repository "target/packages/romevi-server-$platformName-$stamp"
}
$package = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$package = [System.IO.Path]::TrimEndingDirectorySeparator($package)
if ([System.IO.Directory]::Exists($package) -or [System.IO.File]::Exists($package)) {
    throw 'Choose a new output directory; existing host data will never be overwritten.'
}
$zip = "$package.zip"
if ([System.IO.File]::Exists($zip)) {
    throw "$zip already exists; choose a new output directory."
}
[void][System.IO.Directory]::CreateDirectory($package)

# .NET file calls throughout: they take names literally (resource folders such as [examples]
# are wildcards to PowerShell's own cmdlets) and see dot-files on Linux too.
function Copy-PackageFile([string]$From, [string]$To) {
    $folder = [System.IO.Path]::GetDirectoryName($To)
    [void][System.IO.Directory]::CreateDirectory($folder)
    [System.IO.File]::Copy($From, $To, $false)
}

function Get-RelativePath([string]$Root, [string]$Path) {
    [System.IO.Path]::GetRelativePath($Root, $Path).Replace('\', '/')
}

function Get-FilesBelow([string]$Folder) {
    [System.IO.Directory]::GetFiles($Folder, '*', [System.IO.SearchOption]::AllDirectories) |
        Sort-Object -CaseSensitive
}

# The programs, the starters and the license texts.
Copy-PackageFile $program (Join-Path $package ([System.IO.Path]::GetFileName($program)))
Copy-PackageFile $relay (Join-Path $package ([System.IO.Path]::GetFileName($relay)))
foreach ($name in 'server.example.toml', 'permissions.example.toml', 'secrets.example.toml', 'relay.example.toml', 'LICENSE', 'NOTICE.md', 'ADDITIONAL-TERMS.md') {
    Copy-PackageFile (Join-Path $repository $name) (Join-Path $package $name)
}
$licenses = Join-Path $repository 'LICENSES'
foreach ($file in Get-FilesBelow $licenses) {
    $relative = Get-RelativePath $licenses $file
    Copy-PackageFile $file (Join-Path $package "LICENSES/$relative")
}

# The libraries compiled into the program, and their licenses.
if (-not (Get-Command 'cargo-about' -ErrorAction SilentlyContinue)) {
    throw 'Install cargo-about first: cargo install --locked cargo-about --features cli'
}
& cargo about generate --locked `
    --manifest-path (Join-Path $repository 'crates/romevi-server/Cargo.toml') `
    --config (Join-Path $repository 'about.toml') `
    --target $target `
    --output-file (Join-Path $package 'THIRD-PARTY-LICENSES.txt') `
    (Join-Path $repository 'about.hbs')
if ($LASTEXITCODE -ne 0) {
    throw 'cargo about could not list the libraries of the server.'
}

# The host's guide; everything else is on the docs site.
Copy-PackageFile (Join-Path $repository 'docs/HOSTING.md') (Join-Path $package 'README.md')

# The skills an assistant uses to write resources and server.toml.
foreach ($skill in 'port-fivem-resource', 'romevi-resources') {
    Copy-PackageFile (Join-Path $repository "tools/skills/$skill/SKILL.md") (Join-Path $package ".claude/skills/$skill/SKILL.md")
}
Copy-PackageFile (Join-Path $repository 'tools/skills/mcp.json') (Join-Path $package '.mcp.json')

# The MCP server that drives a development server: the program and its lib/, never its tests.
$serverMcp = Join-Path $repository 'tools/server-mcp'
Copy-PackageFile (Join-Path $serverMcp 'romevi-server-mcp.mjs') (Join-Path $package 'tools/server-mcp/romevi-server-mcp.mjs')
foreach ($file in Get-FilesBelow (Join-Path $serverMcp 'lib')) {
    $relative = Get-RelativePath $serverMcp $file
    if ([System.IO.Path]::GetExtension($file).ToLowerInvariant() -ne '.mjs') {
        throw "Unexpected server-mcp file type: $relative"
    }
    Copy-PackageFile $file (Join-Path $package "tools/server-mcp/$relative")
}

# Resources. The folder always ships, empty if there is nothing to put in it (in CI the
# repository's resources/ is not in git). Only scripts and text ship: never a database, a
# configuration or a key.
$packageResources = Join-Path $package 'resources'
[void][System.IO.Directory]::CreateDirectory($packageResources)
$resources = Join-Path $repository 'resources'
if ([System.IO.Directory]::Exists($resources)) {
    $list = Join-Path $resources 'resources.txt'
    if ([System.IO.File]::Exists($list)) {
        Copy-PackageFile $list (Join-Path $packageResources 'resources.txt')
    }
    $folders = [System.IO.Directory]::GetDirectories($resources) | Sort-Object -CaseSensitive
    foreach ($folder in $folders) {
        $manifests = 'manifest.pluto', 'manifest.lua' |
            Where-Object { [System.IO.File]::Exists((Join-Path $folder $_)) }
        if (-not $manifests) {
            continue
        }
        foreach ($file in Get-FilesBelow $folder) {
            $relative = Get-RelativePath $resources $file
            $name = [System.IO.Path]::GetFileName($file)
            $extension = [System.IO.Path]::GetExtension($file).ToLowerInvariant()
            if ($extension -notin '.pluto', '.lua', '.md' -and $name -notin 'LICENSE', 'COPYING', 'NOTICE') {
                throw "Unexpected resource file type: $relative"
            }
            Copy-PackageFile $file (Join-Path $packageResources $relative)
        }
    }
}

# The example resources, in their [examples] category. A host's own resource of the same path
# wins.
$examples = Join-Path $repository 'examples/resources'
if ([System.IO.Directory]::Exists($examples)) {
    $allowed = '.lua', '.md', '.html', '.css', '.js', '.json', '.png', '.jpg', '.svg', '.woff2',
        '.dds', '.pluto', '.gfx', '.py'
    foreach ($file in Get-FilesBelow $examples) {
        $relative = Get-RelativePath $examples $file
        # A .keep file only holds an empty folder in git, such as a resource's stream/ folder
        # for a host's own files: the package gets the folder, empty.
        if ([System.IO.Path]::GetFileName($file) -eq '.keep') {
            $folder = Split-Path (Join-Path $packageResources $relative) -Parent
            [void][System.IO.Directory]::CreateDirectory($folder)
            continue
        }
        $extension = [System.IO.Path]::GetExtension($file).ToLowerInvariant()
        if ($extension -notin $allowed) {
            throw "Unexpected example resource file type: $relative"
        }
        $destination = Join-Path $packageResources $relative
        if ([System.IO.File]::Exists($destination)) {
            continue
        }
        Copy-PackageFile $file $destination
    }
}

# The protocol the program speaks: games of another protocol cannot join it.
$session = Join-Path $repository 'crates/romevi-session/src/lib.rs'
$found = [regex]::Match([System.IO.File]::ReadAllText($session), 'pub const VERSION: &str = "(\d+)";')
if (-not $found.Success) {
    throw "pub const VERSION: &str = ""<digits>""; is not in $session"
}
$protocol = [int]$found.Groups[1].Value

# manifest.json last: it lists every other file.
$files = foreach ($file in Get-FilesBelow $package) {
    [ordered]@{
        path   = Get-RelativePath $package $file
        size   = (New-Object System.IO.FileInfo $file).Length
        sha256 = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    }
}
$manifest = [ordered]@{
    schema   = 1
    protocol = $protocol
    platform = $platformName
    files    = [object[]]@($files)
}
$json = ConvertTo-Json -InputObject $manifest -Depth 4
[System.IO.File]::WriteAllText((Join-Path $package 'manifest.json'), $json, [System.Text.UTF8Encoding]::new($false))

# The folder's contents at the top of the zip (no folder around them), dot-files included.
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory($package, $zip, [System.IO.Compression.CompressionLevel]::Optimal, $false)

Write-Output $zip
