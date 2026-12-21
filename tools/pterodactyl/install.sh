#!/bin/bash
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

# The egg's install script (kept here as a plain file to read and test; the egg holds the same text).
# Runs in the panel's installer container with the server's folder at /mnt/server.
set -eo pipefail

PORTAL="${ROMEVI_PORTAL:-https://portal.romevi.net}/api/v1"
SERVER_FOLDER="${ROMEVI_SERVER_FOLDER:-/mnt/server}"
PLATFORM="linux"
CHANNEL="release"

mkdir -p "$SERVER_FOLDER"
cd "$SERVER_FOLDER"

# Which build: the newest of the release channel, or the number asked for.
WANTED="${VERSION:-latest}"
if [ "$WANTED" = "latest" ] || [ -z "$WANTED" ]; then
    LIST=$(curl -fsSL "$PORTAL/downloads?channel=$CHANNEL")
    RELEASE=$(echo "$LIST" | jq -c --arg platform "$PLATFORM" \
        '[.[] | select(.product == "server" and .platform == $platform and (.version | test("^[0-9]+$")))] | max_by(.version | tonumber) // empty')
else
    LIST=$(curl -fsSL "$PORTAL/downloads/history?product=server&channel=$CHANNEL&platform=$PLATFORM")
    RELEASE=$(echo "$LIST" | jq -c --arg version "$WANTED" '[.[] | select(.version == $version)][0] // empty')
fi
if [ -z "$RELEASE" ]; then
    echo "No ROME VI server build '$WANTED' for Linux on the release channel."
    exit 1
fi
BUILD=$(echo "$RELEASE" | jq -r '.version')
FILE_ID=$(echo "$RELEASE" | jq -r '.id')
EXPECTED=$(echo "$RELEASE" | jq -r '.sha256')
echo "Installing ROME VI server build $BUILD"

# The package: the portal gives a short-lived link to it.
LINK=$(curl -fsSL "$PORTAL/downloads/$FILE_ID" | jq -r '.url')
case "$LINK" in
    https://*) ;;
    /*) LINK="${PORTAL%/api/v1}$LINK" ;;
    *) echo "The portal gave no usable download link."; exit 1 ;;
esac
curl -fsSL -o romevi-server-package.zip "$LINK"
ACTUAL=$(sha256sum romevi-server-package.zip | cut -d' ' -f1)
if [ "$ACTUAL" != "$EXPECTED" ]; then
    echo "The download does not match its checksum; nothing was installed."
    rm -f romevi-server-package.zip
    exit 1
fi

# The package holds the program, its licenses, the starter files and the example resources.
# It holds no server.cfg, permissions.cfg or db, so unpacking over an older install keeps those.
unzip -o -q romevi-server-package.zip
rm -f romevi-server-package.zip
chmod +x romevi-server
mkdir -p resources db

# Starter files, on the first install only: never over a file that is there.
if [ ! -f server.cfg ]; then
    cp server.cfg.example server.cfg
    echo "Wrote server.cfg from the example."
fi
if [ ! -f permissions.cfg ]; then
    cp permissions.cfg.example permissions.cfg
    echo "Wrote permissions.cfg from the example."
fi

echo "Done. ROME VI server build $BUILD is installed."
