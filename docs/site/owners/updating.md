---
title: Updating, builds and channels
description: How server builds are numbered, which game builds can join which servers, and how to update.
audience: owners
order: 8
section: Running a server
---

# Updating, builds and channels

## Server builds

The server is published on the portal's **Downloads** page as numbered builds: Build 1,
Build 2, Build 3, and so on. A higher number is newer. Windows and Linux get the same number;
now and then one system's package appears a little after the other's.

Server builds are published on the **release** channel.

## Updating the server

1. Download the newest server build for your system from **Downloads**.
2. Stop the server (`quit` on the console, or `sudo systemctl stop romevi`).
3. Replace the `romevi-server` program (`romevi-server.exe` on Windows) with the new one.
   On Linux, `chmod +x romevi-server` again.
4. Start the server.

Your `server.cfg`, `permissions.cfg`, `resources` and `db` stay as they are. No database
reset is needed between builds unless a build's notes say otherwise.

The package also carries new example resources and documentation. Copy those over if you
want them; nothing makes you.

## Players' game builds and channels

Players run a **game build** from one of four channels in the launcher:

| Channel | For |
| --- | --- |
| Release | Everyone: the tested build |
| Beta | Players who want the next release early |
| Alpha | Testers. Expect problems |
| Dev | The ROME VI team only |

Game builds are numbered too ("Build 12" on the Downloads page).

## Which games can join which servers

A game and a server talk only when both speak the same **protocol**: the version of the
conversation between them. This server build speaks protocol 15. A game of another protocol,
older or newer, is refused when it joins, and the player is told the protocol does not match.

In practice:

- Keep your server on the newest build. A new protocol usually arrives in the server and in
  the game builds together.
- When the channels move to a new protocol at different times, players on Release and on Beta
  may for a while be able to join different servers. A server cannot speak two protocols at
  once.
- The launcher's server list does not show a server's version.

## Telling your players

The launcher keeps itself and its game builds up to date, so most players never need to do
anything. If players report they cannot join after an update, check that your server is on
the newest build first.
