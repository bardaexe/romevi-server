# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: MIT

# Installs the ROME VI server for Windows into a folder. AMP runs it at "Update":
#
#     romevi-serverdownload.ps1 <server folder> <latest | build number> <yes | no: install again>
#
# An installed server is left alone unless the third argument is "yes": it installs newer builds
# by itself each time it starts. The owner's files are never written over. The license key is not
# this script's business: it neither gets it nor reads it. For Windows PowerShell 5.1 and newer.
param(
    [Parameter(Mandatory = $true)][string]$Folder,
    [string]$Wanted = 'latest',
    [string]$Again = 'no'
)

$ErrorActionPreference = 'Stop'
# The progress display makes downloads many times slower.
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$Origin = if ($env:ROMEVI_PORTAL) { $env:ROMEVI_PORTAL } else { 'https://portal.romevi.net' }
$Portal = "$Origin/api/v1"
$Platform = 'windows'
$Channel = 'release'
$Program = 'romevi-server.exe'
$Package = 'romevi-server-package.zip'
$Unpacked = 'romevi-server-unpacked'
# The last build that cannot read the files AMP writes: it knows no [rcon] table.
$LastTooOld = 15

function Stop-Install([string]$Why) {
    Write-Host $Why
    Clear-Leftover
    exit 1
}

function Clear-Leftover {
    foreach ($name in $Package, $Unpacked) {
        if (Test-Path -LiteralPath $name) { Remove-Item -LiteralPath $name -Recurse -Force }
    }
}

function Install-Build {
    $address = if ($Wanted -eq 'latest') { "$Portal/downloads?channel=$Channel" }
    else { "$Portal/downloads/history?product=server&channel=$Channel&platform=$Platform" }
    try { $list = Invoke-RestMethod -UseBasicParsing -Uri $address }
    catch { Stop-Install "The portal could not be reached; nothing was installed. $($_.Exception.Message)" }
    $builds = @($list | Where-Object {
            $_.product -eq 'server' -and $_.channel -eq $Channel -and $_.platform -eq $Platform -and
            $_.version -match '^[0-9]+$' -and ($Wanted -eq 'latest' -or $_.version -eq $Wanted)
        } | Sort-Object { [int]$_.version })
    if ($builds.Count -eq 0) { Stop-Install "No ROME VI server build '$Wanted' for Windows on the release channel." }
    $release = $builds[-1]
    if ([int]$release.version -le $LastTooOld) { Stop-Install "Build $($release.version) is too old for AMP: it needs a build newer than $LastTooOld. Nothing was installed." }
    if ($release.sha256 -notmatch '^[0-9a-f]{64}$') { Stop-Install 'The portal gave no checksum; nothing was installed.' }
    Write-Host "Installing ROME VI server build $($release.version)"

    # The package: the portal gives a short-lived link to it.
    try { $link = [string](Invoke-RestMethod -UseBasicParsing -Uri "$Portal/downloads/$($release.id)").url }
    catch { Stop-Install "The portal gave no download link. $($_.Exception.Message)" }
    if ($link.StartsWith('/')) { $link = "$Origin$link" }
    elseif (-not $link.StartsWith('https://')) { Stop-Install 'The portal gave no usable download link.' }
    # The link itself is not shown: whoever has it can download with it.
    try { Invoke-WebRequest -UseBasicParsing -Uri $link -OutFile $Package }
    catch { Stop-Install 'The download failed; nothing was installed.' }
    $actual = (Get-FileHash -LiteralPath $Package -Algorithm SHA256).Hash
    if ($actual -ne $release.sha256) { Stop-Install 'The download does not match its checksum; nothing was installed.' }

    # The package holds the program, its licenses, the starter files' examples and the example
    # resources; none of the owner's .toml files and no db. The program comes last: while it is
    # not there, the next Update installs again.
    Expand-Archive -LiteralPath $Package -DestinationPath $Unpacked -Force
    $new = Join-Path $Unpacked $Program
    if (Test-Path -LiteralPath $Program) {
        try { [IO.File]::Open((Join-Path $PWD $Program), 'Open', 'ReadWrite', 'None').Close() }
        catch { Stop-Install 'The server is running: stop it, then press Update again.' }
    }
    Get-ChildItem -LiteralPath $Unpacked -Force | Where-Object { $_.Name -ne $Program } |
        Copy-Item -Destination . -Recurse -Force
    Move-Item -LiteralPath $new -Destination $Program -Force
    Write-Host "Done. ROME VI server build $($release.version) is installed."
}

if ($Wanted -notmatch '^(latest|[0-9]{1,9})$') {
    Write-Host "Server build is `"latest`" or a build number such as 20, not '$Wanted'."
    exit 1
}
New-Item -ItemType Directory -Force -Path $Folder | Out-Null
Set-Location -LiteralPath $Folder
Clear-Leftover

if ((Test-Path -LiteralPath $Program) -and $Again -ne 'yes') {
    Write-Host 'ROME VI server is installed. It installs newer builds by itself each time it starts.'
}
else { Install-Build }

foreach ($name in 'resources', 'db', 'updates') { New-Item -ItemType Directory -Force -Path $name | Out-Null }
# AMP leaves a folder with this file out of its backups: updates\ holds only programs.
if (-not (Test-Path -LiteralPath 'updates\.backupExclude')) { New-Item -ItemType File -Path 'updates\.backupExclude' | Out-Null }
# The starter files and the resource that spawns players: `init` never writes over what is there.
if (@('server.toml', 'permissions.toml', 'secrets.toml' | Where-Object { -not (Test-Path -LiteralPath $_) }).Count -gt 0) {
    & ".\$Program" init --directory .
    if ($LASTEXITCODE -ne 0) {
        Stop-Install 'The starter files could not be written. If Windows says that MSVCP140.dll or VCRUNTIME140.dll is missing, install the Microsoft Visual C++ Redistributable (x64), then press Update again.'
    }
}
Clear-Leftover
exit 0
