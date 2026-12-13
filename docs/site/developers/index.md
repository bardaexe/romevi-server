---
title: How a ROME VI resource works
description: The model a script developer works in, in one page, before the first line of code.
audience: developers
order: 1
section: Getting started
---

# How a ROME VI resource works

A ROME VI resource is **one program, and it runs on the server.** That one sentence is the
difference from FiveM, and everything else in these guides follows from it.

## One program, on the server

On FiveM a resource is two programs: a client script inside every player's game, which calls
natives, draws, reads keys and owns what it creates; and a server script it talks to with
events.

On ROME VI there is only the server script. It decides and does everything. When something
has to happen in a player's game, the server script **tells that game** to do it:

| To do this in a player's game | The server script calls |
| --- | --- |
| Put the player somewhere | [`SpawnPlayer(player, x, y, z, heading)`](ref:function/SpawnPlayer), [`SetEntityCoords(player, x, y, z)`](ref:function/SetEntityCoords) |
| Run a game native | [`InvokeNative(player, 'SET_ENTITY_HEALTH', ped, 200)`](ref:function/InvokeNative) |
| Show a page (HUD, menu, shop) | [`SendNUIMessage(player, data)`](ref:function/SendNUIMessage) |
| Run something every frame there (read a key, feed a HUD) | An [in-game function](in-game-functions.md): Lua the server script writes, run in that game |
| Create a car everyone sees | [`CreateVehicle(model, x, y, z, heading)`](ref:function/CreateVehicle): the server owns it |

## The server owns the world

The server keeps every shared thing: players, vehicles, peds, objects, doors and pickups. It
decides who sits where, what a hit does, when someone dies. Players' games do the physics
and show the result: each game simulates its own player, the car its player drives, and
whatever else the server hands it.

So your script never asks "which client owns this entity?". It asks the server, which
always knows.

The server can also keep several worlds side by side: [routing buckets](routing-buckets.md),
each with its own players, entities, streets, time and weather.

## Players' games run nothing on their own

What a resource sends to players is its **page** (HTML, CSS, JavaScript, drawn over the game)
and its **in-game functions** (Lua it wrote, run when and as long as the server says). Both
are for showing and for what must happen every frame. Neither decides anything: whatever
comes back from a player's game is that player's word, and a cheater controls their game.

That is the point. Money, items, permissions and positions are decided where the player
cannot reach.

## How a player reaches your script

With no client script, a player's actions reach the server through:

- a **command**, typed in a chat resource and run as that player ([Commands](commands.md));
- a **key mapping**, which raises a server event when the player presses a key
  ([`RegisterKeyMapping`](ref:function/RegisterKeyMapping));
- a **page callback**, when the player clicks something on your page ([Pages](pages.md));
- a **report** from an in-game function ([In-game functions](in-game-functions.md));
- the **server's own events**: the player joined, spawned, was hurt, got in a car, picked
  something up ([Events](events.md)).

## The language

Server scripts are standard **Lua 5.4**, in a sandbox: no files, no `require`, and no network
but [HTTP requests](server-scripts.md#http-requests).
FiveM's CfxLua extras (backtick hashes, `+=`, `?.`) are not available in ROME VI resources.
JavaScript and C# resources are not supported.

## What is the same as FiveM

A lot: `RegisterCommand`, `AddEventHandler`, `TriggerEvent`, `exports`, `CreateThread`,
`Wait`, `SetTimeout`, `GetPlayers`, `GetPlayerName`, ACEs, `SetResourceKvp`,
`MySQL.query.await`, `vector3`, `json`. NUI pages are written exactly as for FiveM. Many
function names follow FiveM's, with the player as the first argument where FiveM's ran on the
client.

## Game names are GTA VI's

Natives, models, weapons, animations and coordinates are **GTA VI's own**. Many natives share
a name with GTA V's, and some of those take other arguments. ROME VI never translates GTA V
names or hashes into GTA VI's: look every name up in the reference.

## Where to go next

1. [Your first resource](first-resource.md), step by step.
2. [The manifest](manifest.md) and [server scripts](server-scripts.md).
3. If you have FiveM resources: [Porting from FiveM](porting.md).
4. To greet players by the name they chose: [Player profiles](player-profiles.md).
