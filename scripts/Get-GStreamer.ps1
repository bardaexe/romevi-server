# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

<#
.SYNOPSIS
Fetches GStreamer, which plays sound and video in resources' pages, for building romevi-nui.exe
and for shipping beside it.

.DESCRIPTION
romevi-nui.exe built with the `media` feature plays <audio> and <video> through Servo's GStreamer
backend. This script:

1. downloads GStreamer's own packages for Windows x64 (MSVC; runtime and development) from
   gstreamer.freedesktop.org, unless they are already there, and checks each against the SHA-256
   pinned below (GStreamer publishes the same sums beside the files);
2. unpacks them into -Sdk with `msiexec /a` (an administrative image: a folder, nothing is
   installed on this PC, nothing goes in the registry or on PATH);
3. sets PKG_CONFIG, PKG_CONFIG_PATH and PATH in this PowerShell session so that cargo finds the
   SDK (and writes them to -EnvFile, for CI);
4. with -Runtime <folder>, copies into that folder what romevi-nui.exe needs at run time: the
   GStreamer and GLib libraries (beside the program), the plugins (plugins\) and their licences
   (licenses\gstreamer\). Put romevi-nui.exe in the same folder.

Only open codecs are shipped: VP8, VP9 and AV1 video; Opus, Vorbis, MP3, FLAC and WAV sound.
AAC and H.264 are decoded by Windows' own Media Foundation decoders (AAC through
gstmediafoundation; H.264 through romevi-nui.exe's own element, which needs only h264parse from
videoparsersbad), so ROME VI ships no patented codec: no gst-libav (FFmpeg), no openh264, no
fdk-aac.

.PARAMETER Sdk
Where the downloads and the unpacked SDK go. Default: target\gstreamer in this repository.

.PARAMETER Runtime
A folder to fill with what romevi-nui.exe loads (made if missing; the files named below are
replaced, nothing else in it is touched).

.PARAMETER EnvFile
A file to append the build environment to, a NAME=value line each ($env:GITHUB_ENV on CI).

.EXAMPLE
.\scripts\Get-GStreamer.ps1
cargo build --release -p romevi-nui --features media

