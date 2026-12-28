---
title: Porting from FiveM
description: Moving a FiveM resource to ROME VI's API, by hand: what changes, where each FiveM call goes, a before and after, and what has no equivalent.
audience: developers
order: 25
section: Moving over
---

# Porting from FiveM

A FiveM resource does not run on ROME VI as it is. Porting it means writing it again against
ROME VI's API: the same behaviour, in classes, groups and hooks. This page says what changes,
where each FiveM call goes, and what has no equivalent. Port one resource at a time, and the
resources it depends on first.

It is not a translation line by line. Most of the work is moving what a client script did to
the server, where the resource's one program runs.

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
  ([`Event.On`](ref:function/Event.On), [`Event.Emit`](ref:function/Event.Emit)) are a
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
  exception is [`Resource.OnStopping`](ref:hook/Resource.OnStopping), which cannot wait.
- **What goes wrong.** A mistake in the script (a wrong type, a value out of range) raises a Lua
  error. Something that is not there gives nil, or `false, 'gone'` from a method that would
  change it. The world saying no gives `false, reason`: `player:SetHealth(100)` on a dead player
  returns `false, 'dead'`.
- **Units.** Headings are degrees, the game's own. Durations are milliseconds everywhere: a
  pickup's respawn time is `respawnMs`. Distances are metres, speeds metres per second. Seats are
  the game's numbers: -1 the driver's, 0 and up the passengers'.
- **The manifest** is `manifest.lua`, its scripts are listed in
  `scripts`, and every key it does not know stops the resource from starting.
- **The language is Pluto 0.14**, a superset of Lua 5.5 ([The language: Pluto](pluto.md)). Of
  CfxLua's extras, only the backtick hashes have no equivalent.
- **Game names are GTA VI's.** Models, weapons, animations and natives are the game's own.
  Nothing translates GTA V's (see [below](#game-names-are-gta-vis)).

## The manifest

