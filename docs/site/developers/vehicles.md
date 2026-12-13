---
title: Vehicles
description: Shared vehicles: creating them, seats, locks, who simulates them, refusing cars and seats, and keeping cars across restarts.
audience: developers
order: 12
section: The shared world
---

# Vehicles

Vehicles are shared. Everyone sees the same car in the same place; its driver's game drives
it; and the server decides who sits where. Your resources create, delete, lock and move
vehicles, and may refuse a seat or a car.

Shared vehicles are built on the server and in the game client, and **not tried in the game
yet**.

## What the server keeps

For each vehicle: an id (from 1048576, so never a player's), its model, where it is and how it
is, who sits in which seat, and which player's game simulates it.

- **The driver's game simulates it.** The others show a copy that follows it.
- When the driver gets out, their game keeps it until they are 200 m away or gone. Then the
  nearest player within 150 m takes it, or nobody, and it rests where it is.
- Each game hears of the vehicles within 250 m of its player. A vehicle at rest costs nothing
  on the network.
- Collisions are the game's: shared cars crash into each other and into players.

## How a vehicle comes into the world

1. **A resource creates it** with [`CreateVehicle`](ref:function/CreateVehicle).
2. **A player drives off in a car from the streets.** Their game proposes it, and the server
   accepts unless a resource refuses. A player brings in at most 4 at a time; the server keeps
   at most 4096 entities in all.

```lua
local CAR = 'banshee'   -- GTA VI's model name; GetModelKey('banshee') is its key

RegisterCommand('car', function(player)
    local at = GetEntityCoords(player)
    if not at then return end
    local ok, vehicle = pcall(CreateVehicle, CAR, at.x + 3.0, at.y, at.z, 0.0)
    if not ok then return print('no car: ' .. vehicle) end
    SetPedIntoVehicle(player, vehicle, -1)
end, true)
```

`model` is the model's **name** (`'banshee'`) or its **64-bit model key**: the number
[`GetModelKey(name)`](ref:function/GetModelKey) gives, [`romevi:entityCreated`](ref:event/romevi:entityCreated)
reports for cars players bring in, and `GetEntityModel` gives. A key is a Lua integer with all 64
bits, often negative: compare keys with `==`. `GetHashKey('banshee')` is **not** a model key: it
is the name's 32-bit hash, and a car of it is no car the game has. `CreateVehicle` raises an
error when the server is full or the state is not valid, so wrap it in `pcall` where that can
happen.

## Seats

A seat is asked for by the player's game and given by the server. It must be free, the doors
unlocked, the player within 10 m, and no resource may refuse it. Seat `-1` is the driver's,
`0` and up the passengers'.

| Function | What it does |
| --- | --- |
| [`GetPedInVehicleSeat(vehicle, seat)`](ref:function/GetPedInVehicleSeat) | The player in that seat, or `0` |
| [`GetVehiclePedIsIn(player)`](ref:function/GetVehiclePedIsIn), [`GetPedVehicleSeat(player)`](ref:function/GetPedVehicleSeat) | The vehicle the player sits in (`0` for none), and the seat |
| [`SetPedIntoVehicle(player, vehicle, seat)`](ref:function/SetPedIntoVehicle) | Seats the player there; whoever had the seat is put out. Their game does it |
| [`TaskLeaveVehicle(player, vehicle)`](ref:function/TaskLeaveVehicle) | Takes them out. Their game does it |
| [`SetVehicleDoorsLocked(vehicle, status)`](ref:function/SetVehicleDoorsLocked), [`GetVehicleDoorLockStatus`](ref:function/GetVehicleDoorLockStatus) | `2` locked, `1` (or `0`) unlocked. A locked vehicle's seats are refused to anyone outside it |

## Everything else you can do

| Function | What it does |
| --- | --- |
| [`DeleteEntity(vehicle)`](ref:function/DeleteEntity) | Takes it out of the world; whoever sat in it is out. `false` if there was none |
| [`DoesEntityExist(id)`](ref:function/DoesEntityExist), [`GetAllVehicles()`](ref:function/GetAllVehicles), [`GetEntityType(id)`](ref:function/GetEntityType) | Whether it exists; every vehicle's id; `2` a vehicle, `1` a player, `0` nothing |
| [`GetEntityModel(vehicle)`](ref:function/GetEntityModel) | Its 64-bit model key: `GetEntityModel(car) == GetModelKey('banshee')` |
| [`GetEntityCoords`](ref:function/GetEntityCoords), [`SetEntityCoords(id, x, y, z)`](ref:function/SetEntityCoords) | Where it is; moving it puts it there in every game, its driver's included |
| [`GetEntityHeading`](ref:function/GetEntityHeading), [`SetEntityHeading(vehicle, degrees)`](ref:function/SetEntityHeading) | Its heading, in **degrees** |
| [`GetEntityVelocity`](ref:function/GetEntityVelocity), [`SetEntityVelocity(vehicle, x, y, z)`](ref:function/SetEntityVelocity), [`GetEntitySpeed`](ref:function/GetEntitySpeed) | Velocity in metres a second |
| [`GetVehicleEngineHealth`](ref:function/GetVehicleEngineHealth), [`SetVehicleEngineHealth`](ref:function/SetVehicleEngineHealth) | Engine health, -4000 to 1000 |
| [`GetVehicleBodyHealth`](ref:function/GetVehicleBodyHealth), [`SetVehicleBodyHealth`](ref:function/SetVehicleBodyHealth) | Body health, 0 to 1000 |
| [`GetIsVehicleEngineRunning`](ref:function/GetIsVehicleEngineRunning), [`SetVehicleEngineOn(vehicle, on)`](ref:function/SetVehicleEngineOn) | Its engine |
| [`WreckVehicle(vehicle)`](ref:function/WreckVehicle), [`IsVehicleDestroyed(vehicle)`](ref:function/IsVehicleDestroyed) | Wrecks it (no health, engine off) |
| [`NetworkGetEntityOwner(vehicle)`](ref:function/NetworkGetEntityOwner) | The player whose game simulates it, or `-1` |
| [`GetEntityCreator(vehicle)`](ref:function/GetEntityCreator) | The player who brought it in, or the name of the resource that created it (`nil` for one of the shared streets' own) |
| [`GetEntityPopulationType(entity)`](ref:function/GetEntityPopulationType) | FiveM's numbers: `5` one of the streets' own, `7` made on purpose, `0` none |
| [`SetEntityOrphanMode(vehicle, mode)`](ref:function/SetEntityOrphanMode) | When it leaves the world: see below |

Every change a resource makes is the server's word: the simulating game takes it up, and
reports it made before the change are dropped.

A vehicle's health, and whether it is a wreck, are its simulating game's word: that game's
physics damages it. The server computes no damage to vehicles itself.

Note the units: `SpawnPlayer` takes a heading in radians, `SetEntityHeading` on a vehicle takes
degrees.

## Refusing a car or a seat

Two events let resources say no with [`CancelEvent()`](ref:function/CancelEvent). The player's
game is told why.

```lua
-- Only the owner may sit in a locked car.
local owners = {}   -- vehicle id -> player id

AddEventHandler('romevi:entityCreated', function(created)
    if created.kind == 'vehicle' and type(created.creator) == 'number' then
        owners[created.entity] = created.creator
    end
end)

AddEventHandler('romevi:enteringVehicle', function(entering)
    local owner = owners[entering.vehicle]
    if GetVehicleDoorLockStatus(entering.vehicle) == 2 and owner and owner ~= source then
        CancelEvent()
    end
end)

AddEventHandler('romevi:entityRemoved', function(removed)
    owners[removed.entity] = nil
end)
```

## What you hear

| Event | `source` | Data |
| --- | --- | --- |
| [`romevi:vehicleProposed`](ref:event/romevi:vehicleProposed) | the player | `{model, position, heading}`: a car from the streets their game wants to share. Cancellable |
| [`romevi:enteringVehicle`](ref:event/romevi:enteringVehicle) | the player | `{vehicle, seat}`: they ask for that seat. Cancellable |
| [`romevi:entityCreated`](ref:event/romevi:entityCreated) | the player who brought it in, or `0` | `{entity, kind, model, creator}` |
| [`romevi:enteredVehicle`](ref:event/romevi:enteredVehicle) | the player | `{vehicle, seat, from}`; `from` is the seat they moved from in the same vehicle, if any |
| [`romevi:leftVehicle`](ref:event/romevi:leftVehicle) | the player | `{vehicle, seat}` |
| [`romevi:entitySimulatorChanged`](ref:event/romevi:entitySimulatorChanged) | the new simulator, or `0` | `{entity, simulator, previous, generation}` |
| [`romevi:vehicleDestroyed`](ref:event/romevi:vehicleDestroyed) | `0` | `{vehicle}` |
| [`romevi:entityRemoved`](ref:event/romevi:entityRemoved) | `0` | `{entity, reason}`: `deleted`, `abandoned` or `owner-left` |

`position` in `romevi:vehicleProposed` is a list: `position[1]`, `position[2]`,
`position[3]`.

## When vehicles leave the world

A vehicle nobody sits in, with no player within 300 m, is **abandoned**. After
`vehicle_abandon_seconds` (600 by default; `0` never) it leaves the world.
`SetEntityOrphanMode` changes that per vehicle:

| Mode | Leaves the world |
| --- | --- |
| `0` (default) | When abandoned for `vehicle_abandon_seconds` |
| `1` | Also when the player who brought it in leaves the server |
| `2` | Never, until a resource deletes it |

When a resource stops, every vehicle it created leaves too, except those set to mode `2`.

**The server keeps no vehicle across a restart.** Saving cars is a resource's job: store what
you need (model, place, heading, lock) and create them again when the resource starts.

```lua
-- Bring the parked cars back at start; they stay until deleted.
local parked = json.decode(GetResourceKvp('parked') or '[]') or {}
for _, car in ipairs(parked) do
    local ok, vehicle = pcall(CreateVehicle, car.model, car.x, car.y, car.z, car.heading)
    if ok then
        SetEntityOrphanMode(vehicle, 2)
        if car.locked then SetVehicleDoorsLocked(vehicle, 2) end
    end
end
```

## Natives on shared vehicles

A native call may name a vehicle by its server id. Each game runs it on its own copy, and a
game with no copy refuses it. Turning off a car's collisions with other vehicles, in every
game:

```lua
InvokeNative(-1, '_SET_ENTITY_GHOSTED', vehicle, true)
```

A game that comes near the vehicle later makes its copy then: call the native again for it,
for example every few seconds from a thread.

## A complete example

`resources/[examples]/valet` in the server package: `/park` keeps a car across restarts in the
resource's storage, `/lock` locks it to its owner, `/ghost` ghosts it, and no cars may be
brought in near the spawn.
