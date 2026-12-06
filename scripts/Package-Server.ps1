param(
    [Parameter(Mandatory=$true)][ValidateSet('Windows','Linux')][string]$Platform,
    [string]$OutputDirectory
)
$ErrorActionPreference='Stop'
if (Get-Process leonida-game,darner,larp,larp-mnk,larp-multiplayer -ErrorAction SilentlyContinue) { throw 'Close the game before packaging a server build.' }
$repo=Split-Path -Parent $PSScriptRoot
$binary=if($Platform -eq 'Windows'){Join-Path $repo 'target\release\leonida-server.exe'}else{Join-Path $repo 'target\x86_64-unknown-linux-musl\release\leonida-server'}
if (!(Test-Path -LiteralPath $binary -PathType Leaf)) { throw "Build the $Platform server first." }
if (!$OutputDirectory) { $OutputDirectory=Join-Path $repo ('target\packages\leonida-server-'+$Platform.ToLowerInvariant()+'-'+(Get-Date -Format 'yyyyMMdd-HHmmss')) }
$destination=[IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $destination) { throw 'Choose a new output directory; existing host data will never be overwritten.' }
New-Item -ItemType Directory -Path $destination | Out-Null
Copy-Item -LiteralPath $binary -Destination $destination
foreach($name in @('server.cfg.example','permissions.cfg.example','LICENSE')) { Copy-Item -LiteralPath (Join-Path $repo $name) -Destination $destination }
Copy-Item -LiteralPath (Join-Path $repo 'docs\HOSTING.md') -Destination (Join-Path $destination 'README.md')
# Only declared source resources ship. No working databases, configs or keys.
$resources=Join-Path $repo 'resources'
$resourceOutput=Join-Path $destination 'resources'
New-Item -ItemType Directory -Path $resourceOutput | Out-Null
Copy-Item -LiteralPath (Join-Path $resources 'resources.txt') -Destination $resourceOutput
foreach($folder in Get-ChildItem -LiteralPath $resources -Directory) {
    if (!(Test-Path -LiteralPath (Join-Path $folder.FullName 'fxmanifest.lua'))) { continue }
    foreach($file in Get-ChildItem -LiteralPath $folder.FullName -Recurse -File) {
        $relative=[IO.Path]::GetRelativePath($resources,$file.FullName)
        if ($file.Extension -notin @('.lua','.md') -and $file.Name -notin @('LICENSE','COPYING','NOTICE')) { throw "Unexpected resource file type: $relative" }
        $output=Join-Path $resourceOutput $relative
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $output) | Out-Null
        Copy-Item -LiteralPath $file.FullName -Destination $output
    }
}
$manifest=@{schema=1;protocol=10;platform=$Platform.ToLowerInvariant();files=@(Get-ChildItem -LiteralPath $destination -Recurse -File | ForEach-Object {@{path=([IO.Path]::GetRelativePath($destination,$_.FullName).Replace('\','/'));size=$_.Length;sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}})}
$manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $destination 'manifest.json') -Encoding utf8
Compress-Archive -Path (Join-Path $destination '*') -DestinationPath ($destination+'.zip') -ErrorAction Stop
Write-Output ($destination+'.zip')
