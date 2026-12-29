---
title: What ROME VI is
description: How a ROME VI server works, what it needs, and where its data lives.
audience: owners
order: 1
section: Getting started
---

# What ROME VI is

ROME VI is a multiplayer platform for GTA VI. A ROME VI server is one program,
`romevi-server`, that you run on your own PC or on a rented machine. Players find it in the
ROME VI launcher's server list and join it with their own copy of the game.

A server has one mode: **free roam**. Players join, up to your player limit, and move around
the map. Everything else comes from the **resources** you add: spawn points, chat, jobs,
money, game modes. The server has no game mode, no chat and no framework built in.

## What you need

- A machine running Windows or Linux (64-bit) that players can reach over the internet.
- A ROME VI portal account at `https://portal.romevi.net`.
- A **license key** for your server, made on the portal. A server does not start without one.
- One UDP port open to the internet (the examples use 46060). Nothing listens on TCP.

No game files are needed on the server. The server never runs the game.

## The server owns everything

The most important idea in ROME VI is simple: **the server decides, and players' games carry
out its orders.**

- Your resources run on the server, and only there. Players are never sent your scripts or
  your databases.
- The server keeps the list of what exists in the world: players, vehicles, peds, objects,
  doors, pickups. It decides who sits in which seat, how much damage a hit does, and when a
  player is dead.
- When something must happen in a player's game (move here, show this page, run this game
  function), the server tells that game to do it.
- Players' games do the physics. Each game simulates its own player, the car its player
  drives, and whatever else the server gives it. The other games show copies.

A resource's scripts never leave the server, so a player cannot read or change them.

## A server at a glance

| What | How it is on ROME VI |
| --- | --- |
| Resources | Folders of scripts written in Pluto (a superset of Lua), each with a `manifest.toml`; see [Resources](resources.md) |
| Where scripts run | On the server only |
| What players' games get | A resource's page (HTML, CSS, JavaScript, images), and the short in-game functions the server runs in their game |
| Entities | The server owns every shared vehicle, ped and object |
| Pages | A page talks to its resource's script on the server |
| Data | A built-in SQLite database; no database server to set up |
| Game assets | Resources stream no game assets: no maps, cars, clothes or loading screens |
| Players' identity | One identity: the player's ROME VI portal account |
| Chat | None until you add a chat resource |
| Configuration | `server.toml`: the resources to start, `[category]` folders and ACE permissions among its settings, checked in your editor as you type |
| Server key | A license key from the ROME VI portal |

## Where your data lives

Every server owns its own world and its own database, in the `db` folder beside
`server.toml`:

| File | Holds |
| --- | --- |
| `db/profiles.redb` | Player profiles, sign-in keys, bans |
| `db/world.sqlite` | The shared world's clock and weather |
| `db/framework.sqlite` | What your resources save (characters, money, key-value data); their tables can be in MySQL, MariaDB or PostgreSQL instead |
| `db/files/` | Your resources' own files (maps, saved layouts), a folder each |

The server makes a backup of all of it every day: [Databases and backups](databases-and-backups.md).

### When the disk is slow

Players never wait for your disk. Profiles, bans, money, kept looks and saved player data are held
in memory and written to their files right behind each change, in order. When another program keeps
the disk busy, the console says so once, names the file and how long the save has taken, and says
when it is saved again.

- A server that stops (`quit`, Ctrl+C, an update) saves everything first, however long that takes.
  So does one whose window you close, or whose Windows signs out or shuts down, but Windows ends it
  after about 5 seconds.
- A server that is killed or crashes loses only what was not written yet: usually the last
  fraction of a second, with a disk that stands still everything since it stopped answering. The
  files stay whole.
- What resources save with `Storage` and `Database` survives a crash of the server. A PC that loses
  power may lose the last minute of it.
- Change these files only while the server is stopped: a running server does not read them again.

A player's characters and money on your server are yours. They are not shared with other
servers, and they never touch the player's single-player saves.

## Players, accounts and the launcher

Every player signs in with a ROME VI portal account, through the launcher. The launcher asks
the portal for a short-lived join ticket for your server, and your server checks it. The ticket
says only which account it is: your server asks the portal itself for the player's username, nickname
and picture, so it must reach `https://portal.romevi.net` while it runs. Your
server never sees a password. There is no shared server password: if your server is listed,
any signed-in player can join while there is room.

Players need the launcher open while they play. When the launcher closes, the player leaves
your server.

Players can switch to your server from another one with the launcher's **Switch** button; they
arrive as on any join, with nothing of the other server left in their game. There is nothing
to set for it.

## Telemetry

While someone plays on your server, their game records what their player does and sends it straight
to ROME VI. **You cannot turn this off, and neither can your players.**
[What is recorded](server-toml.md#telemetry) lists it. It never passes through your server, and you
cannot read it, change it or add to it.

## What is not finished

The server and the game client both have the shared world built: shared vehicles, fights
judged by the server, explosions and fire, peds and objects, and shared street traffic.
Much of that **has not been tried in the game yet**. The guides say where. A server that
builds and starts is not proof that every feature works in play.

## Next steps

1. [Install and run a server](install.md), [run it in Docker](docker.md), or on a hosting
   panel: [Pterodactyl](pterodactyl.md) or [AMP](amp.md).
2. [Learn server.toml](server-toml.md).
3. [Add resources](resources.md) and [set permissions](permissions.md).
