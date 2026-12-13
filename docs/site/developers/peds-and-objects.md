---
title: Peds, objects, doors and pickups
description: Shared NPCs with tasks and relationships, props, the door system and pickups, all created and decided on the server.
audience: developers
order: 13
section: The shared world
---

# Peds, objects, doors and pickups

Resources create peds (NPCs) and objects (props, doors, pickups) on the server, and every player
shares them. They live with the vehicles: ids from 1048576, a simulating game, the same removal
rules, and the same functions for place and deletion.

None of this has been tried in the game yet.

## Peds

```lua
local GUARD_MODEL = 's_m_x_aa_securityguard_00'    -- GTA VI's model name
local PISTOL = GetHashKey('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')

local function spawnGuard(x, y, z)
    local guard = CreatePed(4, GUARD_MODEL, x, y, z, 0.0)
    SetPedMaxHealth(guard, 300)
    SetEntityHealth(guard, 300)
    GiveWeaponToPed(guard, PISTOL)
    TaskWanderStandard(guard)
    return guard
end
```

- [`CreatePed(type, model, x, y, z, heading)`](ref:function/CreatePed) makes a ped with all its
  health and gives its id. `type` and the arguments after `heading` are ignored. `model` is the
  model's name or its 64-bit key ([`GetModelKey(name)`](ref:function/GetModelKey)), never
  `GetHashKey` of it: that is a 32-bit name hash, which names no model.
  [`CreatePedInsideVehicle(vehicle, type, model, seat)`](ref:function/CreatePedInsideVehicle)
  seats one in a shared vehicle.
- The game of the nearest player within 150 m simulates a ped, and keeps it until that player
  is 80 m away. That game moves it, runs its task, and reports its place, health and death. The
  other games show a copy.

### Health and fights

The server keeps a ped's health. A player's hit on a ped, and a ped's hit on a player or another
ped, are judged as hits between players are (see [Fights](fights.md)): the weapon table's
points, scaled to the ped's maximum. Safe zones and friendly fire apply.

| Function | What it does |
| --- | --- |
| [`GetEntityHealth(ped)`](ref:function/GetEntityHealth), [`SetEntityHealth(ped, health)`](ref:function/SetEntityHealth) | Its health. Setting it is the server's word: `0` kills it (nobody's kill), above `0` brings a dead ped back |
| [`GetEntityMaxHealth(ped)`](ref:function/GetEntityMaxHealth), [`SetPedMaxHealth(ped, max)`](ref:function/SetPedMaxHealth) | Its maximum: 200 by default, at most 1000 |
| [`GetPedArmour`](ref:function/GetPedArmour), [`SetPedArmour(ped, armour)`](ref:function/SetPedArmour) | Armour, 0 to 1000 |
| [`SetEntityInvincible(ped, on)`](ref:function/SetEntityInvincible), [`GetEntityInvincible`](ref:function/GetEntityInvincible) | No hit is taken |
| [`IsPedDeadOrDying(id)`](ref:function/IsPedDeadOrDying), [`IsEntityDead(id)`](ref:function/IsEntityDead) | Dead: a ped, or a player by id |
| [`GiveWeaponToPed(ped, weapon)`](ref:function/GiveWeaponToPed), [`RemoveWeaponFromPed`](ref:function/RemoveWeaponFromPed), [`RemoveAllPedWeapons`](ref:function/RemoveAllPedWeapons), [`GetSelectedPedWeapon`](ref:function/GetSelectedPedWeapon) | The one weapon it holds. Ammunition arguments are ignored. Weapons are `WEAPONSPEC_` names or their hashes |
| [`FreezeEntityPosition(id, on)`](ref:function/FreezeEntityPosition), [`IsEntityPositionFrozen`](ref:function/IsEntityPositionFrozen) | A ped that does not move |

A dead ped lies there for `ped_dead_remove_seconds` (60 by default, `0` for ever), then leaves
the world. `SetEntityOrphanMode(ped, 2)` keeps it.

The ped's own game decides how it fights: aim, cover, when to shoot. The server decides what its
hits do.

### Tasks

