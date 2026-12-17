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

The package also carries new example resources. Copy those over if you want them; nothing
makes you.

## What changed in this build

This build speaks **protocol 20**. It adds the game systems to what the server tells every game:
the phone, the weapon, emote and character wheels, the stunt jumps, the collectibles' and photo
ops' icons, the police and the rest, each a switch in `server.cfg` (see
[Game systems](server-cfg.md#game-systems)). Their defaults keep the game as it was, except the
story's character wheel, which is off; and `activities off` (the default) now also takes the
activities' icons off the map.

It also adds players' own characters: the server can make a player a person of their own (a
face, a body, clothes), and a **character screen** is built in, where a new player chooses
theirs before the first spawn. It is on unless you set `set character_creator off`; see
[Players' characters](characters.md).

Players need a game build made for protocol 20: a game of
protocol 19 cannot join this server, and a protocol 20 game cannot join an older server. See
[Which games can join which servers](#which-games-can-join-which-servers).

Protocol 19, the build before, sends the server's orders to a player's game (a spawn, a
teleport, damage, the time and weather...) in a compact form of their own instead of as named
messages. Players notice nothing of it.

Your files keep working:

- `server.cfg` and `permissions.cfg` load exactly as before. Lines that are gone still get the
  same note or warning as before (`endpoint_add_tcp`, `sets`, `set world_population`,
  `set master_directory`, `sv_description` and the others): see
  [Lines that are gone](server-cfg.md#lines-that-are-gone).
- Resources need no change: their Lua and their `manifest.lua` work as they are. Their
  authors find the details in [Moving to protocol 20](../developers/migrating.md).
- No database needs a reset.

What changed for you is on the console. `server.cfg` and the console now share one list of
commands, so three console commands took their `server.cfg` names:

| Earlier builds | This build |
| --- | --- |
| `hostname <name>` | `sv_hostname <name>` |
| `maxclients <n>` | `sv_maxclients <n>` |
| `voice_radius <m>` | `set voice_radius <m>` |

What follows from that:

- **Permissions.** An ACE for one of the old commands names the new one now:
  `command.hostname` is `command.sv_hostname`, `command.maxclients` is `command.sv_maxclients`,
  and changing the voice radius needs `command.set`. Rename them in `permissions.cfg` if you
  gave someone, or a resource, these commands. Admins in `group.admin` may run every command
  and need nothing.
- **`set hostname` and `set maxclients`** only make variables for resources now, and change
  nothing about the server. Use `sv_hostname` and `sv_maxclients`.
- **Lines read at start only** (the license key, `endpoint_add_udp`, `add_blocked_name`, the
  world's weather) are refused on the console, with a note to change them in `server.cfg` and
  restart. Earlier builds took `set` of one of them as a variable that did nothing.
- **`romevi-server inspect --name`** is gone: the option did nothing, and is now refused. Run
  `romevi-server inspect --server <ip:port>` without it.
- A resource that ran `hostname` or `maxclients` with `Command.Run` needs the new names. Tell
  its author.

## This version listens on one UDP port

Servers of this version speak protocol 20: everything (players' games, their launchers, voice
and the portal's check) goes over one **UDP** port. Nothing listens on TCP any more. When you
update a server from an earlier version:

1. Update the server program as above. Keep `server.cfg` and the `db` folder: `db` holds the
   server key the portal lists and players' games check.
2. Make sure **UDP** on the server's port is open in the system firewall, the router (port
   forwarding) and your provider's firewall. If you opened TCP and UDP as the guide said
   before, nothing changes; the TCP rule can go.
3. Rename `endpoint_add_tcp` to `endpoint_add_udp` in `server.cfg`. Until you do, the server
   reads the old line as the UDP address and says so at start.
4. Check your server's page on the portal: it shows whether the portal reached the server.
   **Not reachable** with `no answer on UDP` means the UDP port is not open yet.

Players need nothing but an up-to-date launcher and game build.

## This version has a new scripting API

This version of ROME VI has a new scripting API: the way resources are written changed
completely. Resources written for the old one must be updated by their authors. You cannot
fix them with a setting, and the server does not run them as they are.

Such a resource either does not start, or starts and stops with errors. The console reports
it under the `resource` and `script` topics, with the file and line:

- In its manifest: `manifest.lua:<line>: unknown key '<key>'`, or a key that is no more
  naming what took its place, such as `manifest.lua:2: 'server_scripts' is now 'scripts'`.
- In its scripts: `attempt to call a nil value (global '<name>')`, when it starts or the
  first time a player does something that runs the old code.

`resources` on the console lists every resource that did not start, with its reason.
[Troubleshooting](troubleshooting.md#a-resource-does-not-start) explains each message.

Before you update a server that runs resources you did not write, ask their authors for
versions written for this API. Keep the old server build and its `resources` folder until
they are ready.

This version's session protocol is 20 (see below): players need this version's game client
to join, and a server of this version does not talk to older clients, nor this version's
clients to older servers.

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
conversation between them. This server build speaks protocol 20, so it needs a game build of
protocol 20 as well: protocol 19 games cannot join it, nor can this build's games join a protocol
19 server. A game of another protocol, older or newer, is refused when it joins, and the player
is told the protocol does not match.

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
