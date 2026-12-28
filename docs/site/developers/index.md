---
title: How a ROME VI resource works
description: What a resource is, what runs where, and where to start, before the first line of code.
audience: developers
order: 1
section: Getting started
---

# How a ROME VI resource works

A ROME VI resource is a folder with a `manifest.toml` and scripts. It is **one program, and
it runs on the server.** Everything else in these guides follows from that.

## What runs where

| Part | Where it runs | What it is for |
| --- | --- | --- |
| Server scripts | On the server | Everything that decides: who spawns where, what a command does, what a player owns. Every resource has them, named in the manifest's [`scripts`](ref:manifest/scripts). See [Server scripts](server-scripts.md). |
| In-game functions | In a player's game, while the server script says | What must happen every frame in that game: read a key, feed a HUD, call the game's natives. Written in the server script with [`InGameFunction`](ref:class/InGameFunction) and run with [`fn:Run`](ref:method/InGameFunction:Run). See [In-game functions](in-game-functions.md). |
| A page | In a player's game, over the picture | HTML, CSS and JavaScript: a HUD, a menu, a shop. Named by [`ui_page`](ref:manifest/ui_page). See [Pages](pages.md). |

The server script is where the resource starts and where it decides. When something has to
happen in a player's game, the server script tells that game:

| To do this in a player's game | The server script calls |
| --- | --- |
| Put the player in the world | [`player:Spawn(position)`](ref:method/Player:Spawn) |
| Move them | [`player:SetPosition(position)`](ref:method/Player:SetPosition) |
| Run one of the game's natives | [`player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)`](ref:property/Player.Native) |
| Show something on their page | [`Nui.Send(player, data)`](ref:function/Nui.Send) |
| Run code there every frame | [`fn:Run(player)`](ref:method/InGameFunction:Run) of an in-game function |
| Make a car everyone sees | [`Vehicle.Create('airbus', position)`](ref:function/Vehicle.Create): the server keeps it |

```lua
Player.OnJoining(function(player)
    player:Spawn(Vector3(-990.0, -2700.0, 20.0), 90.0)
end)
```

## The server owns the world

The server keeps every shared thing: players, vehicles, peds, objects, doors and pickups. It
decides who sits where, what a hit does and when someone dies. Players' games do the physics
and show the result: each game simulates its own player, the car its player drives, and what
else the server hands it.

So a script never asks which game owns something. It asks the server, which always knows:
[`vehicle:GetPosition()`](ref:method/Entity:GetPosition), [`player:GetHealth()`](ref:method/Player:GetHealth),
[`player:GetVehicle()`](ref:method/Player:GetVehicle).

The server can also keep several worlds side by side: [routing buckets](routing-buckets.md),
each with its own players, entities, streets, time and weather.

## Players' games decide nothing

What a resource sends to players is its page and its in-game functions. Both are for showing
and for what must happen every frame. Neither decides anything: whatever comes back from a
player's game is that player's word, and a cheater controls their own game.

Money, items, permissions and positions are decided on the server, where the player cannot
reach. [Security](security.md) says what to check.

## How a player reaches a script

A player has no script of their own. What they do reaches the server through:

| Way | What the script uses |
| --- | --- |
| A command, typed in a chat resource or the console | [`Command.Register`](ref:function/Command.Register). See [Commands](commands.md). |
| A key | [`Key.OnPressed`](ref:hook/Key.OnPressed) and [`Key.OnReleased`](ref:hook/Key.OnReleased): the server hears the key in every player's game. |
| A click on the resource's page | The page's [`Nui.call`](ref:page/call), heard by [`Nui.OnCallback`](ref:hook/Nui.OnCallback). See [Pages](pages.md). |
| A report from an in-game function | [`Server.Report`](ref:function/Server.Report@ingame) in the game, heard by [`task:OnReport`](ref:method/Task:OnReport). |
| The server's own hooks | The player joined, spawned, was hurt, got in a car, picked something up: [`Player.OnSpawned`](ref:hook/Player.OnSpawned), [`Vehicle.OnEntered`](ref:hook/Vehicle.OnEntered), [`Pickup.OnCollected`](ref:hook/Pickup.OnCollected) and the others. See [Events](events.md). |

```lua
Key.OnPressed('E', function(player)
    print(player.Name, 'pressed E')
end)
```

## The language

Scripts are **Pluto**, a superset of Lua 5.5 ([the language](pluto.md)), in a sandbox: no files but
the resource's own, and no network but [HTTP requests](http.md). The API is classes and groups
(`Player`, `Vehicle`, `Timer`, `Http`), and the game's natives by domain. [The API at a
glance](api-overview.md) has the rules in one page; [Server scripts](server-scripts.md) has the
sandbox and its limits.

Only Pluto, and so Lua, runs on the server. A page is ordinary HTML and JavaScript.

## Game names are GTA VI's

Natives, models, weapons, animations and positions are **GTA VI's own**. Many natives share a
name with natives of the game before it, and some of those take other arguments. ROME VI never
translates names or hashes from another game into GTA VI's: look every name up in the
reference.

## Where to start

1. [Your first resource](first-resource.md), step by step.
2. [The API at a glance](api-overview.md): how names, objects, errors and waiting work.
3. [The manifest](manifest.md) and [server scripts](server-scripts.md).
4. [Threads and timers](threads-and-timers.md): waiting, repeating and promises.
5. [Players](players.md), then the rest of the shared world.

You have resources for another multiplayer platform? [Porting from another
platform](porting-overview.md) has a guide for each.