| Function | The ped |
| --- | --- |
| [`ClearPedTasks(ped)`](ref:function/ClearPedTasks), [`TaskStandStill(ped, time)`](ref:function/TaskStandStill) | Stands |
| [`TaskWanderStandard(ped)`](ref:function/TaskWanderStandard) | Wanders |
| [`TaskGoToCoordAnyMeans(ped, x, y, z, speed)`](ref:function/TaskGoToCoordAnyMeans) | Goes to a point: speed 1 walks, 2 runs. Also `TaskGoStraightToCoord`, `TaskFollowNavMeshToCoord` |
| [`TaskFollowToOffsetOfEntity(ped, entity, x, y, z, speed)`](ref:function/TaskFollowToOffsetOfEntity), [`TaskGoToEntity`](ref:function/TaskGoToEntity) | Follows a player (by id), a ped or a vehicle |
| [`TaskEnterVehicle(ped, vehicle, timeout, seat)`](ref:function/TaskEnterVehicle) | Takes the seat at once (refused if taken) and gets in |
| [`TaskLeaveVehicle(ped, vehicle, flags)`](ref:function/TaskLeaveVehicle) | Gives the seat up and gets out |
| [`TaskCombatPed(ped, target)`](ref:function/TaskCombatPed) | Fights a player (by id) or a ped |
| [`TaskPlayAnim(ped, dictionary, name, blendIn, blendOut, duration, flags, aiFlags)`](ref:function/TaskPlayAnim) | Plays an animation of GTA VI's |
| [`GetPedTask(ped)`](ref:function/GetPedTask) | Its task's name, number, and whether it ended |

Tasks that end (going to a point, getting in or out, an animation) raise
[`romevi:pedTaskEnded`](ref:event/romevi:pedTaskEnded). Standing, wandering, following and
fighting go on until another task. When another game takes over a ped, it starts the task again
unless it ended.

`TaskPlayAnim` takes GTA VI's own dictionary and clip names, and GTA VI's own flags. It takes two
of the game's flag sets:

- `flags`, the animation's flags (`eAnimFlags`: looping 1, hold the last frame 2, not
  interruptable 4, additive 8);
- `aiFlags`, the game's second set, the animation task's flags (`eTaskAnimationAiFlags`). 1
  plays the animation as the ped's secondary task, beside what it is doing. Left out, it is 0.

**GTA V's flag values are not translated**: a ported resource's flags must be rewritten. A
duration of `-1` is the clip's own length.

### Relationships

```lua
local _, GUARDS = AddRelationshipGroup('COMPOUND_GUARDS')
SetRelationshipBetweenGroups(5, GUARDS, GetHashKey('PLAYER'))   -- guards hate players
SetPedRelationshipGroupHash(guard, GUARDS)
```

[`AddRelationshipGroup(name)`](ref:function/AddRelationshipGroup) gives `true` and the group's
hash. [`SetRelationshipBetweenGroups(relation, group, other)`](ref:function/SetRelationshipBetweenGroups)
sets how `group` feels about `other`: 0 companion, 1 respect, 2 like, 3 neutral, 4 dislike,
5 hate. Players are in `GetHashKey('PLAYER')`. In the game, relationships are applied between
groups the game already has: a new group's name cannot be passed to the game yet.

## Objects

[`CreateObject(model, x, y, z)`](ref:function/CreateObject) makes a physical prop: the nearest
game simulates it. Frozen with `FreezeEntityPosition(object, true)`, nobody simulates it and it
stays put.

## Doors

Doors work as FiveM's door system. A resource adds a door of the map under a hash it chooses,
then names it by that hash:

```lua
local GATE = GetHashKey('compound_gate')    -- any hash the resource picks
local GATE_MODEL = 'prop_am_gate_compound_02b_l'   -- the map door's model name, or its key

AddDoorToSystem(GATE, GATE_MODEL, -975.0, -2690.0, 20.0)
DoorSystemSetDoorState(GATE, 1)              -- 1 locked, 0 unlocked
```

- [`AddDoorToSystem(doorHash, model, x, y, z)`](ref:function/AddDoorToSystem) adds the map's
  door of that model near that point, unlocked. Adding the same hash again moves it; another
  resource's hash is refused.
- [`DoorSystemSetDoorState`](ref:function/DoorSystemSetDoorState) and
  [`DoorSystemGetDoorState`](ref:function/DoorSystemGetDoorState): `nil` for a hash not added.
- [`RemoveDoorFromSystem`](ref:function/RemoveDoorFromSystem) and
  [`IsDoorRegisteredWithSystem`](ref:function/IsDoorRegisteredWithSystem).

The server keeps whether a door is locked, and every game near it applies that. This game build
has no door system of its own: each game finds the door by its model and place.

## Pickups

A pickup is an object a player takes by walking to it.

```lua
local MEDKIT_MODEL = 'prop_am_com_bag_firstaid_01a'    -- GTA VI's model name
local medkit = CreatePickup(MEDKIT_MODEL, -982.0, -2705.0, 20.0, 30)   -- back after 30 s

AddEventHandler('romevi:pickingUp', function(pickup)
    if pickup.pickup == medkit and IsPlayerDead(source) then
        CancelEvent()
    end
end)

AddEventHandler('romevi:pickupCollected', function(pickup)
    if pickup.pickup == medkit then
        print(GetPlayerName(source) .. ' took the medkit')
        -- what it gives is yours to decide
    end
end)
```

