---
title: What ROME VI is
description: How a ROME VI server works, and how its model differs from FiveM's.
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
- One TCP port and one UDP port open to the internet (the examples use 46060 for both).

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

This is why ROME VI has **no client scripts**. On FiveM a resource is two programs: a client
script inside every player's game, and a server script. Anything in the client script can be
read and changed by the player. On ROME VI that half does not exist, so there is nothing in a
player's game for a cheater to change.

## How it differs from FiveM

| On FiveM | On ROME VI |
| --- | --- |
| Resources have client and server scripts | Resources have server scripts only. A legacy mode runs FiveM client scripts while you port them |
| `fxmanifest.lua` | `manifest.lua`, with the same words |
| Lua, JavaScript, C# | Lua 5.4 only |
| A client script calls game natives | The server script runs natives in a player's game: `InvokeNative(player, ...)` |
| Client scripts own the entities they create | The server owns every shared entity |
| NUI pages talk to the client script | NUI pages talk to the **server** script |
| oxmysql and a MySQL server | A built-in SQLite database, with oxmysql's `MySQL.query` and friends |
| Streamed maps, cars, clothes, loading screens | Not available: resources stream no game assets |
| Steam, Rockstar or Discord identifiers | One identity: the player's ROME VI portal account |
| A built-in chat resource is usual | No chat at all until you add one |
| `server.cfg`, `ensure`, `[category]` folders, ACEs | The same, and they work the same way |
| Server key from Cfx.re Keymaster | License key from the ROME VI portal |

## Where your data lives

Every server owns its own world and its own database, in the `db` folder beside
`server.cfg`:

| File | Holds |
| --- | --- |
| `db/profiles.redb` | Player profiles, sign-in keys, bans |
| `db/world.sqlite` | The shared world's clock and weather |
| `db/framework.sqlite` | What your resources save (characters, money, key-value data) |

A player's characters and money on your server are yours. They are not shared with other
servers, and they never touch the player's single-player saves.

## Players, accounts and the launcher

Every player signs in with a ROME VI portal account, through the launcher. The launcher asks
the portal for a short-lived join ticket for your server, and your server checks it. Your
server never sees a password. There is no shared server password: if your server is listed,
any signed-in player can join while there is room.

Players need the launcher open while they play. When the launcher closes, the player leaves
your server.

## Telemetry

Each player's game records what the player does (positions, actions, shots, your server's
orders) and sends it straight to the ROME VI portal, where it is kept for 90 days for future
anti-cheat work. It never passes through your server, and you cannot read it. You can turn it
off for your server with [`set telemetry off`](server-cfg.md#telemetry), and each player can
turn it off for themselves in their launcher; it needs both.

## What is not finished

The server and the game client both have the shared world built: shared vehicles, fights
judged by the server, explosions and fire, peds and objects, and shared street traffic.
Much of that **has not been tried in the game yet**. The guides say where. A server that
builds and starts is not proof that every feature works in play.

## Next steps

1. [Install and run a server](install.md).
2. [Learn server.cfg](server-cfg.md).
3. [Add resources](resources.md) and [set permissions](permissions.md).
