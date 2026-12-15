# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

param(
    [Parameter(Mandatory=$true)][ValidateSet('Windows','Linux')][string]$Platform,
    [string]$OutputDirectory
)
$ErrorActionPreference='Stop'
if (Get-Process romevi-game,romevi,larp,larp-mnk,larp-multiplayer -ErrorAction SilentlyContinue) { throw 'Close the game before packaging a server build.' }
$repo=Split-Path -Parent $PSScriptRoot
$binary=if($Platform -eq 'Windows'){Join-Path $repo 'target\release\romevi-server.exe'}else{Join-Path $repo 'target\x86_64-unknown-linux-musl\release\romevi-server'}
if (!(Test-Path -LiteralPath $binary -PathType Leaf)) { throw "Build the $Platform server first." }
if (!$OutputDirectory) { $OutputDirectory=Join-Path $repo ('target\packages\romevi-server-'+$Platform.ToLowerInvariant()+'-'+(Get-Date -Format 'yyyyMMdd-HHmmss')) }
$destination=[IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $destination) { throw 'Choose a new output directory; existing host data will never be overwritten.' }
New-Item -ItemType Directory -Path $destination | Out-Null
Copy-Item -LiteralPath $binary -Destination $destination
foreach($name in @('server.cfg.example','permissions.cfg.example','LICENSE','NOTICE.md','ADDITIONAL-TERMS.md')) { Copy-Item -LiteralPath (Join-Path $repo $name) -Destination $destination }
# The license texts, and the licenses of every library the program is built with
# (THIRD-PARTY-LICENSES, made from Cargo.lock by cargo-about: `cargo install --locked cargo-about --features cli`).
Copy-Item -LiteralPath (Join-Path $repo 'LICENSES') -Destination $destination -Recurse
if (!(Get-Command cargo-about -ErrorAction SilentlyContinue)) { throw 'Install cargo-about first: cargo install --locked cargo-about --features cli' }
$triple=if($Platform -eq 'Windows'){'x86_64-pc-windows-msvc'}else{'x86_64-unknown-linux-musl'}
& cargo about generate --locked -m (Join-Path $repo 'crates/romevi-server/Cargo.toml') -c (Join-Path $repo 'about.toml') --target $triple (Join-Path $repo 'about.hbs') -o (Join-Path $destination 'THIRD-PARTY-LICENSES.txt')
if ($LASTEXITCODE -ne 0) { throw 'cargo about could not list the libraries of the server.' }
# The hosting guide. The rest of the documentation (the guides, the porting guide, the API
# reference and the natives) is on the docs site, https://docs.romevi.net, and not shipped.
Copy-Item -LiteralPath (Join-Path $repo 'docs\HOSTING.md') -Destination (Join-Path $destination 'README.md')
# The skills for Claude Code, found when it is run in the server's folder, and the docs MCP
# server it offers to connect there (.mcp.json).
foreach ($name in 'port-fivem-resource','romevi-resources') {
  $skill=Join-Path $destination ".claude\skills\$name"
  New-Item -ItemType Directory -Force -Path $skill | Out-Null
  Copy-Item -LiteralPath (Join-Path $repo "tools\skills\$name\SKILL.md") -Destination $skill
}
Copy-Item -LiteralPath (Join-Path $repo 'tools\skills\mcp.json') -Destination (Join-Path $destination '.mcp.json')
# Only declared source resources ship. No working databases, configs or keys.
# The package gets an empty resources folder when the repo has none (CI: resources/ is not in git).
$resources=Join-Path $repo 'resources'
$resourceOutput=Join-Path $destination 'resources'
New-Item -ItemType Directory -Path $resourceOutput | Out-Null
$resourceList=Join-Path $resources 'resources.txt'
if (Test-Path -LiteralPath $resourceList) { Copy-Item -LiteralPath $resourceList -Destination $resourceOutput }
$folders=if (Test-Path -LiteralPath $resources) { Get-ChildItem -LiteralPath $resources -Directory } else { @() }
foreach($folder in $folders) {
    if (!(Test-Path -LiteralPath (Join-Path $folder.FullName 'manifest.lua'))) { continue }
    foreach($file in Get-ChildItem -LiteralPath $folder.FullName -Recurse -File) {
        $relative=[IO.Path]::GetRelativePath($resources,$file.FullName)
        if ($file.Extension -notin @('.lua','.md') -and $file.Name -notin @('LICENSE','COPYING','NOTICE')) { throw "Unexpected resource file type: $relative" }
        $output=Join-Path $resourceOutput $relative
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $output) | Out-Null
        Copy-Item -LiteralPath $file.FullName -Destination $output
    }
}
# The example resources (examples\resources, tracked in git) ship beside the host's own, in
# their [examples] category: not started unless server.cfg says `ensure nui-demo`.
$examples=Join-Path $repo 'examples\resources'
if (Test-Path -LiteralPath $examples) {
    foreach($file in Get-ChildItem -LiteralPath $examples -Recurse -File) {
        $relative=[IO.Path]::GetRelativePath($examples,$file.FullName)
        if ($file.Extension -notin @('.lua','.md','.html','.css','.js','.json','.png','.jpg','.svg','.woff2')) { throw "Unexpected example resource file type: $relative" }
        $output=Join-Path $resourceOutput $relative
        if (Test-Path -LiteralPath $output) { continue }
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $output) | Out-Null
        Copy-Item -LiteralPath $file.FullName -Destination $output
    }
}
# The session protocol the server speaks (romevi-session's VERSION).
$protocol=[int]([regex]::Match((Get-Content -LiteralPath (Join-Path $repo 'crates\romevi-session\src\lib.rs') -Raw),'pub const VERSION: &str = "(\d+)";').Groups[1].Value)
if (!$protocol) { throw 'The session protocol (VERSION in crates\romevi-session\src\lib.rs) was not found.' }
$manifest=@{schema=1;protocol=$protocol;platform=$Platform.ToLowerInvariant();files=@(Get-ChildItem -LiteralPath $destination -Recurse -File | ForEach-Object {@{path=([IO.Path]::GetRelativePath($destination,$_.FullName).Replace('\','/'));size=$_.Length;sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}})}
$manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $destination 'manifest.json') -Encoding utf8
Compress-Archive -Path (Join-Path $destination '*') -DestinationPath ($destination+'.zip') -ErrorAction Stop
Write-Output ($destination+'.zip')
