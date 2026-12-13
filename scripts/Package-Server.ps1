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
foreach($name in @('server.cfg.example','permissions.cfg.example','LICENSE')) { Copy-Item -LiteralPath (Join-Path $repo $name) -Destination $destination }
Copy-Item -LiteralPath (Join-Path $repo 'docs\HOSTING.md') -Destination (Join-Path $destination 'README.md')
# The porting guide, where the server's messages say it is (docs/PORTING.md), with its links
# and README.md's pointing at where things are in the package.
$docs=Join-Path $destination 'docs'
New-Item -ItemType Directory -Force -Path $docs | Out-Null
$porting=(Get-Content -LiteralPath (Join-Path $repo 'docs\PORTING.md') -Raw).Replace('](natives/','](../natives/').Replace('](HOSTING.md','](../README.md')
Set-Content -LiteralPath (Join-Path $docs 'PORTING.md') -Value $porting -NoNewline -Encoding utf8
$readme=Join-Path $destination 'README.md'
Set-Content -LiteralPath $readme -Value (Get-Content -LiteralPath $readme -Raw).Replace('](PORTING.md)','](docs/PORTING.md)').Replace('](../tools/README.md)','](tools/README.md)') -NoNewline -Encoding utf8
# The tool that writes a FiveM resource's manifest.lua, and its page of the tools' README.
$tools=Join-Path $destination 'tools'
New-Item -ItemType Directory -Force -Path $tools | Out-Null
Copy-Item -LiteralPath (Join-Path $repo 'tools\convert-fivem.py') -Destination $tools
$about=(Get-Content -LiteralPath (Join-Path $repo 'tools\README.md') -Raw)
$about=$about.Substring(0,$about.IndexOf("`nTests:")).Replace('../docs/HOSTING.md','../README.md')
Set-Content -LiteralPath (Join-Path $tools 'README.md') -Value $about -NoNewline -Encoding utf8
# The skills for Claude Code, found when it is run in the server's folder, and the docs MCP
# server it offers to connect there (.mcp.json).
foreach ($name in 'port-fivem-resource','romevi-resources') {
  $skill=Join-Path $destination ".claude\skills\$name"
  New-Item -ItemType Directory -Force -Path $skill | Out-Null
  Copy-Item -LiteralPath (Join-Path $repo "tools\skills\$name\SKILL.md") -Destination $skill
}
Copy-Item -LiteralPath (Join-Path $repo 'tools\skills\mcp.json') -Destination (Join-Path $destination '.mcp.json')
# The natives reference README.md links to (natives/README.md).
Copy-Item -LiteralPath (Join-Path $repo 'docs\natives') -Destination (Join-Path $destination 'natives') -Recurse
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
$manifest=@{schema=1;protocol=12;platform=$Platform.ToLowerInvariant();files=@(Get-ChildItem -LiteralPath $destination -Recurse -File | ForEach-Object {@{path=([IO.Path]::GetRelativePath($destination,$_.FullName).Replace('\','/'));size=$_.Length;sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}})}
$manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $destination 'manifest.json') -Encoding utf8
Compress-Archive -Path (Join-Path $destination '*') -DestinationPath ($destination+'.zip') -ErrorAction Stop
Write-Output ($destination+'.zip')