- [`CreatePickup(model, x, y, z, respawnSeconds)`](ref:function/CreatePickup): without a respawn
  time (or `0`) it goes once taken.
- The player's game claims it. The server checks they are in the world, alive and within 3 m,
  asks resources ([`romevi:pickingUp`](ref:event/romevi:pickingUp), cancellable), and the first
  player accepted has it. It is hidden for everyone until it comes back.
- [`IsPickupAvailable(pickup)`](ref:function/IsPickupAvailable): whether it is there to take.

## Functions shared with vehicles

`DeleteEntity`, `DoesEntityExist`, `GetEntityModel`, `GetEntityCoords`, `SetEntityCoords`,
`GetEntityHeading`, `SetEntityHeading`, `GetPedInVehicleSeat`, `NetworkGetEntityOwner`,
`GetEntityCreator` and `SetEntityOrphanMode` take peds and objects as they take vehicles (see
[Vehicles](vehicles.md)). [`GetAllPeds()`](ref:function/GetAllPeds) and
[`GetAllObjects()`](ref:function/GetAllObjects) list them. `GetEntityType` is 1 for a ped, 2 a
vehicle, 3 an object.

## Events

| Event | `source` | Data |
| --- | --- | --- |
| [`romevi:entityCreated`](ref:event/romevi:entityCreated) | `0` | `{entity, kind, model, creator}`; `kind` `ped` or `object` |
| [`romevi:pedDamaged`](ref:event/romevi:pedDamaged) | the player who hit it, or `0` | `{ped, attacker, weapon, damage, health, bone, part}` |
| [`romevi:pedDied`](ref:event/romevi:pedDied) | the killer if a player, else `0` | `{ped, killer, weapon, bone, part}`; `killer` a player, a ped or `nil` |
| [`romevi:pedTaskEnded`](ref:event/romevi:pedTaskEnded) | `0` | `{ped, task, number}`; `task` is `goTo`, `enterVehicle`, `leaveVehicle`, `animation`... |
| [`romevi:pedLeftVehicle`](ref:event/romevi:pedLeftVehicle) | `0` | `{ped, vehicle, seat}` |
| [`romevi:pickingUp`](ref:event/romevi:pickingUp) | the player | `{pickup, model}`. Cancellable |
| [`romevi:pickupCollected`](ref:event/romevi:pickupCollected) | the player | `{pickup, model}` |
| [`romevi:pickupRespawned`](ref:event/romevi:pickupRespawned) | `0` | `{pickup}` |
| [`romevi:entityRemoved`](ref:event/romevi:entityRemoved) | `0` | `{entity, reason}`; reasons include `resource-stopped`, `dead`, `collected`, `bucket-closed` |

### Where a ped was hit

`bone` is the game's tag for the bone the hit landed on: the hash of the bone's name in GTA VI's
ped skeleton, as `GetHashKey` gives it (`GetHashKey('SKEL_Head')` is `0x34C53E77`). `part` is
the body part of that bone, one of `head`, `neck`, `torso`, `pelvis`, `leftArm`, `rightArm`,
`leftHand`, `rightHand`, `leftLeg`, `rightLeg`, `leftFoot` and `rightFoot`, or `nil` when the
bone is unknown. On `romevi:pedDied` they are the killing blow's; a ped that died in its own
game (a fall, a fight between peds) or was set to 0 health has `bone` `0` and `part` `nil`.

The server names the part from the tag with its own table of the skeleton's bones; the game that
reports the hit sends the tag alone. [Fights and damage](fights.md) lists which bones make each
part.

```lua
AddEventHandler('romevi:pedDied', function(death)
    if death.killer and death.part == 'head' then
        print(('ped %d: a headshot'):format(death.ped))
    end
end)
```

## Limits

A resource has at most `resource_entity_limit` entities (vehicles, peds and objects; 1024 by
default) and `resource_ped_limit` peds (128) at once. The server holds at most 4096 in all.
When a resource stops, everything it made leaves the world, except what it set to orphan mode
`2`.

## A complete example

`resources/[examples]/compound` in the server package: three guards on patrol who hate players,
a door locked until the last guard falls, and two pickups nobody can take while a guard stands.
Its coordinates and models are placeholders: set them for a place in GTA VI's map, with GTA VI's
model names (or their 64-bit keys, `GetModelKey(name)`).
