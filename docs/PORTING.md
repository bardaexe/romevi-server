# Porting a FiveM resource to ROME VI

A FiveM resource does not run on ROME VI as it is. Porting it means writing it again against
ROME VI's API: the same behaviour, in classes, groups and hooks. This guide says what changes,
where each FiveM call goes, and what has no equivalent. It is for whoever does the port: a
person, or an AI coding agent working through a resource file by file. Port one resource at a
time, and the resources it depends on first.

It is not a translation line by line. Most of the work is moving what a client script did to
the server, where the resource's one program runs.

The docs site (https://docs.romevi.net) shows the same guide under "Moving over", with every name linked to its reference
entry. The reference itself, with every argument, result and limit, is
[`api/romevi-api.json`](api/romevi-api.json), the docs site's reference pages, and the ROME VI docs
MCP server (`https://api.romevi.net/mcp`).

## What changes

- **One program, on the server.** A FiveM resource is two programs: client scripts in every
  player's game and server scripts that talk to them with events. A ROME VI resource is one: its
  scripts run on the server. There are no client scripts. What a client script did goes to one
  of four places:
  - **a server method or hook**, for what the server keeps or decides: health, armour, the
    weapon, positions, seats, buckets, doors (`player:SetHealth(200)`, `player:GiveWeapon(...)`);
  - **`player.Native`**, for one call to the game's natives in that player's game
    (`player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)`);
  - **an in-game function**, for what has to happen in the game every frame: reading the game
    for a HUD, a marker. It is written in the server script and run in the player's game when
    the server says;
  - **a page**, for everything shown on screen: a HUD, a menu, a notification.
- **No `source`.** Every hook hands its handler the object it is about:
  `Player.OnDied(function(player, death) ... end)`. A command's handler gets the player first, or
  nil when the console ran it.
- **Hooks instead of named events.** The server's own happenings are hooks on their class:
  `Player.OnJoining(fn)`, not `AddEventHandler('playerJoining', fn)`. Events
  (`Event.On`, `Event.Emit`) are a
  resource's own, between resources on the server. No event reaches a player's game, and none
  comes from one.
- **Classes instead of globals.** Players, vehicles, buckets and promises are classes; things
  with no object are groups (`World`, `Http`, `Nui`). A dot on a class or a group
  (`Player.Get(3)`), a colon on an object (`player:SetArmour(100)`). A property never changes
  and has no parentheses (`player.Name`); everything that can change is a method
  (`player:GetHealth()`). A FiveM name used by mistake is an ordinary Lua error:
  `attempt to call a nil value (global 'GetPlayers')`.
- **Objects, not ids.** `Player.All()` gives `Player` objects. One object per thing, so objects
  compare with `==` and work as table keys (`money[player] = 500`). Every parameter that takes an
  object also takes its id. `Json.Encode` of an object is an error: send `player.Id`.
- **Positions are one vector.** A position is one `Vector3` argument and one `Vector3` result,
  never three numbers. Where a heading can follow, a `Vector4` gives both (`w` is the heading).
- **Handlers are threads.** Every hook, command, timer and page callback runs as its own thread,
  so `Thread.Wait` and `:Await()` work in it without a `CreateThread` around them. The one
  exception is `Resource.OnStopping`, which cannot wait.
- **What goes wrong.** A mistake in the script (a wrong type, a value out of range) raises a Lua
  error. Something that is not there gives nil, or `false, 'gone'` from a method that would
  change it. The world saying no gives `false, reason`: `player:SetHealth(100)` on a dead player
  returns `false, 'dead'`.
- **Units.** Headings are degrees, the game's own. Durations are milliseconds everywhere: a
  pickup's respawn time is `respawnMs`. Distances are metres, speeds metres per second. Seats are
  the game's numbers: -1 the driver's, 0 and up the passengers'.
- **The manifest** is `manifest.toml`, its scripts are listed in
  `scripts`, and every key it does not know stops the resource from starting.
- **The language is Pluto 0.14**, a superset of Lua 5.5 ([The language:
  Pluto](site/developers/pluto.md)). Of CfxLua's extras, only the backtick hashes have no
  equivalent.
- **Game names are GTA VI's.** Models, weapons, animations and natives are the game's own.
  Nothing translates GTA V's (see [below](#game-names-are-gta-vis)).

## The manifest

`fxmanifest.lua` becomes `manifest.toml`. It is a TOML file: `key = value`, text in
quotes, every list in square brackets, comments with `#`. It takes sixteen keys and nothing else:

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `server_scripts` (`server_script`) | `scripts` | There is one kind of script. Paths in full, no wildcards. |
| `shared_scripts` (`shared_script`) | `scripts` | List them first. Nothing is shared with players. |
| `client_scripts` (`client_script`) | none | Client scripts are gone: [move what they did](#moving-a-client-script). |
| `files` (`file`) | `files` | The page's files, and data the scripts read with `Resource.LoadFile` (`.lua`, `.json`, `.txt`, `.png`). |
| `dependencies` (`dependency`) | `dependencies` | |
| `ui_page` | `ui_page` | |
| `description`, `author`, `version` | `description`, `author`, `version` | Text for people. |
| `exports { ... }`, `server_exports { ... }` | none | Offer each function in the script: `Resource.Export(name, fn)`. |
| `stream/` folder | `stream/` folder | The game's own formats only. A file that stands in for one of the game's own is listed in `replace`. |
| `data_file 'TYPE' 'path'` | `data_files` | A `[[data_files]]` table for each, with `file` and `as`: named by the game file it stands in for, not by a type. |
| `this_is_a_map` and map files | `maps` | Placements are script files of `Map` entries. |
| `loadscreen` | none | No page of your own. `player.LoadingScreen` keeps the game's loading screen up, sets its line and ends it ([The loading screen](site/developers/join-camera.md)). |
| `fx_version`, `game`, `lua54`, `provide` and every other key | none | Delete the line. An unknown key stops the resource: `manifest.toml:2: unknown key 'game'`. |
| `@resource/file.lua` in a list | none | No other resource's files: depend on that resource and use its exports. |

The other keys are ROME VI's own: `ui_sites`, `permissions`, `dui_pages`, `gfx_movies`, `replace` and
`compatible_mode`. `ui_sites` lists the sites on the web a page may reach.
A page that loads a library, a font or images from the web needs each host there, or ships those
files in `files`.

```lua before
fx_version 'cerulean'
game 'gta5'
lua54 'yes'
shared_script 'config.lua'
client_script 'client.lua'
server_script 'server.lua'
ui_page 'html/index.html'
files { 'html/index.html', 'html/app.js' }
```

```toml
# manifest.toml
description = "A small shop"
version = "1.0.0"
scripts = ["config.lua", "server.lua"]
ui_page = "html/index.html"
files = [
    "html/index.html",
    "html/app.js",
]
```

Scripts end in `.lua`, so a script may keep its name.

**Names that are keywords.** `switch`, `continue`, `enum`, `new`, `class`, `parent` and `export` are
keywords of Pluto. Ported code often has `class`, `new` or `parent` as a variable: rename it, or write
`compatible_mode = true` in the manifest, which makes the seven plain names. As a field (`t.new`) or a
`goto` label (`::continue::`) they are fine either way.

See [The manifest](site/developers/manifest.md).

## A before and after

A command that heals the player who runs it. On FiveM, two scripts and an event:

```lua before
-- client.lua
RegisterNetEvent('hospital:heal', function()
    local ped = PlayerPedId()
    SetEntityHealth(ped, 200)
    ClearPedBloodDamage(ped)
end)

-- server.lua
RegisterCommand('heal', function(source)
    if IsPlayerAceAllowed(source, 'hospital.heal') then
        TriggerClientEvent('hospital:heal', source)
    end
end, false)
```

On ROME VI, one script on the server:

```lua
Command.Register('heal', function(player)
    if not player then return end
    if not player:IsAllowed('hospital.heal') then return end
    player:SetHealth(200)
    player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
end)
```

The health is the server's, so a method sets it and every game agrees. Cleaning the blood is
only the player's own game's business, so it is a native, sent to that game. The ped argument
is the player object itself: there is no `PlayerPedId()` on the server, and none is needed.

## Where each call goes

Each FiveM call and its home in ROME VI's API. The ROME VI column links to the reference, which
has every argument and result.

### Threads, timers and the resource

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `CreateThread(fn)`, `Citizen.CreateThread(fn)` | `Thread.Create(fn)` | Rarely needed: handlers are threads already. |
| `Wait(ms)`, `Citizen.Wait(ms)` | `Thread.Wait(ms)` | Works in every handler. |
| `SetTimeout(ms, fn)`, `Citizen.SetTimeout(ms, fn)` | `Timer.After(ms, fn)` | Returns a `Timer`; `timer:Cancel()` stops it. |
| A loop with `Wait(ms)` that repeats something | `Timer.Every(ms, fn)` | |
| `GetGameTimer()` | `Timer.Now()` | Also in an in-game function, where it is the game's timer. |
| `Citizen.Await(p)` | `promise:Await()` | In a thread. |
| `Citizen.Trace(text)` | `print(...)` | |
| `promise.new()` | `Promise.New(executor?)` | |
| `p:resolve(value)`, `p:reject(reason)` | `promise:Resolve(...)`, `promise:Reject(reason)` | |
| `p:next(onResolved, onRejected)` | `promise:Then(onResolved?, onRejected?)` | |
| `promise.all`, `promise.first`, `promise.map` | `Promise.All`, `Promise.First`, `Promise.Map` | |
| `GetConvar(name, default)`, `GetConvarInt(name, default)` | `Server.GetSetting(name, default?)` | The result has the default's type: a number default gives a number. |
| `GetCurrentResourceName()` | `Resource.Name` | A property. Also in an in-game function. |
| `LoadResourceFile(GetCurrentResourceName(), path)` | `Resource.LoadFile(path)` | This resource's own files only. |
| `SaveResourceFile(GetCurrentResourceName(), path, text, -1)` | `Files.Write(name, text)`, read back with `Files.Read(name)` | A folder of files apart from the resource's own; `Resource.LoadFile` never sees them. |
| `exports('Balance', fn)` | `Resource.Export('Balance', fn)` | |
| `exports.bank:Balance(player)` | `Resource.Import('bank').Balance(player)` | A dot, no `self`. List `bank` under `dependencies`. |
| `GetInvokingResource()` | `Resource.GetCaller()` | In an exported function. |
| `AddEventHandler(name, fn)` for a resource's own event | `Event.On(name, fn)` | The server's events are hooks ([below](#events)). |
| `TriggerEvent(name, ...)` | `Event.Emit(name, ...)` | Delivered at the next server tick. |

### Players

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `GetPlayers()` | `Player.All()` | Objects, not ids. |
| `source`, or an id | `Player.Get(id)` | Handlers already get the player. |
| `GetPlayerName(id)` | `player.Name` | |
| `GetPlayerIdentifiers(id)` | `player:GetIdentifiers()` | The portal account first. |
| `GetPlayerIdentifier(id, 0)`, a `license:` identifier | `player.Account` | `'account:<id>'`: the same on every server and across name changes. Keep a player's data by it. |
| `GetNumPlayerIdentifiers(id)` | `#player:GetIdentifiers()` | |
| `GetPlayerPing(id)` | `player:GetPing()` | Nil, not 0, once they left. |
| `DropPlayer(id, reason)` | `player:Kick(reason)` | |
| `IsPlayerAceAllowed(id, object)` | `player:IsAllowed(object)` | `player:IsAdmin()` for `group.admin`. |
| `IsAceAllowed(object)` | `Resource.IsAllowed(object)` | |
| `IsPrincipalAceAllowed(principal, object)` | `Permission.IsAllowed(principal, object)` | |
| FiveM's spawnmanager: `spawnPlayer` | `player:Spawn(position, heading?)` | Heading in degrees. `Player.OnSpawned` follows when their game has done it. |
| `GetEntityCoords(GetPlayerPed(id))` | `player:GetPosition()` | |
| `GetEntityHeading(GetPlayerPed(id))`, `GetEntityVelocity(...)`, `GetEntitySpeed(...)` | `player:GetHeading()`, `player:GetVelocity()`, `player:GetSpeed()` | Degrees; metres per second, their vehicle's while they ride one. |
| `SetEntityCoords(GetPlayerPed(id), x, y, z)` | `player:SetPosition(position)` | |
| `GetEntityHealth`, `SetEntityHealth` on a player's ped | `player:GetHealth()`, `player:SetHealth(health)` | |
| `GetPedArmour`, `SetPedArmour` on a player's ped | `player:GetArmour()`, `player:SetArmour(armour)` | The server keeps it; 0 to 100. |
| `GiveWeaponToPed` on a player's ped | `player:GiveWeapon(weapon, options?)` | One weapon, put in their hands. A `WEAPONSPEC_` name or its hash; `{ ammo = 60 }` for rounds with it. |
| `SetPedAmmo`, `AddAmmoToPed`, `GetAmmoInPedWeapon` on a player's ped | `player:SetAmmo(weapon, rounds)`, `player:GiveAmmo(weapon, rounds)`, `player:GetAmmo(weapon)` | The server keeps the rounds. |
| `SetEntityInvincible`, `SetPlayerInvincible`, `FreezeEntityPosition` on a player's ped | `player:SetInvincible(on)`, `player:SetFrozen(on)` | |
| `TaskPlayAnim` on a player's ped | `player:PlayAnimation(dictionary, clip, options?)` | `player:StopAnimation()` ends it. |
| A notification: `ESX.ShowNotification`, `QBCore.Functions.Notify`, `lib.notify` | `player:Notify(text, options?)` | The game's own notice. |
| `Player(id).state`, a framework's metadata | `player:SetData(key, value, options?)`, `player:GetData(key)` | On the server, for every resource; `{ persist = true }` saves it for the account. `Player.OnDataChanged(fn)` hears it. |
| A framework's money | `player:GetCash()`, `player:AddCash(amount)`, `player:RemoveCash(amount)`, `player:GetBank()` | The server keeps it for the account ([Money](site/developers/money.md)). |
| `RemoveWeaponFromPed`, `GetSelectedPedWeapon` on a player's ped | `player:RemoveWeapon(weapon?)`, `player:GetWeapon()` | |
| `IsPlayerDead`, `IsEntityDead` on a player's ped | `player:IsDead()` | |
| `GetVehiclePedIsIn` on a player's ped | `player:GetVehicle()` | nil for none. `player:GetSeat()` for the seat. |
| `SetPedIntoVehicle` on a player's ped | `player:PutInVehicle(vehicle, seat?)` | |
| `TaskLeaveVehicle` on a player's ped | `player:LeaveVehicle()` | |
| `GetPlayerRoutingBucket`, `SetPlayerRoutingBucket` | `player:GetBucket()`, `player:SetBucket(bucket)` | A `Bucket`, or its number. |

### Commands and keys

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `RegisterCommand(name, fn, restricted)` | `Command.Register(name, handler, options?)` | `handler(player, args, raw, options)`; `player` is nil for the console. `{ restricted = true }` for `restricted`. Typed parameters and `--options` too. |
| `ExecuteCommand(line)` | `Command.Run(line)` | As this resource. As a player: `player:RunCommand(line)`. |
| `RegisterKeyMapping(command, description, 'keyboard', 'E')` | `Key.OnPressed('E', fn)`, `Key.OnReleased` | `fn(player)` runs on the server, for every player. No command name, description or input mapper. |
| `IsControlJustPressed` in a frame loop, for a key | `Key.OnPressed` on the server, or `Key.WasPressed(key)` in an in-game function | Keys by name (`'E'`, `'F5'`) or Windows key number. |
| `DisableControlAction` every frame | `player:DisableControls(controls, pad?)` | Until `task:Cancel()`. Per player. |
| `RequestModel` and a `HasModelLoaded` loop | `player:Preload({ models = { ... } })` | A task; `:Await()` waits until all are loaded. |

### Vehicles and entities

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `CreateVehicle(model, x, y, z, heading, ...)` | `Vehicle.Create(model, position, heading?)` | A model name or its 64-bit key. The server keeps it. |
| `GetAllVehicles()`, `GetAllPeds()`, `GetAllObjects()` | `Vehicle.All()`, `Ped.All()`, `Object.All()` | `Entity.All()` for all of them. |
| `DeleteEntity(entity)` | `entity:Delete()` | |
| `Entity(entity).state` | `entity:SetData(key, value)`, `entity:GetData(key)` | On the server. `Entity.OnDataChanged(fn)` hears it. |
| `DoesEntityExist(entity)` | `entity:Exists()` | By id: `Entity.Get(id) ~= nil`. |
| `GetEntityCoords`, `SetEntityCoords` | `entity:GetPosition()`, `entity:SetPosition(position)` | |
| `SetEntityVisible(entity, false)`, to hide a player or an entity from others | `player:SetHidden(hidden)`, `entity:SetHidden(hidden)` | On the server: sent to no game, so nothing can show it. Their own game still draws them. |
| `AttachEntityToEntity`, `DetachEntity` | `object:AttachTo(target, options)`, `vehicle:AttachTo`, `player:AttachTo` | Once, on the server: every game shows it, later ones too. `Detach()` lets go. |
| `SetEntityCollision(object, false)` | `object:SetCollision(on)` | For objects; freeze it too. |
| Target options with `canInteract` and `onSelect` or `action` | `Interaction.Create` with a list of options | `id`, `label`, `canInteract`, `action`, `data` for each. Both functions run on the server. |
| A target on every vehicle, ped or player | `Interaction.CreateOnEvery` | `'Vehicle'`, `'Ped'`, `'Object'` or `'Player'`. |
| A target zone | `Interaction.Create(area, options)` | An `Area`, or a place with a `radius`. |
| A target on a prop model (`addModel`, `AddTargetModel`) | `Interaction.CreateOnModel(model, options)` | Each game finds the objects; `Interaction.OnUsed` gives the place used. One for each model. |
| `FreezeEntityPosition(vehicle, on)` | `vehicle:SetFrozen(on)` | Peds, objects and players have their own `SetFrozen`. |
| `SetEntityInvincible(vehicle, on)` | `vehicle:SetInvincible(on)` | Once, on the server. |
| `StartVehicleAlarm(vehicle)`, `IsVehicleAlarmActivated(vehicle)` | `vehicle:SetAlarm(true)`, `vehicle:IsAlarmOn()` | Once, on the server: every game near hears it. `Vehicle.OnAlarmChanged` says when one goes off. |
| `GetEntityBoneIndexByName` with `GetWorldPositionOfEntityBone` | `entity:GetBonePosition(bone)`, `entity:AskBone(bone)` | On the server, by name. The names are GTA VI's own: print `entity:GetBones()`. |
| `GetPedBoneCoords` | `player:AskBone(bone)` | A promise. |
| `GetModelDimensions` | `Model.GetSize(model)`, `entity:GetSize()` | Nil until a game was asked once. |
| `SetVehicleEnginePowerMultiplier`, `ModifyVehicleTopSpeed`, `SetVehicleReduceGrip`, `SetVehicleHandlingFloat` | `vehicle:SetHandling({ power, topSpeed, grip })` | Percent of the model's own, on the server, for every driver. No brakes, steering or suspension. |
| `GetEntityHeading`, `SetEntityHeading` | `entity:GetHeading()`, `entity:SetHeading(heading)` | Degrees. |
| `GetEntityRotation`, `SetEntityRotation` | `entity:GetRotation()`, `entity:SetRotation(rotation)` | Degrees: `x` pitch, `y` roll, `z` heading, each -180 to 180. The server keeps it and every game shows it; a ped shows its heading only. |
| `SetVehicleDoorOpen`, `SetVehicleDoorShut`, `GetVehicleDoorAngleRatio` (open or not) | `vehicle:SetDoorOpen(door, open)`, `vehicle:IsDoorOpen(door)`, `vehicle:GetOpenDoors()` | Doors 0 to 31 (front left 0, rear left 1, front right 2, rear right 3, hood 4, boot 5, as read on one car; 6 and up a vehicle's further doors). No angle, no loose or instant flag; `false, 'destroyed'` on a wreck. |
| `GetEntityVelocity`, `SetEntityVelocity`, `GetEntitySpeed` | `entity:GetVelocity()`, `entity:SetVelocity(velocity)`, `entity:GetSpeed()` | Metres per second. |
| `GetEntityModel(entity)` | `entity.Model` | The 64-bit model key. Compare with `Hash.Model(name)`. |
| `GetEntityType(entity)` | `entity.Kind` | `'vehicle'`, `'ped'`, `'object'` or `'pickup'`. |
| `GetEntityPopulationType(entity)` | `entity:IsFromStreets()` | |
| `NetworkGetEntityOwner(entity)` | `entity:GetSimulator()` | A `Player` or nil. |
| `SetEntityOrphanMode(entity, mode)` | `entity:SetLifetime(mode)` | `'resource'`, `'creator'` or `'forever'`. |
| `GetEntityRoutingBucket`, `SetEntityRoutingBucket` | `entity:GetBucket()`, `entity:SetBucket(bucket)` | |
| Network ids, entity handles | `entity.Id` | One id per entity, the same in every resource. |
| `GetIsVehicleEngineRunning`, `SetVehicleEngineOn` | `vehicle:IsEngineOn()`, `vehicle:SetEngineOn(on)` | |
| `GetVehicleDoorLockStatus`, `SetVehicleDoorsLocked` | `vehicle:IsLocked()`, `vehicle:SetLocked(locked)` | A boolean, not a lock status number. |
| `GetVehicleEngineHealth`, `SetVehicleEngineHealth` | `vehicle:GetEngineHealth()`, `vehicle:SetEngineHealth(health)` | |
| `GetVehicleBodyHealth`, `SetVehicleBodyHealth` | `vehicle:GetBodyHealth()`, `vehicle:SetBodyHealth(health)` | |
| `SetVehicleFixed`, `SetVehicleDirtLevel` | `vehicle:Repair()`, `vehicle:SetDirt(level)` | |
| `SetVehicleNumberPlateText`, `GetVehicleNumberPlateText` | `vehicle:SetPlate(text)`, `vehicle:GetPlate()` | |
| `SetVehicleMod`, `SetVehicleColours`, `lib.setVehicleProperties` | `vehicle:SetParts(parts)`, `vehicle:GetParts()` | GTA VI's own parts, by name, not by number ([Vehicles](site/developers/vehicles.md)). |
| `GetPedInVehicleSeat(vehicle, seat)` | `vehicle:GetOccupant(seat)` | A `Player`, a `Ped` or nil. |

### Peds

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `CreatePed(type, model, x, y, z, heading, ...)` | `Ped.Create(model, position, heading?)` | No ped type. |
| `CreatePedInsideVehicle(vehicle, type, model, seat, ...)` | `Ped.CreateInVehicle(model, vehicle, seat?)` | |
| `GetEntityHealth`, `SetEntityHealth` | `ped:GetHealth()`, `ped:SetHealth(health)` | |
| `GetEntityMaxHealth`, `SetPedMaxHealth` | `ped:GetMaxHealth()`, `ped:SetMaxHealth(max)` | |
| `GetPedArmour`, `SetPedArmour` | `ped:GetArmour()`, `ped:SetArmour(armour)` | |
| `IsEntityDead`, `IsPedDeadOrDying` | `ped:IsDead()` | |
| `GetEntityInvincible`, `SetEntityInvincible` | `ped:IsInvincible()`, `ped:SetInvincible(on)` | |
| `FreezeEntityPosition`, `IsEntityPositionFrozen` | `ped:SetFrozen(on)`, `ped:IsFrozen()` | Objects too: `object:SetFrozen(on)`. |
| `GiveWeaponToPed`, `RemoveAllPedWeapons`, `RemoveWeaponFromPed`, `GetSelectedPedWeapon` | `ped:GiveWeapon(weapon)`, `ped:RemoveWeapon()`, `ped:GetWeapon()` | One weapon in its hands. |
| `GetVehiclePedIsIn`, `SetPedIntoVehicle` | `ped:GetVehicle()`, `ped:PutInVehicle(vehicle, seat?)` | `ped:GetSeat()` for the seat. |
| `TaskEnterVehicle`, `TaskLeaveVehicle` | `ped:EnterVehicle(vehicle, seat?)`, `ped:LeaveVehicle()` | |
| `TaskGoToCoordAnyMeans`, `TaskGoStraightToCoord`, `TaskFollowNavMeshToCoord` | `ped:GoTo(position, speed?)` | 1 walks, 2 runs. |
| `TaskGoToEntity` | `ped:Follow(target, distance?, speed?)` | |
| `TaskFollowToOffsetOfEntity` | `ped:FollowAtOffset(target, offset, speed?)` | |
| `TaskCombatPed` | `ped:Attack(target)` | A player or another ped. |
| `TaskPlayAnim(ped, dictionary, name, ...)` | `ped:PlayAnimation(dictionary, name, options?)` | `options = { duration, flags, aiFlags, ikFlags, blendInDuration, blendOutDuration }`, the game's own flags. The blends are durations in milliseconds, not the old blend speeds. |
| `TaskStandStill`, `TaskWanderStandard` | `ped:StandStill()`, `ped:Wander()` | |
| `ClearPedTasks`, `ClearPedTasksImmediately`, `ClearPedSecondaryTask` | `ped:ClearTask()` | |
| `AddRelationshipGroup(name)` | `RelationshipGroup.Create(name)` | Returns the group. |
| `SetRelationshipBetweenGroups(level, a, b)` | `group:SetFeeling(other, feeling)` | A word (`'hate'`, `'like'`...), not a number. |
| `GetRelationshipBetweenGroups`, `ClearRelationshipBetweenGroups` | `group:GetFeeling(other)`, `group:ClearFeeling(other)` | |
| `SetPedRelationshipGroupHash`, `GetPedRelationshipGroupHash` | `ped:SetGroup(group)`, `ped:GetGroup()` | |

### Appearance

GTA VI dresses a person as a model wearing pieces of its wardrobe (32-bit hashes): no drawables,
textures, props, head blends, overlays or colour indexes. A player's look is their skin.

| FiveM | ROME VI |
|---|---|
| `SetPedComponentVariation`, `SetPedPropIndex`, `ClearPedProp`, `SetPlayerModel` | `player:SetSkin({ model = ..., pieces = { ... } })` |
| `GetNumberOfPedDrawableVariations`, `GetNumberOfPedPropDrawableVariations` | `#Wardrobe.GetPieces(model, category)`, or the `count` of `Wardrobe.GetCategories(model)`: a component or prop slot is a category, a drawable a piece |
| `GetNumberOfPedTextureVariations`, `GetNumberOfPedPropTextureVariations` | `#Wardrobe.GetVariants(model, piece)` (a piece's colour keys, worn through a skin's `variants`); a shop garment's other colour is another piece of the same category |
| `GetPedDrawableVariation`, `GetPedPropIndex` | the piece of `player:GetSkin().pieces` whose `Wardrobe.GetCategory(piece)` is that category |
| a menu that loops over components 0 to 11 and props 0 to 7 | a loop over `Wardrobe.GetCategories(model)` |
| `GetNumHairColors`, `GetNumMakeupColors`, the head overlay counts | `#Wardrobe.GetPieces(model, 'haircolor')`, and the make-up and tattoo categories |
| `SetPedHeadOverlay`, `SetPedHairColor`, `SetPedEyeColor` | a piece of each category, and a colour piece beside hair, beard or eyebrows |
| `AddPedDecorationFromHashes`, `ClearPedDecorations` | a tattoo piece in the skin's `pieces`; off: a skin without it |
| a clothing shop's try-on | `player:PreviewSkin(skin, position, heading)` |

### Objects, pickups and doors

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `CreateObject`, `CreateObjectNoOffset` | `Object.Create(model, position)` | |
| `CreatePickup` | `Pickup.Create(model, position, respawnMs?)` | The respawn time in milliseconds. `Pickup.OnCollected` says who took it. |
| `AddDoorToSystem(hash, model, x, y, z, ...)` | `Door.Add(name, model, position)` | A name of the resource's choosing, not a hash. |
| `DoorSystemSetDoorState`, `DoorSystemGetDoorState` | `door:SetLocked(locked)`, `door:IsLocked()` | A boolean. |
| `DoorSystemSetOpenRatio`, `DoorSystemSetHoldOpen`, `DoorSystemSetAutomaticRate`, `SetEntityHeading` on a vault door | `door:SetOpen(open, { seconds })` | On the server, the same for everyone; late joiners find it so. The game does not shut it by itself. |
| `IsDoorRegisteredWithSystem(hash)` | `Door.Get(name) ~= nil` | |
| `RemoveDoorFromSystem(hash)` | `door:Remove()` | |
| `AddBlipForCoord`, `AddBlipForRadius`, `AddBlipForEntity`, `SetBlipSprite`, `SetBlipColour` | `Blip.Create(target, options)` | Label, icon, scale, radius and colour (a word, not a number) in one table. |
| `DrawMarker` in a frame loop, with a distance check | `Marker.Create(position, options?)` | Once, on the server. `Marker.OnEntered` and `Marker.OnLeft` say who is inside. |
| A zone (PolyZone, `lib.zones`) | `Area.CreateSphere(center, radius)`, `Area.CreateBox(center, size, options?)`, `Area.CreatePolygon(corners, options?)` | `Area.OnEntered`, `Area.OnLeft`. |

### Routing buckets

| FiveM | ROME VI | Note |
| --- | --- | --- |
| A bucket's number | `Bucket.Get(number)` | Every argument that takes a bucket takes its number too. |
| `SetRoutingBucketPopulationEnabled(bucket, enabled)` | `bucket:SetPopulationEnabled(enabled)` | |
| `SetRoutingBucketEntityLockdownMode(bucket, mode)` | `bucket:SetEntityLockdown(mode)` | `'inactive'`, `'relaxed'` or `'strict'`. |

Time and weather are each bucket's, kept by the server and sent to its players' games:
`bucket:SetWeather('CLEAR')`,
`bucket:SetTime(hour, minute)`,
`bucket:SetTimeFrozen(frozen)`, and
`bucket:SetTimeSpeed(speed)` for a script that set how long a game minute lasts. A resource that
synced the weather and the time to every game becomes those calls on `Bucket.Get(0)`, the main
world, which the server's owner allows with `set resources_set_weather_time on` (without it, the
main world keeps the server's clock and weather, and the calls raise). A bucket nobody is in closes after
a while, and its entities are deleted; `Bucket.OnClosed` says when.
See [Routing buckets](site/developers/routing-buckets.md).

### Data and the web

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `SetResourceKvp`, `SetResourceKvpInt`, `SetResourceKvpFloat` | `Storage.Set(key, value)` | Any JSON value: a string, a number, a boolean or a table. |
| `GetResourceKvpString`, `GetResourceKvpInt`, `GetResourceKvpFloat` | `Storage.Get(key)` | |
| `DeleteResourceKvp(key)` | `Storage.Set(key, nil)` | |
| oxmysql `MySQL.query` | `Database.Query(sql, params?)` | Returns the rows at once: no `.await`, no callback. |
| oxmysql `MySQL.scalar` | `Database.Scalar(sql, params?)` | |
| oxmysql `MySQL.insert` | `Database.Insert(sql, params?)` | The new row's id. |
| oxmysql `MySQL.update` | `Database.Execute(sql, params?)` | How many rows changed. |
| oxmysql `MySQL.transaction` | `Database.Transaction(statements)` | Each statement `{ sql = ..., params = { ... } }`. |
| `PerformHttpRequest(url, cb, method, body, headers)` | `Http.Request(options)`, `Http.Get`, `Http.Post` | A promise of one response table: `:Await()` in a thread, or `:Then(fn)`. |
| `json.encode`, `json.decode` | `Json.Encode(value)`, `Json.Decode(text)` | |

The database is SQLite, built in: remove the oxmysql dependency and its `@oxmysql/...` line.
Parameters are `?` with a list of values; named parameters raise. MySQL-only SQL
(`AUTO_INCREMENT`, `ON DUPLICATE KEY`, `NOW()`) needs rewriting.

```lua
Database.Execute('CREATE TABLE IF NOT EXISTS visits (account TEXT)')

Player.OnJoining(function(player)
    Database.Insert('INSERT INTO visits (account) VALUES (?)', { player.Account })
    print(Database.Scalar('SELECT COUNT(*) FROM visits'), 'visits so far')
end)
```

An HTTP response is one table: `status`, `ok`, `body`, `headers` and `error`. The promise never
rejects: no answer is a response with `status` 0 and `error`.

```lua
Command.Register('fetch', function()
    local response = Http.Get('https://example.com/hello.txt'):Await()
    print(response.status, response.body)
end)
```

### Vectors and hashes

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `vector2`, `vector3`, `vector4`, `vec2`, `vec3`, `vec4` | `Vector2`, `Vector3`, `Vector4` | `Vector3(x, y, z)`. |
| `#(a - b)` | `a:Distance(b)` | `#v` is `v:Length()`. |
| `norm(v)` | `v:Normalized()` | |
| `GetDistanceBetweenCoords(x1, y1, z1, x2, y2, z2, true)`, `Vdist(...)` | `a:Distance(b)` | With `Vector3(x1, y1, z1)` and `Vector3(x2, y2, z2)`. |
| `GetDistanceBetweenCoords(..., false)` | `a:ToVector2():Distance(b:ToVector2())` | Height left out. |
| `Vdist2(...)` | `(a - b):Dot(a - b)` | The square of the distance, for comparing with a radius squared. |
| `GetRandomIntInRange(a, b)` | `math.random(a, b - 1)` | From `a` up to, not including, `b`: Lua's bounds are both included. |
| `GetRandomFloatInRange(a, b)` | `a + math.random() * (b - a)` | |
| `v.xy`, `v.xyz` | `v:ToVector2()`, `v:ToVector3()` | |
| `GetHashKey(name)`, `` `name` `` | `Hash.Of(name)` | The 32-bit hash: weapons, relationship groups, controls, weather. |
| `GetHashKey(model)` for a model | The model's name, or `Hash.Model(name)` | GTA VI's models have 64-bit keys. A 32-bit hash where a model goes is simply the wrong number. |

### Pages

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `SendNUIMessage(data)` in a client script | `Nui.Send(player, data)`, `Nui.SendAll(data)` | On the server. In an in-game function, `Nui.Send(data)`. |
| `SetNuiFocus(focus, cursor)` | `Nui.SetFocus(player, focus, cursor?)` | In an in-game function, `Nui.SetFocus(focus, cursor?)`. |
| `RegisterNUICallback(name, function(data, cb) ... end)` | `Nui.OnCallback(name, function(player, data) ... end)` | On the server. The handler returns the answer: there is no `cb`. |
| In the page: `fetch('https://' + GetParentResourceName() + '/name', ...)` | `Nui.call(name, data)` | A promise of the answer, already parsed. |
| In the page: a `message` event listener | `Nui.onMessage(fn)` | |
| In the page: `GetParentResourceName()` | `Nui.resource` | |

The page's HTML and CSS stay as they are; only its calls to the resource change. See
[Pages](site/developers/pages.md).

## Events

The server's events become hooks on their class. The handler gets the player, never `source`.

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `playerConnecting`, with deferrals | `Player.OnConnecting(fn(arrival))` | `arrival:Hold(message)`, `arrival:Allow()`, `arrival:Refuse(message)`. For whitelists and queues ([Letting players in](site/developers/joining.md)). |
| `playerJoining` | `Player.OnJoining(fn(player))` | Not for players already here when the resource starts: loop `Player.All()` at the top of the script for those. |
| `playerDropped` | `Player.OnLeft(fn(player, reason))` | `reason` is `'left'`, `'disconnected'`, `'reconnected'`, `'kicked'` or `'crashed'`. |
| FiveM's spawnmanager: `playerSpawned` | `Player.OnSpawned(fn(player))` | |
| `onResourceStart` | `Resource.OnStarted(fn(name))` | |
| `onResourceStop` | `Resource.OnStopping(fn(name))` | The one handler that cannot wait. |
| `entityCreated`, `entityRemoved` | `Entity.OnCreated`, `Entity.OnRemoved` | |
| `explosionEvent` | `World.OnExplosion(fn(explosion))` | It hears; to refuse a type, `World.SetExplosionAllowed`. |
| `weaponDamageEvent` | `Player.OnDamaged(fn(player, hit))` | Return `false` to refuse the hit. |

```lua before
AddEventHandler('playerDropped', function(reason)
    local src = source
    print(GetPlayerName(src) .. ' left: ' .. reason)
end)
```

```lua
Player.OnLeft(function(player, reason)
    print(player.Name, 'left:', reason)
end)
```

What a client script watched for itself, the server now hears: a player's death
(`Player.OnDied`) and hits
(`Player.OnDamaged`), seats
(`Vehicle.OnEntered`, `Vehicle.OnLeft`),
wrecks (`Vehicle.OnDestroyed`), peds' hits, deaths and tasks
(`Ped.OnDamaged`, `Ped.OnDied`,
`Ped.OnTaskEnded`), pickups, projectiles and fire. See
[Events](site/developers/events.md).

Eight [hooks ask](site/developers/events.md#hooks-that-ask) before something happens: `Player.OnConnecting`,
`Player.OnDamaged`, `Player.OnMoneyChanging`, `Player.OnAmmoChanging`, `Vehicle.OnEntering`,
`Vehicle.OnProposed`, `Pickup.OnPickingUp` and `Streets.OnProposed`. Where a FiveM handler called `CancelEvent()`,
a handler of one of these returns `false`. One refusal is enough. (`Player.OnAmmoChanging` is the other way round:
without a `true` the rounds are taken back.)

## Natives

A native is called by the game's own name, under its domain, with every argument:

```text
Native.<Domain>.<NAME>(...)                 -- in an in-game function: runs in that game, now
player.Native.<Domain>.<NAME>(...)          -- on the server: sent to that player's game
player.Native.Await.<Domain>.<NAME>(...)    -- on the server: sent, and waits for the result
```

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `SetPedArmour(ped, 100)`, `SET_PED_ARMOUR(...)` in a client script | `Native.Ped.SET_PED_ARMOUR(ped, 100)` in an in-game function | One spelling: the game's, upper case. Look up its domain. |
| The same, run for a player from the server | `player.Native.Ped.SET_PED_ARMOUR(player, 100)` | Sends and goes on. |
| A native whose result the server needs | `player.Native.Await.Entity.GET_ENTITY_HEALTH(player)` | In a thread. Up to 10 seconds. |
| `PlayerPedId()` | On the server, the player itself; in an in-game function, `Native.Player.PLAYER_PED_ID()` | A `Player` given where a native wants a ped arrives as that player's ped. |
| `Citizen.InvokeNative(0x..., ...)` | none | No call by hash. |
| A native that a class does | The class's method | `player:SetArmour(100)` is the armour: the server keeps it and every game agrees. A native changes one game only. |

Many natives share a name with GTA V's, and some of those take other arguments; some of GTA V's
are not in GTA VI at all. Look each one up in the reference: its domain, its parameters, whether
it exists. A native returns that game's own handles, which mean nothing on the server or in
another player's game. See [Natives](site/developers/natives.md).

## Moving a client script

Take each thing the client script does and ask what it is.

**It decides something**: may they open the shop, what it costs, did they win. It was never safe
in a player's game. Move it to the server as it is.

**It does something in the game**: heal, give a weapon, seat the player, play an animation. Use
the class's method when there is one (`player:SetHealth`, `player:GiveWeapon`,
`player:PutInVehicle`, `ped:PlayAnimation`); otherwise send the native with `player.Native`.

**It asks the game something.** If the server knows (`player:GetPosition()`,
`player:GetVehicle()`, what the script stored), use that. Otherwise
`player.Native.Await...`, when it matters, not every frame.

**It shows something.** Much of it the game draws itself, from the server script: a notification is
`player:Notify(text)`, a list `Menu.Create(options)`, a question `Dialog.Ask(player, options)`, a prompt at
a place `Interaction.Create(target, options)` ([Interactions and menus](site/developers/interactions-and-menus.md)).
Text on a HUD can be [`ScreenText`](site/developers/screen-text.md) in an in-game function. Anything with a layout
of its own is a [page](site/developers/pages.md), fed with `Nui.Send`.

**It listens for input.** A menu with a layout of its own is a page with the focus (`Nui.SetFocus`) calling back with
`Nui.call`. A key is `Key.OnPressed` on the server:

```lua
Key.OnPressed('E', function(player)
    print(player.Name, 'pressed E')
end)
```

**It loops.** If the server knows enough, repeat on the server, slowly:

```lua
Timer.Every(500, function()
    for _, player in ipairs(Player.All()) do
        Nui.Send(player, { health = player:GetHealth() })
    end
end)
```

What truly needs the game every frame becomes an [in-game function](site/developers/in-game-functions.md). It is
written in the server script, gets its values as arguments, and runs in the player's game while
the server lets it:

```lua
local showHealth = InGameFunction(function()
    while true do
        local ped = Native.Player.PLAYER_PED_ID()
        Nui.Send({ health = Native.Entity.GET_ENTITY_HEALTH(ped) })
        Thread.Wait(0)
    end
end)

Player.OnSpawned(function(player)
    showHealth:Run(player)
end)
```

Inside there are only the names in [What the function sees](site/developers/in-game-functions.md#what-the-function-sees):
`Native`, `Thread.Wait`, the clocks of `Timer`, `Key`, `Nui`, `Server.Report`, `Server.OnMessage`, `ScreenText`,
`Json`, `Hash`, the vectors, `Resource.Name`, a few more, and the language's own library. It
cannot use a local variable of the server script. Where a FiveM client sent `TriggerServerEvent`,
an in-game function calls `Server.Report(data)` and the
server hears it with `task:OnReport(fn)`. What it reports is the
player's word: decide on the server.

Per-player state of the client script (`local isOpen = false`) becomes a table keyed by the
player on the server, cleared in `Player.OnLeft`.

## Pages

```js before
fetch(`https://${GetParentResourceName()}/buy`, { method: 'POST', body: JSON.stringify({ item: 'water' }) })
window.addEventListener('message', (event) => { show(event.data) })
```

```js
Nui.call('buy', { item: 'water' }).then((answer) => console.log(answer))
Nui.onMessage((data) => { document.body.textContent = data.text })
```

```lua
Nui.OnCallback('buy', function(player, data)
    print(player.Name, 'wants', data.item)
    return { ok = true }
end)
```

The callback moves from the client script to the server, gets the player, and returns its
answer. What a page sends is the player's word: check the item, the price and the distance on the
server. A page hears messages only once it has loaded: have it call a `ready` callback and send
from there.

## What a port uses instead

Things a FiveM framework does with a call of its own, and what a port does in ROME VI. Where it
says "natives", the script calls the game's natives itself through `player.Native` or in an
in-game function: the server keeps nothing of it, so there is no method.

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `ExecuteCommand('add_principal ...')`, a framework's add-permission or add-ACE call | `Command.Run` with `add_ace`, `remove_ace`, `add_principal`, `remove_principal` | The owner allows the resource each command once in `permissions.toml` (`allow = ["command.add_principal"]` under `[permissions.resource.<name>]`). It runs after the tick, lasts until a restart, and writes nothing to `permissions.cfg`: what must last is kept by the resource and added again when it starts. |
| `SaveResourceFile` to change the resource's own config | `Storage`, `Database`, `Files` | No API writes a resource's own folder, so an update of the resource loses nothing. Created zones, a config edited in game: kept as data and merged over the Lua config when the resource starts. |
| The `chat` resource, `chat:addMessage`, chat themes | The example resource `chat`, its exports `Send(target, author, text)`, `Clear(target)` and `Check(name, fn)` (hold a line back before it is sent) | ROME VI has no chat of its own. A command's answer reaches `Command.OnReply`. |
| FiveM's `spawnmanager` resource | The resource `spawnmanager` every new server has | Another resource than FiveM's, only with the same name: it spawns who joins and has no exports. Never copy FiveM's over it; take `spawnmanager` out of a port's `dependencies` and call `player:Spawn` |
| `loadscreen`, a queue's loading page | `player.LoadingScreen`, `arrival:Hold(message, progress?)` | The game's own loading screen, with your words; not a page of yours. A character screen: a page over the sky camera ([The loading screen and the sky camera](site/developers/join-camera.md)). |
| `SetPedToRagdoll`, `SetPedCanRagdoll`, `IsPedRagdoll` | Natives: `PED.SET_PED_CAN_RAGDOLL`, `PED.IS_PED_RAGDOLL`, `TASK.TASK_KNOCKED_OUT` | A ragdoll on demand is not known yet. See [Players](site/developers/players.md#ragdoll-walk-and-other-body-states). |
| `SetPedMovementClipset`, walk styles | Natives: `PED._SET_PED_WALK_STYLE`, `PED._CLEAR_PED_WALK_STYLE` | Which numbers the game takes is not known yet. GTA V's clip set names do not exist. Set it again in `Player.OnSpawned`. |
| `GetVehicleFuelLevel`, `SetVehicleFuelLevel`, a fuel resource's state bag | `vehicle:SetData('fuel', level)`, `vehicle:GetData('fuel')` | For a resource with a fuel system of its own. The game's own tank is the server's: `vehicle:GetFuel()`, `vehicle:SetFuel(level)`, 0 to 1. |
| `PlaySoundFrontend`, `PlaySoundFromCoord` | A page plays the sound | The game's own named sounds are not usable yet. A sound at a place is a volume by distance. See [Pages](site/developers/pages.md#playing-a-sound-from-the-server). |
| `DrawText`, `BeginTextCommandDisplayText` for a HUD line | `ScreenText` in an in-game function | It stays until it is changed: no frame loop. See [Text on the screen](site/developers/screen-text.md). |
| `DrawText3D` (`SetDrawOrigin` and `DrawText`) | An in-game function projects the place, a page draws the text | See [Pages in the world](site/developers/world-pages.md#text-over-a-place-or-a-player). |
| `lib.registerContext`, `lib.showContext`, qb-menu, `lib.alertDialog` | `Menu.Create(options)`, `Dialog.Ask(player, options)` | The game's own list and question. A form with fields is a page. |
| pma-voice, `Mumble...` natives, radio channels | `Voice.JoinChannel(player, channel)`, `Voice.SetPlayerRange(player, range)` | [Voice](site/developers/voice.md) is part of the server. |
| `SetCanAttackFriendly`, `NetworkSetFriendlyFireOption` | `Fight.SetFriendlyFire(enabled)`, `player:SetTeam(team)` | Judged on the server ([Fights and damage](site/developers/fights.md)). |
| `AddExplosion`, `StartScriptFire` | `World.CreateExplosion(position, type, options?)`, `World.StartFire(position)` | The types are GTA VI's numbers. |
| `SetBlipRoute` | A waypoint at the blip's place | See [Blips and markers](site/developers/blips-and-markers.md#the-players-waypoint). A route tied to one blip in its own colour is not known yet. |
| GTA V's weather names (`EXTRASUNNY`, `RAIN`) | `bucket:SetWeather` with GTA VI's | This game's weather names are not known yet. See [Routing buckets](site/developers/routing-buckets.md). |
| A phone resource | `player.Phone` | Contacts, messages, calls and apps of yours in the game's own phone. A script cannot take it out for the player: `app:Open()` shows as soon as they do. See [The phone](site/developers/phone.md). |

## What has no equivalent

- **Client scripts as such.** Their work goes to the server, `player.Native`, in-game functions
  and pages, as above.
- **`TriggerClientEvent`.** The server does what the client handler did: `Nui.Send` for a page,
  `task:Send` for a running in-game function, `player.Native` for a native, `fn:Run` to start one.
- **`RegisterNetEvent` and `TriggerServerEvent`.** Nothing in a game raises events. A page calls
  `Nui.call`; an in-game function calls `Server.Report`.
- **`CancelEvent` and `WasEventCanceled`.** A handler of a hook that asks returns `false`.
  Handlers do not see each other's answers.
- **`Citizen.InvokeNative` by hash.** Natives are called by name, under their domain.
- **`quat`.** Nothing in the API takes a quaternion.
- **`vec`.** Name the size: `Vector2`, `Vector3`, `Vector4`.
- **`GetPlayerPed`.** Pass the player: natives and ped orders take a `Player` where a ped goes.
- **`GetGameMode`.** A game mode is a resource.
- **`-1` for everyone.** Loop over `Player.All()`, or use `Nui.SendAll` and `fn:RunForAll`.
- **State bags that reach the games.** `player:SetData(key, value)` and `entity:SetData(key, value)` keep values
  on the server, for every resource. Send a page or an in-game function what it shows.
- **Other manifest keys.** Only the ones above, and no loading page of your own. Assets stream in the
  game's own formats only; nothing converts GTA V's.
- **CfxLua's extras.** Backtick hashes become `Hash.Of('name')`. `a += 1` and `a?.b` are Pluto's
  too and stay as they are.
- **JavaScript and C# resources.** Scripts are Pluto; JavaScript runs only in a page.
- **Frameworks** (ESX, QBCore, ox_lib). Port the framework first, or port the resource not to
  need it. Their client halves are most of what they are.

Say so in the port, rather than working around it badly.

## Game names are GTA VI's

Models, weapons, animations and their flags, coordinates and natives all belong to GTA VI.
Nothing translates GTA V's names or hashes:

- GTA V's vehicle, ped and object names, its `WEAPON_` names and its animation dictionaries do
  not exist in GTA VI. Weapons are `WEAPONSPEC_` names (`'WEAPONSPEC_PISTOL_SERVICE_DEFAULT'`);
  vehicles are GTA VI's (`'airbus'`).
- A model is its name or its 64-bit key (`Hash.Model`), never a 32-bit hash.
- Animation flags are GTA VI's own and passed as they are.
- Coordinates from GTA V's map mean nothing in GTA VI's.

Replace each name with GTA VI's. Where GTA VI's is not known, leave the feature out and say so.

## Checklist

1. Read the whole resource first: the manifest, every client script, every server script, the
   page. Sort what the client scripts do under the headings of
   [Moving a client script](#moving-a-client-script).
2. Write `manifest.toml`: `scripts`, `files`, `ui_page`, `dependencies`; delete every other key.
3. Move every decision to the server. Every event the client used to send was a place a player
   could lie: check the player, the price, the distance.
4. Replace each call with its home from the tables above. Every name must be in the reference.
5. Replace `source` with the player the handler gets, and named events with hooks.
6. Replace native calls with the class's method, or `player.Native`, after looking the native
   up.
7. Move the page's calls to `Nui.call` and `Nui.onMessage`, and its callbacks to
   `Nui.OnCallback` on the server.
8. Put what must run every frame in an in-game function, with its values as arguments.
9. Replace per-player client state with a table by player, cleared in `Player.OnLeft`.
10. Rewrite backtick hashes and MySQL calls; check the SQL against SQLite.
11. Replace GTA V names, hashes and flags with GTA VI's.
12. Start the resource and read the console: it names the file and line of anything wrong. Test
    with a player in the game: only the game proves a native call.

## For an AI agent

The server package ships a skill for Claude Code that follows this guide resource by resource:
[`tools/skills/port-fivem-resource`](../tools/skills/port-fivem-resource/SKILL.md). The ROME VI
docs MCP server (`https://api.romevi.net/mcp`, configured in
[`tools/skills/mcp.json`](../tools/skills/mcp.json)) lets any AI tool look up every class,
function, native and setting instead of guessing.

- Port one resource at a time, and its dependencies first.
- Check every name against the reference before writing it. A class, member, hook or native the
  reference does not have does not exist: say so and leave that feature out.
- Never invent a native, and never guess a hash. Look each one up (`search_natives`,
  `get_native`): its domain, its exact name, every parameter.
- Never write a layer that recreates FiveM's names. Rewrite each call in ROME VI's API.
- Never pass a handle from one player's game to another's.
- Every-frame work goes into an in-game function, never a server loop of
  `player.Native.Await...` with `Thread.Wait(0)`. An in-game function decides nothing: what it
  reports is the player's word.
- Keep the page's HTML and CSS as they are; change only its calls to the resource. List every
  site the page loads from in `ui_sites`, or ship those files with the resource.
- Finish with a report: what moved to the server, what became in-game functions and pages, what
  was dropped and why, what needs testing in the game.