.EXAMPLE
.\scripts\Get-GStreamer.ps1 -Runtime ..\package\framework\nui
#>
param(
    [string]$Sdk = (Join-Path $PSScriptRoot '..\target\gstreamer'),
    [string]$Runtime,
    [string]$EnvFile
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$version = '1.26.11'
$base = "https://gstreamer.freedesktop.org/data/pkg/windows/$version/msvc"
$packages = @(
    @{ File = "gstreamer-1.0-msvc-x86_64-$version.msi"; Sha256 = '31cbc21fa0950b5c1e79c80959b2799805cb05a7a35953a13a9f790776137605' }
    @{ File = "gstreamer-1.0-devel-msvc-x86_64-$version.msi"; Sha256 = 'af0a0720692052aaf5fb0cf2847ef34a87016ef0f914328d516f049e6c86f587' }
)

# The plugins romevi-nui.exe loads (lib\gstreamer-1.0\gst<name>.dll), and why.
$plugins = @(
    'coreelements', 'typefindfunctions', 'app', 'playback',       # pipelines, finding the format, playbin
    'audioconvert', 'audioresample', 'volume', 'videoconvertscale', # conversions to what Servo draws and plays
    'audiofx',                                                      # playbackRate without changing the pitch
    'autodetect', 'wasapi', 'wasapi2',                              # the sound card (Windows audio)
    'isomp4', 'matroska', 'ogg', 'wavparse', 'id3demux',             # containers: MP4, WebM/MKV, Ogg, WAV, MP3 tags
    'audioparsers', 'videoparsersbad', 'opusparse',                 # stream parsers (no decoding)
    'vpx', 'dav1d', 'opus', 'vorbis', 'mpg123', 'flac',              # open decoders: VP8/VP9, AV1, Opus, Vorbis, MP3, FLAC
    'mediafoundation'                                               # Windows' own AAC decoder (H.264: romevi-nui's)
)
# Everything those plugins and romevi-nui.exe load from the SDK's bin\ (worked out with
# `objdump -p` over the plugins above and Servo's GStreamer libraries, for this version).
$libraries = @(
    'bz2.dll', 'dav1d.dll', 'ffi-7.dll', 'FLAC-8.dll', 'gio-2.0-0.dll', 'glib-2.0-0.dll',
    'gmodule-2.0-0.dll', 'gobject-2.0-0.dll', 'gstapp-1.0-0.dll', 'gstaudio-1.0-0.dll',
    'gstbase-1.0-0.dll', 'gstcodecparsers-1.0-0.dll', 'gstd3d11-1.0-0.dll', 'gstd3dshader-1.0-0.dll', 'gstfft-1.0-0.dll',
    'gstpbutils-1.0-0.dll', 'gstplay-1.0-0.dll', 'gstreamer-1.0-0.dll', 'gstriff-1.0-0.dll',
    'gstrtp-1.0-0.dll', 'gstsdp-1.0-0.dll', 'gsttag-1.0-0.dll', 'gstvideo-1.0-0.dll',
    'gstwebrtc-1.0-0.dll', 'gstwinrt-1.0-0.dll', 'intl-8.dll', 'libmpg123-1.dll', 'ogg-0.dll',
    'opus-0.dll', 'orc-0.4-0.dll', 'pcre2-8-0.dll', 'vorbis-0.dll', 'vorbisenc-2.dll', 'z-1.dll'
)
# The licences of the projects those come from (share\licenses\<project>).
$licences = @(
    'gstreamer-1.0', 'gst-plugins-base-1.0', 'gst-plugins-bad-1.0', 'glib', 'libffi', 'proxy-libintl',
    'pcre2', 'zlib', 'bzip2', 'orc', 'libogg', 'libvorbis', 'opus', 'flac', 'mpg123', 'dav1d', 'libvpx'
)

New-Item -ItemType Directory -Force $Sdk | Out-Null
$Sdk = (Resolve-Path $Sdk).Path
$downloads = Join-Path $Sdk 'download'
$image = Join-Path $Sdk 'sdk'
$root = Join-Path $image 'PFiles64\gstreamer\1.0\msvc_x86_64'
New-Item -ItemType Directory -Force $downloads | Out-Null

foreach ($package in $packages) {
    $path = Join-Path $downloads $package.File
    $known = (Test-Path $path) -and ((Get-FileHash -Algorithm SHA256 $path).Hash -eq $package.Sha256)
    if (-not $known) {
        Write-Host "Downloading $($package.File)..."
        Invoke-WebRequest -Uri "$base/$($package.File)" -OutFile $path -UseBasicParsing
        $hash = (Get-FileHash -Algorithm SHA256 $path).Hash
        if ($hash -ne $package.Sha256) {
            Remove-Item -Force $path
            throw "$($package.File): SHA-256 $hash, expected $($package.Sha256). Not used."
        }
    }
}

if (-not (Test-Path (Join-Path $root 'bin\gstreamer-1.0-0.dll')) -or -not (Test-Path (Join-Path $root 'lib\pkgconfig\gstreamer-1.0.pc'))) {
    foreach ($package in $packages) {
        Write-Host "Unpacking $($package.File)..."
        $log = Join-Path $Sdk "$($package.File).log"
        $process = Start-Process -FilePath 'msiexec.exe' -Wait -PassThru -ArgumentList @(
            '/a', "`"$(Join-Path $downloads $package.File)`"", '/qn', "TARGETDIR=`"$image`"", '/L*', "`"$log`"")
        if ($process.ExitCode -ne 0) { throw "msiexec /a $($package.File) failed ($($process.ExitCode)); see $log" }
    }
}
if (-not (Test-Path (Join-Path $root 'bin\pkg-config.exe'))) { throw "No GStreamer SDK in $root." }

$environment = [ordered]@{
    PKG_CONFIG      = (Join-Path $root 'bin\pkg-config.exe')
    PKG_CONFIG_PATH = (Join-Path $root 'lib\pkgconfig')
}
foreach ($name in $environment.Keys) { Set-Item "env:$name" $environment[$name] }
$bin = Join-Path $root 'bin'
if (-not (($env:PATH -split ';') -contains $bin)) { $env:PATH = "$bin;$env:PATH" }
if ($EnvFile) {
    $lines = @($environment.Keys | ForEach-Object { "$_=$($environment[$_])" })
    Add-Content -Path $EnvFile -Value $lines -Encoding utf8
    # CI: GITHUB_PATH takes a folder a line; anything else gets PATH as a variable.
    if ($env:GITHUB_PATH) { Add-Content -Path $env:GITHUB_PATH -Value $bin -Encoding utf8 }
    else { Add-Content -Path $EnvFile -Value "PATH=$env:PATH" -Encoding utf8 }
}
Write-Host "GStreamer $version SDK: $root"

if ($Runtime) {
    New-Item -ItemType Directory -Force $Runtime | Out-Null
    $Runtime = (Resolve-Path $Runtime).Path
    $placed = Join-Path $Runtime 'plugins'
    $notices = Join-Path $Runtime 'licenses\gstreamer'
    New-Item -ItemType Directory -Force $placed, $notices | Out-Null
    foreach ($library in $libraries) {
        Copy-Item (Join-Path $root "bin\$library") $Runtime -Force
    }
    foreach ($plugin in $plugins) {
        Copy-Item (Join-Path $root "lib\gstreamer-1.0\gst$plugin.dll") $placed -Force
    }
    foreach ($project in $licences) {
        $folder = Join-Path $root "share\licenses\$project"
        if (Test-Path $folder) { Copy-Item -Recurse -Force $folder $notices }
    }
    Set-Content -Path (Join-Path $notices 'README.txt') -Encoding utf8 -Value @(
        "GStreamer $version (MSVC x86_64), from $base",
        'Unmodified libraries and plugins of GStreamer and the projects it builds on, under their',
        'licences in this folder (GStreamer and GLib: LGPL-2.1-or-later). Their source code is at',
        "https://gstreamer.freedesktop.org/src/ and https://gitlab.freedesktop.org/gstreamer/cerbero."
    )
    $size = (Get-ChildItem -Recurse -File $Runtime | Where-Object { $_.Name -ne 'romevi-nui.exe' } | Measure-Object Length -Sum).Sum
    Write-Host ("GStreamer runtime in {0}: {1} libraries, {2} plugins, {3:N1} MB" -f $Runtime, $libraries.Count, $plugins.Count, ($size / 1MB))
}
