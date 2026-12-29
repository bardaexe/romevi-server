#!/bin/bash
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: MIT

# Installs the ROME VI server for Linux into a folder. AMP runs it at "Update":
#
#     romevi-serverdownload.sh <server folder> <latest | build number> <yes | no: install again>
#
# An installed server is left alone unless the third argument is "yes": it installs newer builds
# by itself each time it starts. The owner's files are never written over. The license key is not
# this script's business: it neither gets it nor reads it.
set -eo pipefail

PORTAL="${ROMEVI_PORTAL:-https://portal.romevi.net}/api/v1"
FOLDER="${1:?the folder of the server is missing}"
WANTED="${2:-latest}"
AGAIN="${3:-no}"
PLATFORM="linux"
CHANNEL="release"
PROGRAM="romevi-server"
PACKAGE="romevi-server-package.zip"
UNPACKED="romevi-server-unpacked"
# The last build that cannot read the files AMP writes: it knows no [rcon] table.
LAST_TOO_OLD=15

fail() {
    echo "$1"
    exit 1
}

unpack() {
    if command -v unzip > /dev/null; then
        unzip -o -q "$1" -d "$2"
    elif command -v python3 > /dev/null; then
        python3 -I -m zipfile -e "$1" "$2"
    elif command -v bsdtar > /dev/null; then
        bsdtar -x -f "$1" -C "$2"
    elif command -v busybox > /dev/null; then
        busybox unzip -o -q "$1" -d "$2"
    else
        fail "Nothing here can unpack a zip file: install unzip, then press Update again."
    fi
}

clean_up() {
    rm -rf "$PACKAGE" "$UNPACKED" "$PROGRAM.new"
}

install_build() {
    # One release in the portal's list. Quotes inside the notes are escaped there, so no text of
    # the notes can look like this.
    local release='"id":"[0-9a-f-]+","product":"server","channel":"'$CHANNEL'","platform":"'$PLATFORM'","version":"[0-9]+","file_name":"[^"]*","size":[0-9]+,"sha256":"[0-9a-f]{64}"'
    local list found build id expected answer link actual
    if [ "$WANTED" = "latest" ]; then
        list=$(curl -fsSL "$PORTAL/downloads?channel=$CHANNEL") \
            || fail "The portal could not be reached; nothing was installed."
        # The highest build number: the version is the 20th piece between quotes.
        found=$(echo "$list" | grep -oE "$release" | sort -t '"' -k 20,20n | tail -n 1) || true
    else
        list=$(curl -fsSL "$PORTAL/downloads/history?product=server&channel=$CHANNEL&platform=$PLATFORM") \
            || fail "The portal could not be reached; nothing was installed."
        found=$(echo "$list" | grep -oE "$release" | grep -F "\"version\":\"$WANTED\"" | head -n 1) || true
    fi
    [ -n "$found" ] || fail "No ROME VI server build '$WANTED' for Linux on the release channel."
    id=$(echo "$found" | cut -d '"' -f 4)
    build=$(echo "$found" | cut -d '"' -f 20)
    [ "$build" -gt "$LAST_TOO_OLD" ] \
        || fail "Build $build is too old for AMP: it needs a build newer than $LAST_TOO_OLD. Nothing was installed."
    expected=$(echo "$found" | grep -oE '[0-9a-f]{64}')
    echo "Installing ROME VI server build $build"

    # The package: the portal gives a short-lived link to it.
    answer=$(curl -fsSL "$PORTAL/downloads/$id") || fail "The portal gave no download link."
    link=$(echo "$answer" | grep -oE '"url":"[^"]+"' | head -n 1 | cut -d '"' -f 4 | sed 's/\\u0026/\&/g; s/\\//g') || true
    case "$link" in
        https://*) ;;
        /*) link="${PORTAL%/api/v1}$link" ;;
        *) fail "The portal gave no usable download link." ;;
    esac
    curl -fsSL -o "$PACKAGE" "$link" || fail "The download failed; nothing was installed."
    actual=$(sha256sum "$PACKAGE" | cut -d ' ' -f 1)
    [ "$actual" = "$expected" ] \
        || fail "The download does not match its checksum; nothing was installed."

    # The package holds the program, its licenses, the starter files' examples and the example
    # resources; none of the owner's .toml files and no db. The program comes last: while it is
    # not there, the next Update installs again.
    mkdir -p "$UNPACKED"
    unpack "$PACKAGE" "$UNPACKED"
    mv -f "$UNPACKED/$PROGRAM" "$PROGRAM.new"
    chmod +x "$PROGRAM.new"
    cp -R "$UNPACKED/." .
    mv -f "$PROGRAM.new" "$PROGRAM"
    echo "Done. ROME VI server build $build is installed."
}

[[ "$WANTED" =~ ^(latest|[0-9]{1,9})$ ]] \
    || fail "Server build is \"latest\" or a build number such as 20, not '$WANTED'."

mkdir -p "$FOLDER"
cd "$FOLDER"
trap clean_up EXIT
clean_up

if [ -f "$PROGRAM" ] && [ "$AGAIN" != "yes" ]; then
    echo "ROME VI server is installed. It installs newer builds by itself each time it starts."
else
    install_build
fi

mkdir -p resources db updates
# AMP leaves a folder with this file out of its backups: updates/ holds only programs.
[ -e updates/.backupExclude ] || : > updates/.backupExclude
# The starter files and the resource that spawns players: `init` never writes over what is there.
if [ ! -f server.toml ] || [ ! -f permissions.toml ] || [ ! -f secrets.toml ]; then
    "./$PROGRAM" init --directory . || fail "The starter files could not be written."
fi
# Only the user AMP runs as may read the license key and the passwords.
chmod 600 secrets.toml