`fxmanifest.lua` becomes `manifest.lua`. It takes fourteen keys and nothing else:

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `server_scripts` (`server_script`) | [`scripts`](ref:manifest/scripts) (`script`) | There is one kind of script. Paths in full, no wildcards. |
| `shared_scripts` (`shared_script`) | [`scripts`](ref:manifest/scripts) | List them first. Nothing is shared with players. |
| `client_scripts` (`client_script`) | none | Client scripts are gone: [move what they did](#moving-a-client-script). |
| `files` (`file`) | [`files`](ref:manifest/files) (`file`) | The page's files, and data the scripts read with `Resource.LoadFile` (`.lua`, `.json`, `.txt`, `.png`). |
| `dependencies` (`dependency`) | [`dependencies`](ref:manifest/dependencies) (`dependency`) | |
| `ui_page` | [`ui_page`](ref:manifest/ui_page) | |
| `description`, `author`, `version` | [`description`](ref:manifest/description), [`author`](ref:manifest/author), [`version`](ref:manifest/version) | Text for people. |
| `exports { ... }`, `server_exports { ... }` | none | Offer each function in the script: [`Resource.Export(name, fn)`](ref:function/Resource.Export). |
| `stream/` folder | `stream/` folder | The game's own formats, checked and downloaded by hash: [Custom assets](custom-assets.md). A file that stands in for one of the game's own is listed in [`replace`](ref:manifest/replace). |
| `data_file 'TYPE' 'path'` | [`data_file { file = 'path', as = 'game name' }`](ref:manifest/data_files) | Named by the game file it stands in for, not by a type. |
| `this_is_a_map` and map files | [`maps`](ref:manifest/maps) | Placements are script files of `Map` entries. |
| `fx_version`, `game`, `lua54`, `loadscreen`, `provide` and every other key | none | Delete the line. An unknown key stops the resource: `manifest.lua:2: unknown key 'game'`. |
| `@resource/file.lua` in a list | none | No other resource's files: depend on that resource and use its exports. |

The key [`ui_sites`](ref:manifest/ui_sites) lists the sites on the web a page may reach.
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

```lua
description 'A small shop'
version '1.0.0'
scripts { 'config.lua', 'server.lua' }
ui_page 'html/index.html'
files {
    'html/index.html',
    'html/app.js',
}
```

Scripts end in `.lua`, so a script may keep its name.

**Names that are keywords.** `switch`, `continue`, `enum`, `new`, `class`, `parent` and `export` are
keywords of Pluto. Ported code often has `class`, `new` or `parent` as a variable: rename it, or write
`compatible_mode 'on'` in the manifest, which makes the seven plain names. As a field (`t.new`) or a
`goto` label (`::continue::`) they are fine either way.

See [The manifest](manifest.md) and [The language: Pluto](pluto.md#keywords-and-compatible-mode).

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
| `CreateThread(fn)`, `Citizen.CreateThread(fn)` | [`Thread.Create(fn)`](ref:function/Thread.Create) | Rarely needed: handlers are threads already. |
| `Wait(ms)`, `Citizen.Wait(ms)` | [`Thread.Wait(ms)`](ref:function/Thread.Wait) | Works in every handler. |
| `SetTimeout(ms, fn)`, `Citizen.SetTimeout(ms, fn)` | [`Timer.After(ms, fn)`](ref:function/Timer.After) | Returns a `Timer`; `timer:Cancel()` stops it. |
| A loop with `Wait(ms)` that repeats something | [`Timer.Every(ms, fn)`](ref:function/Timer.Every) | |
| `GetGameTimer()` | [`Timer.Now()`](ref:function/Timer.Now) | Also in an in-game function, where it is the game's timer. |
| `Citizen.Await(p)` | [`promise:Await()`](ref:method/Promise:Await) | In a thread. |
| `Citizen.Trace(text)` | [`print(...)`](ref:global/print) | |
| `promise.new()` | [`Promise.New(executor?)`](ref:function/Promise.New) | |
| `p:resolve(value)`, `p:reject(reason)` | [`promise:Resolve(...)`](ref:method/Promise:Resolve), [`promise:Reject(reason)`](ref:method/Promise:Reject) | |
| `p:next(onResolved, onRejected)` | [`promise:Then(onResolved?, onRejected?)`](ref:method/Promise:Then) | |
| `promise.all`, `promise.first`, `promise.map` | [`Promise.All`](ref:function/Promise.All), [`Promise.First`](ref:function/Promise.First), [`Promise.Map`](ref:function/Promise.Map) | |
| `GetConvar(name, default)`, `GetConvarInt(name, default)` | [`Server.GetSetting(name, default?)`](ref:function/Server.GetSetting) | The result has the default's type: a number default gives a number. |
| `GetCurrentResourceName()` | [`Resource.Name`](ref:property/Resource.Name) | A property. Also in an in-game function. |
| `LoadResourceFile(GetCurrentResourceName(), path)` | [`Resource.LoadFile(path)`](ref:function/Resource.LoadFile) | This resource's own files only. |
| `SaveResourceFile(GetCurrentResourceName(), path, text, -1)` | [`Files.Write(name, text)`](ref:function/Files.Write), read back with [`Files.Read(name)`](ref:function/Files.Read) | A folder of files apart from the resource's own; `Resource.LoadFile` never sees them. |
| `exports('Balance', fn)` | [`Resource.Export('Balance', fn)`](ref:function/Resource.Export) | |
| `exports.bank:Balance(player)` | [`Resource.Import('bank').Balance(player)`](ref:function/Resource.Import) | A dot, no `self`. List `bank` under `dependencies`. |
| `AddEventHandler(name, fn)` for a resource's own event | [`Event.On(name, fn)`](ref:function/Event.On) | The server's events are hooks ([below](#events)). |
| `TriggerEvent(name, ...)` | [`Event.Emit(name, ...)`](ref:function/Event.Emit) | Delivered at the next server tick. |

### Players

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `GetPlayers()` | [`Player.All()`](ref:function/Player.All) | Objects, not ids. |
| `source`, or an id | [`Player.Get(id)`](ref:function/Player.Get) | Handlers already get the player. |
| `GetPlayerName(id)` | [`player.Name`](ref:property/Player.Name) | |
| `GetPlayerIdentifiers(id)` | [`player:GetIdentifiers()`](ref:method/Player:GetIdentifiers) | The portal account first. |
| `GetPlayerPing(id)` | [`player:GetPing()`](ref:method/Player:GetPing) | Nil, not 0, once they left. |
| `GetPlayerIdentifier(id, 0)`, a `license:` identifier | [`player.Account`](ref:property/Player.Account) | `'account:<id>'`: the same on every server and across name changes. Keep a player's data by it. |
| `GetNumPlayerIdentifiers(id)` | `#player:GetIdentifiers()` | |
| `DropPlayer(id, reason)` | [`player:Kick(reason)`](ref:method/Player:Kick) | |
| `IsPlayerAceAllowed(id, object)` | [`player:IsAllowed(object)`](ref:method/Player:IsAllowed) | `player:IsAdmin()` for `group.admin`. |
| `IsAceAllowed(object)` | [`Resource.IsAllowed(object)`](ref:function/Resource.IsAllowed) | |
| `IsPrincipalAceAllowed(principal, object)` | [`Permission.IsAllowed(principal, object)`](ref:function/Permission.IsAllowed) | |
| spawnmanager's `spawnPlayer` | [`player:Spawn(position, heading?)`](ref:method/Player:Spawn) | Heading in degrees. [`Player.OnSpawned`](ref:hook/Player.OnSpawned) follows when their game has done it. |
| `GetEntityCoords(GetPlayerPed(id))` | [`player:GetPosition()`](ref:method/Player:GetPosition) | |
| `GetEntityHeading(GetPlayerPed(id))`, `GetEntityVelocity(...)`, `GetEntitySpeed(...)` | [`player:GetHeading()`](ref:method/Player:GetHeading), [`player:GetVelocity()`](ref:method/Player:GetVelocity), [`player:GetSpeed()`](ref:method/Player:GetSpeed) | Degrees; metres per second, their vehicle's while they ride one. |
| `SetEntityCoords(GetPlayerPed(id), x, y, z)` | [`player:SetPosition(position)`](ref:method/Player:SetPosition) | |
| `GetEntityHealth`, `SetEntityHealth` on a player's ped | [`player:GetHealth()`](ref:method/Player:GetHealth), [`player:SetHealth(health)`](ref:method/Player:SetHealth) | |
| `GetPedArmour`, `SetPedArmour` on a player's ped | [`player:GetArmour()`](ref:method/Player:GetArmour), [`player:SetArmour(armour)`](ref:method/Player:SetArmour) | The server keeps it; 0 to 100. |
| `GiveWeaponToPed` on a player's ped | [`player:GiveWeapon(weapon)`](ref:method/Player:GiveWeapon) | One weapon, put in their hands. A `WEAPONSPEC_` name or its hash. |
| `RemoveWeaponFromPed`, `GetSelectedPedWeapon` on a player's ped | [`player:RemoveWeapon(weapon?)`](ref:method/Player:RemoveWeapon), [`player:GetWeapon()`](ref:method/Player:GetWeapon) | |
| `IsPlayerDead`, `IsEntityDead` on a player's ped | [`player:IsDead()`](ref:method/Player:IsDead) | |
| `GetVehiclePedIsIn` on a player's ped | [`player:GetVehicle()`](ref:method/Player:GetVehicle) | nil for none. `player:GetSeat()` for the seat. |
| `SetPedIntoVehicle` on a player's ped | [`player:PutInVehicle(vehicle, seat?)`](ref:method/Player:PutInVehicle) | |
| `TaskLeaveVehicle` on a player's ped | [`player:LeaveVehicle()`](ref:method/Player:LeaveVehicle) | |
| `GetPlayerRoutingBucket`, `SetPlayerRoutingBucket` | [`player:GetBucket()`](ref:method/Player:GetBucket), [`player:SetBucket(bucket)`](ref:method/Player:SetBucket) | A `Bucket`, or its number. |
| `SetLocalPlayerAsGhost`, `SetEntityNoCollisionEntity` between players | [`player:SetCollidesWithPlayers(false)`](ref:method/Player:SetCollidesWithPlayers), [`player:SetCollidesWith(other, false)`](ref:method/Player:SetCollidesWith) | Kept by the server and shown in every game; the nine nearest players at a time. Damage is a `Fight` rule. |
| `NetworkSetInSpectatorMode`, a scripted camera that follows another player | [`player:Spectate(target, look?)`](ref:method/Player:Spectate), [`player:StopSpectating()`](ref:method/Player:StopSpectating) | Kept by the server: the camera follows a player, an entity or sits at a place, the body stays parked, and what the spectator's game is sent follows the camera. |
| `DoScreenFadeOut`, `DoScreenFadeIn` | [`_INITIATE_SCREEN_FADE_OUT`](ref:native/_INITIATE_SCREEN_FADE_OUT) and [`_REVOKE_SCREEN_FADE_OUT`](ref:native/_REVOKE_SCREEN_FADE_OUT) in an in-game function | A request with an owner of your choosing; revoke it with the same owner. |

### Commands and keys

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `RegisterCommand(name, fn, restricted)` | [`Command.Register(name, handler, options?)`](ref:function/Command.Register) | `handler(player, args, raw, options)`; `player` is nil for the console. `{ restricted = true }` for `restricted`. Typed parameters and `--options` too. |
| `ExecuteCommand(line)` | [`Command.Run(line)`](ref:function/Command.Run) | As this resource. As a player: [`player:RunCommand(line)`](ref:method/Player:RunCommand). |
| `RegisterKeyMapping(command, description, 'keyboard', 'E')` | [`Key.OnPressed('E', fn)`](ref:hook/Key.OnPressed), [`Key.OnReleased`](ref:hook/Key.OnReleased) | `fn(player)` runs on the server, for every player. No command name, description or input mapper. |
| `IsControlJustPressed` in a frame loop, for a key | [`Key.OnPressed`](ref:hook/Key.OnPressed) on the server, or [`Key.WasPressed(key)`](ref:function/Key.WasPressed@ingame) in an in-game function | Keys by name (`'E'`, `'F5'`) or Windows key number. |
| `DisableControlAction` every frame | [`player:DisableControls(controls, pad?)`](ref:method/Player:DisableControls) | Until `task:Cancel()`. Per player. |
| `RequestModel` and a `HasModelLoaded` loop | [`player:Preload({ models = { ... } })`](ref:method/Player:Preload) | A task; `:Await()` waits until all are loaded. |

### Vehicles and entities

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `CreateVehicle(model, x, y, z, heading, ...)` | [`Vehicle.Create(model, position, heading?)`](ref:function/Vehicle.Create) | A model name or its 64-bit key. The server keeps it. |
| `GetAllVehicles()`, `GetAllPeds()`, `GetAllObjects()` | [`Vehicle.All()`](ref:function/Vehicle.All), [`Ped.All()`](ref:function/Ped.All), [`Object.All()`](ref:function/Object.All) | `Entity.All()` for all of them. |
| `DeleteEntity(entity)` | [`entity:Delete()`](ref:method/Entity:Delete) | |
| `DoesEntityExist(entity)` | [`entity:Exists()`](ref:method/Entity:Exists) | By id: `Entity.Get(id) ~= nil`. |
| `GetEntityCoords`, `SetEntityCoords` | [`entity:GetPosition()`](ref:method/Entity:GetPosition), [`entity:SetPosition(position)`](ref:method/Entity:SetPosition) | |
| `SetEntityVisible(entity, false)`, to hide a player or an entity from others | [`player:SetHidden(hidden)`](ref:method/Player:SetHidden), [`entity:SetHidden(hidden)`](ref:method/Entity:SetHidden) | On the server: sent to no game, so nothing can show it. Their own game still draws them. |
| `AttachEntityToEntity`, `DetachEntity` | [`object:AttachTo(target, options)`](ref:method/Object:AttachTo), [`vehicle:AttachTo`](ref:method/Vehicle:AttachTo), [`player:AttachTo`](ref:method/Player:AttachTo) | Once, on the server: every game shows it, later ones too. `Detach()` lets go. |
| `SetEntityCollision(object, false)` | [`object:SetCollision(on)`](ref:method/Object:SetCollision) | For objects; freeze it too. |
| Target options with `canInteract` and `onSelect` or `action` | [`Interaction.Create`](ref:function/Interaction.Create) with a list of options | `id`, `label`, `canInteract`, `action`, `data` for each. Both functions run on the server. |
| A target on every vehicle, ped or player | [`Interaction.CreateOnEvery`](ref:function/Interaction.CreateOnEvery) | `'Vehicle'`, `'Ped'`, `'Object'` or `'Player'`. |
| A target zone | `Interaction.Create(area, options)` | An `Area`, or a place with a `radius`. |
| A target on a prop model (`addModel`, `AddTargetModel`) | [`Interaction.CreateOnModel(model, options)`](ref:function/Interaction.CreateOnModel) | Each game finds the objects; `Interaction.OnUsed` gives the place used. One for each model. |
| `FreezeEntityPosition(vehicle, on)` | [`vehicle:SetFrozen(on)`](ref:method/Vehicle:SetFrozen) | Peds, objects and players have their own `SetFrozen`. |
| `SetEntityInvincible(vehicle, on)` | [`vehicle:SetInvincible(on)`](ref:method/Vehicle:SetInvincible) | Once, on the server. |
| `StartVehicleAlarm(vehicle)`, `IsVehicleAlarmActivated(vehicle)` | [`vehicle:SetAlarm(true)`](ref:method/Vehicle:SetAlarm), [`vehicle:IsAlarmOn()`](ref:method/Vehicle:IsAlarmOn) | Once, on the server: every game near hears it. [`Vehicle.OnAlarmChanged`](ref:hook/Vehicle.OnAlarmChanged) says when one goes off. |
| `GetEntityBoneIndexByName` with `GetWorldPositionOfEntityBone` | [`entity:GetBonePosition(bone)`](ref:method/Entity:GetBonePosition), [`entity:AskBone(bone)`](ref:method/Entity:AskBone) | On the server, by name. The names are GTA VI's own: print `entity:GetBones()`. |
| `GetPedBoneCoords` | [`player:AskBone(bone)`](ref:method/Player:AskBone) | A promise. |
| `GetModelDimensions` | [`Model.GetSize(model)`](ref:function/Model.GetSize), [`entity:GetSize()`](ref:method/Entity:GetSize) | Nil until a game was asked once. |
| `SetVehicleEnginePowerMultiplier`, `ModifyVehicleTopSpeed`, `SetVehicleReduceGrip`, `SetVehicleHandlingFloat` | [`vehicle:SetHandling({ power, topSpeed, grip })`](ref:method/Vehicle:SetHandling) | Percent of the model's own, on the server, for every driver. No brakes, steering or suspension. |
| `GetEntityHeading`, `SetEntityHeading` | [`entity:GetHeading()`](ref:method/Entity:GetHeading), [`entity:SetHeading(heading)`](ref:method/Entity:SetHeading) | Degrees. |
| `GetEntityRotation`, `SetEntityRotation` | [`entity:GetRotation()`](ref:method/Entity:GetRotation), [`entity:SetRotation(rotation)`](ref:method/Entity:SetRotation) | Degrees: `x` pitch, `y` roll, `z` heading, each -180 to 180. The server keeps it and every game shows it; a ped shows its heading only. |
| `SetVehicleDoorOpen`, `SetVehicleDoorShut`, `GetVehicleDoorAngleRatio` (open or not) | [`vehicle:SetDoorOpen(door, open)`](ref:method/Vehicle:SetDoorOpen), [`vehicle:IsDoorOpen(door)`](ref:method/Vehicle:IsDoorOpen), [`vehicle:GetOpenDoors()`](ref:method/Vehicle:GetOpenDoors) | Doors 0 to 31 (front left 0, rear left 1, front right 2, rear right 3, hood 4, boot 5, as read on one car; 6 and up a vehicle's further doors). No angle, no loose or instant flag; `false, 'destroyed'` on a wreck. |
| `GetEntityVelocity`, `SetEntityVelocity`, `GetEntitySpeed` | [`entity:GetVelocity()`](ref:method/Entity:GetVelocity), [`entity:SetVelocity(velocity)`](ref:method/Entity:SetVelocity), [`entity:GetSpeed()`](ref:method/Entity:GetSpeed) | Metres per second. |
| `GetEntityModel(entity)` | [`entity.Model`](ref:property/Entity.Model) | The 64-bit model key. Compare with `Hash.Model(name)`. |
| `GetEntityType(entity)` | [`entity.Kind`](ref:property/Entity.Kind) | `'vehicle'`, `'ped'`, `'object'` or `'pickup'`. |
| `GetEntityPopulationType(entity)` | [`entity:IsFromStreets()`](ref:method/Entity:IsFromStreets) | |
| `NetworkGetEntityOwner(entity)` | [`entity:GetSimulator()`](ref:method/Entity:GetSimulator) | A `Player` or nil. |
| `SetEntityOrphanMode(entity, mode)` | [`entity:SetLifetime(mode)`](ref:method/Entity:SetLifetime) | `'resource'`, `'creator'` or `'forever'`. |
| `GetEntityRoutingBucket`, `SetEntityRoutingBucket` | [`entity:GetBucket()`](ref:method/Entity:GetBucket), [`entity:SetBucket(bucket)`](ref:method/Entity:SetBucket) | |
| Network ids, entity handles | [`entity.Id`](ref:property/Entity.Id) | One id per entity, the same in every resource. |
| `GetIsVehicleEngineRunning`, `SetVehicleEngineOn` | [`vehicle:IsEngineOn()`](ref:method/Vehicle:IsEngineOn), [`vehicle:SetEngineOn(on)`](ref:method/Vehicle:SetEngineOn) | |
| `GetVehicleDoorLockStatus`, `SetVehicleDoorsLocked` | [`vehicle:IsLocked()`](ref:method/Vehicle:IsLocked), [`vehicle:SetLocked(locked)`](ref:method/Vehicle:SetLocked) | A boolean, not a lock status number. |
| `GetVehicleEngineHealth`, `SetVehicleEngineHealth` | [`vehicle:GetEngineHealth()`](ref:method/Vehicle:GetEngineHealth), [`vehicle:SetEngineHealth(health)`](ref:method/Vehicle:SetEngineHealth) | |
| `GetVehicleBodyHealth`, `SetVehicleBodyHealth` | [`vehicle:GetBodyHealth()`](ref:method/Vehicle:GetBodyHealth), [`vehicle:SetBodyHealth(health)`](ref:method/Vehicle:SetBodyHealth) | |
| `GetPedInVehicleSeat(vehicle, seat)` | [`vehicle:GetOccupant(seat)`](ref:method/Vehicle:GetOccupant) | A `Player`, a `Ped` or nil. |

### Peds

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `CreatePed(type, model, x, y, z, heading, ...)` | [`Ped.Create(model, position, heading?)`](ref:function/Ped.Create) | No ped type. |
| `CreatePedInsideVehicle(vehicle, type, model, seat, ...)` | [`Ped.CreateInVehicle(model, vehicle, seat?)`](ref:function/Ped.CreateInVehicle) | |
| `GetEntityHealth`, `SetEntityHealth` | [`ped:GetHealth()`](ref:method/Ped:GetHealth), [`ped:SetHealth(health)`](ref:method/Ped:SetHealth) | |
| `GetEntityMaxHealth`, `SetPedMaxHealth` | [`ped:GetMaxHealth()`](ref:method/Ped:GetMaxHealth), [`ped:SetMaxHealth(max)`](ref:method/Ped:SetMaxHealth) | |
| `GetPedArmour`, `SetPedArmour` | [`ped:GetArmour()`](ref:method/Ped:GetArmour), [`ped:SetArmour(armour)`](ref:method/Ped:SetArmour) | |
| `IsEntityDead`, `IsPedDeadOrDying` | [`ped:IsDead()`](ref:method/Ped:IsDead) | |
| `GetEntityInvincible`, `SetEntityInvincible` | [`ped:IsInvincible()`](ref:method/Ped:IsInvincible), [`ped:SetInvincible(on)`](ref:method/Ped:SetInvincible) | |
| `FreezeEntityPosition`, `IsEntityPositionFrozen` | [`ped:SetFrozen(on)`](ref:method/Ped:SetFrozen), [`ped:IsFrozen()`](ref:method/Ped:IsFrozen) | Objects too: [`object:SetFrozen(on)`](ref:method/Object:SetFrozen). |
| `GiveWeaponToPed`, `RemoveAllPedWeapons`, `RemoveWeaponFromPed`, `GetSelectedPedWeapon` | [`ped:GiveWeapon(weapon)`](ref:method/Ped:GiveWeapon), [`ped:RemoveWeapon()`](ref:method/Ped:RemoveWeapon), [`ped:GetWeapon()`](ref:method/Ped:GetWeapon) | One weapon in its hands. |
| `GetVehiclePedIsIn`, `SetPedIntoVehicle` | [`ped:GetVehicle()`](ref:method/Ped:GetVehicle), [`ped:PutInVehicle(vehicle, seat?)`](ref:method/Ped:PutInVehicle) | `ped:GetSeat()` for the seat. |
| `TaskEnterVehicle`, `TaskLeaveVehicle` | [`ped:EnterVehicle(vehicle, seat?)`](ref:method/Ped:EnterVehicle), [`ped:LeaveVehicle()`](ref:method/Ped:LeaveVehicle) | |
| `TaskGoToCoordAnyMeans`, `TaskGoStraightToCoord`, `TaskFollowNavMeshToCoord` | [`ped:GoTo(position, speed?)`](ref:method/Ped:GoTo) | 1 walks, 2 runs. |
| `TaskGoToEntity` | [`ped:Follow(target, distance?, speed?)`](ref:method/Ped:Follow) | |
| `TaskFollowToOffsetOfEntity` | [`ped:FollowAtOffset(target, offset, speed?)`](ref:method/Ped:FollowAtOffset) | |
| `TaskCombatPed` | [`ped:Attack(target)`](ref:method/Ped:Attack) | A player or another ped. |
| `TaskPlayAnim(ped, dictionary, name, ...)` | [`ped:PlayAnimation(dictionary, name, options?)`](ref:method/Ped:PlayAnimation) | `options = { duration, flags, aiFlags, ikFlags, blendInDuration, blendOutDuration }`, the game's own flags. The blends are durations in milliseconds, not the old blend speeds. |
| `TaskStandStill`, `TaskWanderStandard` | [`ped:StandStill()`](ref:method/Ped:StandStill), [`ped:Wander()`](ref:method/Ped:Wander) | |
| `ClearPedTasks`, `ClearPedTasksImmediately`, `ClearPedSecondaryTask` | [`ped:ClearTask()`](ref:method/Ped:ClearTask) | |
| `AddRelationshipGroup(name)` | [`RelationshipGroup.Create(name)`](ref:function/RelationshipGroup.Create) | Returns the group. |
| `SetRelationshipBetweenGroups(level, a, b)` | [`group:SetFeeling(other, feeling)`](ref:method/RelationshipGroup:SetFeeling) | A word (`'hate'`, `'like'`...), not a number. |
| `GetRelationshipBetweenGroups`, `ClearRelationshipBetweenGroups` | [`group:GetFeeling(other)`](ref:method/RelationshipGroup:GetFeeling), [`group:ClearFeeling(other)`](ref:method/RelationshipGroup:ClearFeeling) | |
| `SetPedRelationshipGroupHash`, `GetPedRelationshipGroupHash` | [`ped:SetGroup(group)`](ref:method/Ped:SetGroup), [`ped:GetGroup()`](ref:method/Ped:GetGroup) | |

### Appearance: clothes, faces, hair, make-up and tattoos

GTA VI dresses a person differently from GTA V. A person is a model wearing **pieces** of its own
wardrobe, each a 32-bit hash: the head, eyes, hair, a shirt, a hat, a tattoo. There are no
drawable or texture numbers, no props apart from clothes, no head blend or face sliders and no
colour indexes: another colour is another piece, or the same piece with a colour key. A player's look is their skin: the server keeps
it for their account and every game shows it. See [Characters and clothing](characters.md).

| FiveM (GTA V) | ROME VI | Note |
| --- | --- | --- |
| `SetPedComponentVariation`, `SetPedDefaultComponentVariation`, `SetPedRandomComponentVariation` | [`player:SetSkin({ model, pieces })`](ref:method/Player:SetSkin) | Clothes are pieces of the model's wardrobe, listed by category in the catalog's [peds](/catalog/peds) and [clothing](/catalog/clothing). Back to the model as the game makes it: a skin with no pieces; to the game's own character: [`player:ClearSkin()`](ref:method/Player:ClearSkin). |
| `SetPedPropIndex`, `ClearPedProp`, `ClearAllPedProps` | the same: hats, glasses, watches and jewellery are pieces | [`KNOCK_OFF_PED_PROP`](ref:native/KNOCK_OFF_PED_PROP) exists. |
| `GetNumberOfPedDrawableVariations`, `GetNumberOfPedPropDrawableVariations` | [`#Wardrobe.GetPieces(model, category)`](ref:function/Wardrobe.GetPieces), or the `count` of [`Wardrobe.GetCategories(model)`](ref:function/Wardrobe.GetCategories) | A component or a prop slot is a category, a drawable is a piece: `Wardrobe.GetPieces(model, category)[index]`. |
| `GetNumberOfPedTextureVariations`, `GetNumberOfPedPropTextureVariations`, `GetPedTextureVariation`, `GetPedPropTextureIndex` | [`Wardrobe.GetVariants(model, piece)`](ref:function/Wardrobe.GetVariants) for a piece's colour keys; a skin's `variants` wears one | No texture numbers: another colour of a shop garment is another piece of the same category; the city's people's pieces have colour keys. |
| `GetPedDrawableVariation`, `GetPedPropIndex` | the piece of [`player:GetSkin()`](ref:method/Player:GetSkin)`.pieces` whose [`Wardrobe.GetCategory(piece)`](ref:function/Wardrobe.GetCategory) is that category | |
| A menu that loops over components 0 to 11 and props 0 to 7 | a loop over [`Wardrobe.GetCategories(model)`](ref:function/Wardrobe.GetCategories) | Each category has its `name` (or hash), `group`, `count` and whether a person wears several of it at once (tattoos). |
| `GetNumHairColors`, `GetNumMakeupColors`, `GetNumHeadOverlayValues` | `#Wardrobe.GetPieces(model, 'haircolor')`, and the same for the make-up and tattoo categories | |
| `SetPedHeadBlendData`, `SetPedFaceFeature`, `GetPedHeadBlendData` | none | A face is a head piece with its eyes, teeth and eye caps, and a skin piece. No blends, no sliders. |
| `SetPedHeadOverlay`, `SetPedHeadOverlayColor`, `GetPedHeadOverlayValue` | a piece of each category: beard, moustache, eyebrows, lipstick, eyeliner, eyeshadow, blush | Listed in the catalog's [hair, make-up and tattoos](/catalog/styles). |
| `SetPedHairColor` (colour and highlight), `GetPedHairRgbColor`, `GetPedMakeupRgbColor` | a colour piece beside the hair, beard or eyebrows (`haircolor`, `beardcolor`, `browscolor`) | No RGB values and no colour indexes. |
| `SetPedEyeColor`, `GetPedEyeColor` | another eyes piece | |
| `AddPedDecorationFromHashes` (tattoos, hair fades) | a tattoo piece in the skin's `pieces` | A tattoo's category is its body zone; there are no collections. Taking one off is a skin without it. |
| `ClearPedDecorations` | a skin without the tattoos | [`CLEAR_PED_DECORATIONS`](ref:native/CLEAR_PED_DECORATIONS) exists; what it clears in GTA VI is not known. |
| `SetPlayerModel` | [`player:SetSkin({ model = name })`](ref:method/Player:SetSkin) | Kept and shown to everyone. |
| Reading what a ped wears | [`_IS_PED_WEARING_ITEM_IN_CATEGORY`](ref:native/_IS_PED_WEARING_ITEM_IN_CATEGORY), [`_GET_KIT_CATEGORY`](ref:native/_GET_KIT_CATEGORY), [`_GET_ITEMSLOT_KIT_FOR_PED`](ref:native/_GET_ITEMSLOT_KIT_FOR_PED), or [`player:GetSkin()`](ref:method/Player:GetSkin) | The skin is what the server knows. |
| A clothing shop's try-on | [`player:PreviewSkin(skin, position, heading)`](ref:method/Player:PreviewSkin) | A person only that player sees, not saved. |
| `DisplayRadar` | [`_SET_SHOW_MINIMAP_OVERRIDE`](ref:native/_SET_SHOW_MINIMAP_OVERRIDE) in an in-game function | Which value hides the radar is not yet confirmed in the game. |

A native that changes clothes in one game changes that game only: the other players keep seeing
the skin the server keeps. Port an appearance resource by keeping its menus and its saved looks,
and turning each saved look into a skin: a model and a list of pieces.

### Objects, pickups and doors

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `CreateObject`, `CreateObjectNoOffset` | [`Object.Create(model, position)`](ref:function/Object.Create) | |
| `CreatePickup` | [`Pickup.Create(model, position, respawnMs?)`](ref:function/Pickup.Create) | The respawn time in milliseconds. [`Pickup.OnCollected`](ref:hook/Pickup.OnCollected) says who took it. |
| `AddDoorToSystem(hash, model, x, y, z, ...)` | [`Door.Add(name, model, position)`](ref:function/Door.Add) | A name of the resource's choosing, not a hash. |
| `DoorSystemSetDoorState`, `DoorSystemGetDoorState` | [`door:SetLocked(locked)`](ref:method/Door:SetLocked), [`door:IsLocked()`](ref:method/Door:IsLocked) | A boolean. |
| `DoorSystemSetOpenRatio`, `DoorSystemSetHoldOpen`, `DoorSystemSetAutomaticRate`, `SetEntityHeading` on a vault door | [`door:SetOpen(open, { seconds })`](ref:method/Door:SetOpen) | On the server, the same for everyone; late joiners find it so. The game does not shut it by itself. |
| `IsDoorRegisteredWithSystem(hash)` | `Door.Get(name) ~= nil` | |
| `RemoveDoorFromSystem(hash)` | [`door:Remove()`](ref:method/Door:Remove) | |
| `AddBlipForCoord`, `AddBlipForRadius`, `AddBlipForEntity` | [`Blip.Create(target, options)`](ref:function/Blip.Create) | Made on the server, for everyone or `visibleTo`. |
| `BeginTextCommandSetBlipName` and `EndTextCommandSetBlipName` | The blip's `label`, [`blip:SetLabel(label)`](ref:method/Blip:SetLabel) | Plain words, 1 to 64 bytes. |
| `SetBlipColour` | The blip's `colour`, [`blip:SetColour(colour)`](ref:method/Blip:SetColour) | `red`, `green`, `blue`, `yellow` or `white`, not a number. |

### Routing buckets

| FiveM | ROME VI | Note |
| --- | --- | --- |
| A bucket's number | [`Bucket.Get(number)`](ref:function/Bucket.Get) | Every argument that takes a bucket takes its number too. |
| `SetRoutingBucketPopulationEnabled(bucket, enabled)` | [`bucket:SetPopulationEnabled(enabled)`](ref:method/Bucket:SetPopulationEnabled) | |
| `SetRoutingBucketEntityLockdownMode(bucket, mode)` | [`bucket:SetEntityLockdown(mode)`](ref:method/Bucket:SetEntityLockdown) | `'inactive'`, `'relaxed'` or `'strict'`. |

Time and weather are each bucket's, kept by the server and sent to its players' games:
[`bucket:SetWeather('CLEAR')`](ref:method/Bucket:SetWeather),
[`bucket:SetTime(hour, minute)`](ref:method/Bucket:SetTime),
[`bucket:SetTimeFrozen(frozen)`](ref:method/Bucket:SetTimeFrozen), and
[`bucket:SetTimeSpeed(speed)`](ref:method/Bucket:SetTimeSpeed) for a script that set how long a
game minute lasts. A resource that synced the weather and the time to every game becomes those
calls on `Bucket.Get(0)`, the main world, which the server's owner allows with
[`set resources_set_weather_time on`](ref:setting/resources_set_weather_time) (without it, the
main world keeps the server's clock and weather, and the calls raise). A bucket nobody is in closes after
a while, and its entities are deleted; [`Bucket.OnClosed`](ref:hook/Bucket.OnClosed) says when.
See [Routing buckets](routing-buckets.md).

### Data and the web

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `SetResourceKvp`, `SetResourceKvpInt`, `SetResourceKvpFloat` | [`Storage.Set(key, value)`](ref:function/Storage.Set) | Any JSON value: a string, a number, a boolean or a table. |
| `GetResourceKvpString`, `GetResourceKvpInt`, `GetResourceKvpFloat` | [`Storage.Get(key)`](ref:function/Storage.Get) | |
| `DeleteResourceKvp(key)` | `Storage.Set(key, nil)` | |
| oxmysql `MySQL.query` | [`Database.Query(sql, params?)`](ref:function/Database.Query) | Returns the rows at once: no `.await`, no callback. |
| oxmysql `MySQL.scalar` | [`Database.Scalar(sql, params?)`](ref:function/Database.Scalar) | |
| oxmysql `MySQL.insert` | [`Database.Insert(sql, params?)`](ref:function/Database.Insert) | The new row's id. |
| oxmysql `MySQL.update` | [`Database.Execute(sql, params?)`](ref:function/Database.Execute) | How many rows changed. |
| oxmysql `MySQL.transaction` | [`Database.Transaction(statements)`](ref:function/Database.Transaction) | Each statement `{ sql = ..., params = { ... } }`. |
| `PerformHttpRequest(url, cb, method, body, headers)` | [`Http.Request(options)`](ref:function/Http.Request), [`Http.Get`](ref:function/Http.Get), [`Http.Post`](ref:function/Http.Post) | A promise of one response table: `:Await()` in a thread, or `:Then(fn)`. |
| `json.encode`, `json.decode` | [`Json.Encode(value)`](ref:function/Json.Encode), [`Json.Decode(text)`](ref:function/Json.Decode) | |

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
| `vector2`, `vector3`, `vector4`, `vec2`, `vec3`, `vec4` | [`Vector2`](ref:class/Vector2), [`Vector3`](ref:class/Vector3), [`Vector4`](ref:class/Vector4) | `Vector3(x, y, z)`. |
| `#(a - b)` | [`a:Distance(b)`](ref:method/Vector3:Distance) | `#v` is [`v:Length()`](ref:method/Vector3:Length). |
| `norm(v)` | [`v:Normalized()`](ref:method/Vector3:Normalized) | |
| `GetDistanceBetweenCoords(x1, y1, z1, x2, y2, z2, true)`, `Vdist(...)` | [`a:Distance(b)`](ref:method/Vector3:Distance) | With `Vector3(x1, y1, z1)` and `Vector3(x2, y2, z2)`. |
| `GetDistanceBetweenCoords(..., false)` | [`a:ToVector2():Distance(b:ToVector2())`](ref:method/Vector2:Distance) | Height left out. |
| `Vdist2(...)` | `(a - b):Dot(a - b)` | The square of the distance, for comparing with a radius squared. |
| `GetRandomIntInRange(a, b)` | `math.random(a, b - 1)` | From `a` up to, not including, `b`: Lua's bounds are both included. |
| `GetRandomFloatInRange(a, b)` | `a + math.random() * (b - a)` | |
| `v.xy`, `v.xyz` | [`v:ToVector2()`](ref:method/Vector3:ToVector2), [`v:ToVector3()`](ref:method/Vector4:ToVector3) | |
| `GetHashKey(name)`, `` `name` `` | [`Hash.Of(name)`](ref:function/Hash.Of) | The 32-bit hash: weapons, relationship groups, controls, weather. |
| `GetHashKey(model)` for a model | The model's name, or [`Hash.Model(name)`](ref:function/Hash.Model) | GTA VI's models have 64-bit keys. A 32-bit hash where a model goes is simply the wrong number. |

### Pages

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `SendNUIMessage(data)` in a client script | [`Nui.Send(player, data)`](ref:function/Nui.Send), [`Nui.SendAll(data)`](ref:function/Nui.SendAll) | On the server. In an in-game function, [`Nui.Send(data)`](ref:function/Nui.Send@ingame). |
| `SetNuiFocus(focus, cursor)` | [`Nui.SetFocus(player, focus, cursor?)`](ref:function/Nui.SetFocus) | In an in-game function, [`Nui.SetFocus(focus, cursor?)`](ref:function/Nui.SetFocus@ingame). |
| `RegisterNUICallback(name, function(data, cb) ... end)` | [`Nui.OnCallback(name, function(player, data) ... end)`](ref:hook/Nui.OnCallback) | On the server. The handler returns the answer: there is no `cb`. |
| In the page: `fetch('https://' + GetParentResourceName() + '/name', ...)` | [`Nui.call(name, data)`](ref:page/call) | A promise of the answer, already parsed. |
| In the page: a `message` event listener | [`Nui.onMessage(fn)`](ref:page/onMessage) | |
| In the page: `GetParentResourceName()` | [`Nui.resource`](ref:page/resource) | |

The page's HTML and CSS stay as they are; only its calls to the resource change. See
[Pages](pages.md).

## Events

The server's events become hooks on their class. The handler gets the player, never `source`.

| FiveM | ROME VI | Note |
| --- | --- | --- |
| `playerJoining` | [`Player.OnJoining(fn(player))`](ref:hook/Player.OnJoining) | Not for players already here when the resource starts: loop `Player.All()` at the top of the script for those. |
| `playerDropped` | [`Player.OnLeft(fn(player, reason))`](ref:hook/Player.OnLeft) | `reason` is `'left'`, `'disconnected'`, `'reconnected'`, `'kicked'` or `'crashed'`. |
| spawnmanager's `playerSpawned` | [`Player.OnSpawned(fn(player))`](ref:hook/Player.OnSpawned) | |
| `onResourceStart` | [`Resource.OnStarted(fn(name))`](ref:hook/Resource.OnStarted) | |
| `onResourceStop` | [`Resource.OnStopping(fn(name))`](ref:hook/Resource.OnStopping) | The one handler that cannot wait. |
| `entityCreated`, `entityRemoved` | [`Entity.OnCreated`](ref:hook/Entity.OnCreated), [`Entity.OnRemoved`](ref:hook/Entity.OnRemoved) | |
| `explosionEvent` | [`World.OnExplosion(fn(explosion))`](ref:hook/World.OnExplosion) | It hears; to refuse a type, [`World.SetExplosionAllowed`](ref:function/World.SetExplosionAllowed). |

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
([`Player.OnDied`](ref:hook/Player.OnDied)) and hits
([`Player.OnDamaged`](ref:hook/Player.OnDamaged)), seats
([`Vehicle.OnEntered`](ref:hook/Vehicle.OnEntered), [`Vehicle.OnLeft`](ref:hook/Vehicle.OnLeft)),
wrecks ([`Vehicle.OnDestroyed`](ref:hook/Vehicle.OnDestroyed)), peds' hits, deaths and tasks
([`Ped.OnDamaged`](ref:hook/Ped.OnDamaged), [`Ped.OnDied`](ref:hook/Ped.OnDied),
[`Ped.OnTaskEnded`](ref:hook/Ped.OnTaskEnded)), pickups, projectiles and fire. See
[Events](events.md).

Four hooks ask: [`Vehicle.OnProposed`](ref:hook/Vehicle.OnProposed),
[`Vehicle.OnEntering`](ref:hook/Vehicle.OnEntering),
[`Pickup.OnPickingUp`](ref:hook/Pickup.OnPickingUp) and
[`Streets.OnProposed`](ref:hook/Streets.OnProposed). Where a FiveM handler called `CancelEvent()`,
a handler of one of these returns `false`. One refusal is enough.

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
| `PlayerPedId()` | On the server, the player itself; in an in-game function, [`Native.Player.PLAYER_PED_ID()`](ref:native/PLAYER_PED_ID) | A `Player` given where a native wants a ped arrives as that player's ped. |
| `Citizen.InvokeNative(0x..., ...)` | none | No call by hash. |
| A native that a class does | The class's method | `player:SetArmour(100)` is the armour: the server keeps it and every game agrees. A native changes one game only. |

Many natives share a name with GTA V's, and some of those take other arguments; some of GTA V's
are not in GTA VI at all. Look each one up in the reference: its domain, its parameters, whether
it exists. A native returns that game's own handles, which mean nothing on the server or in
another player's game. See [Natives](natives.md).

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

**It shows something**: a HUD, a menu, a notification, text. That is a [page](pages.md), fed
with `Nui.Send`.

**It listens for input.** A menu is a page with the focus (`Nui.SetFocus`) calling back with
`Nui.call`. A key is [`Key.OnPressed`](ref:hook/Key.OnPressed) on the server:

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

What truly needs the game every frame becomes an [in-game function](in-game-functions.md). It is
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

Inside, only these: `Native`, `Thread.Wait`, `Timer.Now`, `Key.IsDown`, `Key.WasPressed`,
`Key.WasReleased`, `Nui.Send`, `Nui.SetFocus`, `Nui.OnCallback`, `Server.Report`,
`Server.OnMessage`, `Json`, `Hash`, the vectors, `Resource.Name` and the language's own library. It
cannot use a local variable of the server script. Where a FiveM client sent `TriggerServerEvent`,
an in-game function calls [`Server.Report(data)`](ref:function/Server.Report@ingame) and the
server hears it with [`task:OnReport(fn)`](ref:method/Task:OnReport). What it reports is the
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
| `ExecuteCommand('add_principal ...')`, a framework's add-permission or add-ACE call | [`Command.Run`](ref:function/Command.Run) with `add_ace`, `remove_ace`, `add_principal`, `remove_principal` | The owner allows the resource each command once in `permissions.toml` (`allow = ["command.add_principal"]` under `[permissions.resource.<name>]`). It runs after the tick, lasts until a restart, and writes nothing to `permissions.toml`: what must last is kept by the resource and added again when it starts. See [Permissions](permissions.md#changing-permissions-while-the-server-runs). |
| `SaveResourceFile` | [`Storage`](ref:class/Storage), [`Database`](ref:class/Database) | No API writes a resource's own folder, so an update of the resource loses nothing. Created zones, a config edited in game: kept as data and merged over the Lua config when the resource starts. |
| The `chat` resource, `chat:addMessage`, chat themes | The example resource `chat`, its exports `Send(target, author, text)` and `Clear(target)` | ROME VI has no chat of its own. A command's answer reaches [`Command.OnReply`](ref:hook/Command.OnReply). See [Commands](commands.md#replies). |
| `loadscreen`, a queue's loading page | none | The game's own loading screen shows while assets download. A page that must be on top (a character screen) is opened by its resource after the others have closed. |
| `SetPedToRagdoll`, `SetPedCanRagdoll`, `IsPedRagdoll` | Natives: `PED.SET_PED_CAN_RAGDOLL`, `PED.IS_PED_RAGDOLL`, `TASK.TASK_KNOCKED_OUT` | A ragdoll on demand is not known yet. See [Players](players.md#ragdoll-walk-and-other-body-states). |
| `SetPedMovementClipset`, walk styles | Natives: `PED._SET_PED_WALK_STYLE`, `PED._CLEAR_PED_WALK_STYLE` | Which numbers the game takes is not known yet. GTA V's clip set names do not exist. Set it again in `Player.OnSpawned`. |
| `GetVehicleFuelLevel`, `SetVehicleFuelLevel`, a fuel resource's state bag | [`vehicle:SetData('fuel', level)`](ref:method/Entity:SetData), [`vehicle:GetData('fuel')`](ref:method/Entity:GetData) | For a resource with a fuel system of its own. The game's own tank is the server's: [`vehicle:GetFuel()`](ref:method/Vehicle:GetFuel), [`vehicle:SetFuel(level)`](ref:method/Vehicle:SetFuel), 0 to 1 ([Vehicles](vehicles.md#fuel)). |
| `SetVehicleHandlingFloat`, `ModifyVehicleTopSpeed`, `SetVehicleCheatPowerIncrease` | Natives in the simulating game, again on [`Entity.OnSimulatorChanged`](ref:hook/Entity.OnSimulatorChanged) | Only power, top speed and grip have natives. See [Vehicles](vehicles.md#handling). |
| `GetModelDimensions` | Native `MISC.GET_MODEL_DIMENSIONS` through `player.Native.Await` | One answer per model, kept by the script. See [Natives](natives.md#asking-a-game-what-the-server-cannot-know). |
| `GetEntityBoneIndexByName`, `GetWorldPositionOfEntityBone` | Natives `ENTITY.GET_ENTITY_BONE_INDEX_BY_NAME`, `ENTITY.GET_WORLD_POSITION_OF_ENTITY_BONE` | Asked of a game that has the entity. GTA V's bone names do not carry over; this game's are not known yet. |
| `PlaySoundFrontend`, `PlaySoundFromCoord` | A page plays the sound | The game's own named sounds are not usable yet. A sound at a place is a volume by distance. See [Pages](pages.md#playing-a-sound-from-the-server). |
| `DrawText3D` (`SetDrawOrigin` and `DrawText`) | An in-game function projects the place, a page draws the text | There is no text-drawing native. See [Pages in the world](world-pages.md#text-over-a-place-or-a-player). |
| `SetBlipRoute` | A waypoint at the blip's place | See [Blips and markers](blips-and-markers.md#the-players-waypoint). A route tied to one blip in its own colour is not known yet. |
| GTA V's weather names (`EXTRASUNNY`, `RAIN`) | [`bucket:SetWeather`](ref:method/Bucket:SetWeather) with GTA VI's | This game's weather names are not known yet. See [Routing buckets](routing-buckets.md). |
| A phone resource's "open the phone" | none yet | Which natives bring the player's own phone up is not known yet. The server hears the phone open and close. See [The phone](phone.md). |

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
- **State bags.** A table in the server script, keyed by the object.
- **Other manifest keys.** Only the ones above: no loading screens. Assets stream in the game's
  own formats only; nothing converts GTA V's.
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
- Animation flags are GTA VI's own and passed as they are. Clip names are never carried over:
  pick them from [Emotes and item animations](emotes-and-item-animations.md) or [the catalog's
  animations](/catalog/animations). A blend is a duration in milliseconds (`blendInDuration`), not a blend speed.
- Coordinates from GTA V's map mean nothing in GTA VI's.

Replace each name with GTA VI's. Where GTA VI's is not known, leave the feature out and say so.

## Checklist

1. Read the whole resource first: the manifest, every client script, every server script, the
   page. Sort what the client scripts do under the headings of
   [Moving a client script](#moving-a-client-script).
2. Write `manifest.lua`: `scripts`, `files`, `ui_page`, `dependencies`; delete every other key.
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

## With an AI assistant

The server package ships a skill for Claude Code, `port-fivem-resource`, that follows this page
resource by resource. The ROME VI docs MCP server (`https://api.romevi.net/mcp`) lets any AI tool
look up every class, function, native and setting instead of guessing. Whoever does the port, the
rules are the same: never invent a name or a native, decide on the server, and finish with a list
of what moved, what was dropped and why, and what needs testing in the game.
