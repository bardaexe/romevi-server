---
title: Events
description: Handle the server's events, send your own between resources, and refuse what the server asks about.
audience: developers
order: 5
section: Scripting
---

# Events

Events are how the server tells your script that something happened, and how resources talk
to each other. They work as on FiveM, on the server.

## Handling an event

```lua
AddEventHandler('romevi:playerDied', function(death)
    local player = source
    print(('%s died'):format(GetPlayerName(player)))
end)
```

- [`AddEventHandler(name, fn)`](ref:function/AddEventHandler) adds a handler. Every handler of
  every resource for that name runs.
- `source` is the player the event is about, or `0` when it is about no player. Copy it into
  a local at once: it changes with every event.
- The event's data comes as the handler's arguments. Tables arrive as Lua tables; a list
  arrives 1-indexed (`position[1]`, `position[2]`, `position[3]`). A missing value is `nil`, at
  any depth: `if death.killer then` is false when no player killed them. The same holds for
  page callbacks, exports and natives' answers.
- A handler cannot `Wait`. Start a thread with `CreateThread` inside it to wait.

## Events of your own

[`TriggerEvent(name, ...)`](ref:function/TriggerEvent) raises an event for every resource's
handlers on the server:

```lua
-- In the resource `jobs`:
TriggerEvent('jobs:changed', player, 'taxi')
```

```lua
-- In any resource:
AddEventHandler('jobs:changed', function(player, job)
    print(('%s is now a %s driver'):format(GetPlayerName(player), job))
end)
```

- The event is queued: its handlers run after your code returns, not inside the call.
- Arguments travel as JSON: tables, strings, numbers, booleans. A function cannot be passed.
- Name your events `<resource>:<what>`. Names starting `romevi:` belong to the server.

## Refusing what the server asks

Some server events announce something that has not happened yet, and let resources say no.
Call [`CancelEvent()`](ref:function/CancelEvent) in the handler to refuse:

```lua
-- No cars from the streets may be brought in near the spawn.
local SPAWN, RADIUS = vector3(-1020.0, -2730.0, 20.0), 30.0

AddEventHandler('romevi:vehicleProposed', function(proposal)
    local at = vector3(proposal.position[1], proposal.position[2], proposal.position[3])
    if #(at - SPAWN) < RADIUS then
        CancelEvent()
    end
end)
```

[`WasEventCanceled()`](ref:function/WasEventCanceled) tells a later handler whether an earlier
one refused. The events that can be refused:

| Event | What a refusal does |
| --- | --- |
| [`romevi:vehicleProposed`](ref:event/romevi:vehicleProposed) | A car from the streets stays the player's own, not shared |
| [`romevi:enteringVehicle`](ref:event/romevi:enteringVehicle) | The player does not get the seat |
| [`romevi:pickingUp`](ref:event/romevi:pickingUp) | The player does not get the pickup |
| [`romevi:streetEntity`](ref:event/romevi:streetEntity) | A pedestrian or car of a game's population is not shared; the game that proposed it deletes it, so nobody sees it |

The server asks and waits for every resource's answer, so keep these handlers short.

## Player and resource events

| Event | `source` | Arguments | When |
| --- | --- | --- | --- |
| [`playerJoining`](ref:event/playerJoining) | the player | none | A player joined, or reconnected. They are hidden until a resource spawns them |
| [`romevi:playerSpawned`](ref:event/romevi:playerSpawned) | the player | the spawn's token | Their game carried out `SpawnPlayer`; others see them now |
| [`playerDropped`](ref:event/playerDropped) | the player | `'disconnected'` or `'reconnected'` | They left, or their game reconnected (a `playerJoining` follows) |
| [`onResourceStart`](ref:event/onResourceStart) | `0` | the resource's name | A resource started |
| [`onResourceStop`](ref:event/onResourceStop) | `0` | the resource's name | A resource is stopping |
| [`romevi:commandReply`](ref:event/romevi:commandReply) | | the player, the text | The server's answer to a command a player ran (see [Commands](commands.md)) |

Clean up per-player state on `playerDropped`:

```lua
local cart = {}   -- player id -> items in their cart

AddEventHandler('playerDropped', function()
    cart[source] = nil
end)
```

A reconnect gives the player the same id, with `playerDropped` and then `playerJoining`.
Their in-game functions and page state start again; spawn them again too.

## The shared world's events

Each topic has its own page with the events' data. A summary:

| Topic | Events |
| --- | --- |
| [Fights](fights.md) | `romevi:playerDamaged`, `romevi:playerDied` |
| [Vehicles](vehicles.md) | `romevi:vehicleProposed`, `romevi:enteringVehicle`, `romevi:enteredVehicle`, `romevi:leftVehicle`, `romevi:vehicleDestroyed` |
| [Peds and objects](peds-and-objects.md) | `romevi:pedDamaged`, `romevi:pedDied`, `romevi:pedTaskEnded`, `romevi:pedLeftVehicle`, `romevi:pickingUp`, `romevi:pickupCollected`, `romevi:pickupRespawned` |
| Every entity | `romevi:entityCreated`, `romevi:entityRemoved`, `romevi:entitySimulatorChanged` |
| [Explosions and fire](explosions-and-fire.md) | `romevi:explosion`, `romevi:projectile`, `romevi:fire` |
| [Streets](streets.md) | `romevi:streetEntity` |
| [Routing buckets](routing-buckets.md) | `routingBucketClosed` |

## Keys and page callbacks

Two more ways a player's action becomes a server event:

- [`RegisterKeyMapping(name, description, 'keyboard', key)`](ref:function/RegisterKeyMapping)
  raises the event `name` when a player presses the key, with `source` the player. A name
  starting `+` raises `+name` on press and `-name` on release.
- A page callback registered with [`RegisterNUICallback`](ref:function/RegisterNUICallback)
  runs when the player's page calls it. See [Pages](pages.md).

```lua
RegisterKeyMapping('+radio', 'Talk on the radio', 'keyboard', 'CAPITAL')
AddEventHandler('+radio', function() print(GetPlayerName(source) .. ' keys the radio') end)
AddEventHandler('-radio', function() print(GetPlayerName(source) .. ' lets go') end)
```

## Net events

On FiveM, client scripts send events to the server with `TriggerServerEvent`, and the server
accepts them with `RegisterNetEvent`. ROME VI resources have no client scripts, so they have
no net events. `RegisterNetEvent` and `TriggerClientEvent` exist only to talk to the legacy
client scripts of a resource being ported (see [Porting](porting.md)). A game may send at
most 20 such events a second.
