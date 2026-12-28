---
title: Porting from ZexM (SixM)
description: Moving a ZexM resource, or one written when it was called SixM, to ROME VI's API. What stays, what changes, the SixM and ZEX calls side by side with ours, a before and after, and a checklist.
audience: developers
order: 25
section: Moving over
---

# Porting from ZexM (SixM)

For resources with `fxmanifest.lua` and calls that start with `SixM.` or `ZEX.`. ZexM was called SixM before,
and scripts keep the old name in their calls. A resource with `resource.toml` and `.luau` files belongs to
[another platform that had that name](porting-fastermp.md).

This page follows ZexM's public documentation of December 2026. Read [what changes wherever you come
from](porting-overview.md#what-changes-wherever-you-come-from) first. The calls ZexM shares with FiveM
(`CreateThread`, `RegisterCommand`, exports, `json`, vectors) are in the [FiveM guide](porting.md#where-each-call-goes),
and only the ones used most are repeated here.

## What stays the same

- The game is the same one: names of models and weapons, and places on the map, carry over.
- The server decides about weapons, health, vehicles' state, weather and time, and your resource tells it from
  a server script. Most `SixM.` calls have a method here that does the same.
- Commands with ACE permissions, exports, routing buckets, promises and pages.
- A page's HTML and CSS.

## What is different

- **No client scripts.** `client_script` and the client half of `shared_script` go. What they did moves to the
  server, an in-game function or a page.
- **No net events and no `source`.** `TriggerServerEvent` pairs become one handler that gets the `Player`.
- **Nothing to turn on.** There are no `6m_` settings that a script depends on. What the reference lists works on
  every server; where an owner can forbid something, the reference says so.
- **An unknown call is an error.** It does not answer `0` or `false`: the script stops with
  `attempt to call a nil value`, and the console names the line.
- **The database is SQLite and built in**, not MariaDB. There is nothing to install and no `MySQL` table.
- **Players' accounts are ROME VI portal accounts** ([`player.Account`](ref:property/Player.Account)), not the `license:` of a ZexM account.
- **The language is Pluto**, a superset of Lua 5.5, for every script.

## The manifest

```lua before
-- fxmanifest.lua
fx_version 'cerulean'

shared_script 'config.lua'
client_script 'client/*.lua'
server_script 'server/*.lua'
ui_page 'html/index.html'
files { 'html/index.html', 'html/*.js' }
sixm_migrations 'sql/*.sql'
dependency 'bank'
```

```toml
# manifest.toml
scripts = ["config.lua", "server/tables.lua", "server/main.lua"]
ui_page = "html/index.html"
files = ["html/index.html", "html/*.js"]
dependencies = ["bank"]
```

| `fxmanifest.lua` | `manifest.toml` | Note |
| --- | --- | --- |
| `server_script`, `shared_script` | [`scripts`](ref:manifest/scripts) | Each file with its full path: no patterns, and no `@other/file.lua`. |
| `client_script` | none | |
| `files`, `ui_page`, `description` | the same names | |
| `dependency` | [`dependencies`](ref:manifest/dependencies) | A list, also for one. |
| `sixm_migrations` | none | Create the tables in a script that is listed first, with `CREATE TABLE IF NOT EXISTS`. |
| `loadscreen` | none | No page of your own. [`player.LoadingScreen`](ref:class/PlayerLoadingScreen) changes the game's ([Loading screen](join-camera.md)). |
| `provide` | none | A resource has one name. |
| `fx_version`, `game`, `lua54` and any other key | none | Take them out: a key ROME VI does not know stops the resource. |

## The calls

### Players

| ZexM | ROME VI | Note |
| --- | --- | --- |
| `GetPlayers()` | [`Player.All()`](ref:function/Player.All) | `Player` objects. |
| `GetPlayerName(id)` | [`player.Name`](ref:property/Player.Name) | |
| `GetPlayerIdentifierByType(id, 'license')` | [`player.Account`](ref:property/Player.Account) | |
| `DropPlayer(id, reason)` | [`player:Kick(reason)`](ref:method/Player:Kick) | |
| `IsPlayerAceAllowed(id, object)` | [`player:IsAllowed(object)`](ref:method/Player:IsAllowed) | |
| `SixM.Notify` | [`player:Notify(text)`](ref:method/Player:Notify) | |
| `SixM.GiveWeapon(id, weapon, options)` | [`player:GiveWeapon(weapon, options)`](ref:method/Player:GiveWeapon) | `{ ammo = 60 }`. One weapon in the hands at a time. |
| `SixM.AddPlayerHealth(id, points)` | [`player:SetHealth(health)`](ref:method/Player:SetHealth) | The new value, not a difference: add to [`player:GetHealth()`](ref:method/Player:GetHealth). |
| `SixM.AddPlayerArmour(id, points)` | [`player:SetArmour(armour)`](ref:method/Player:SetArmour) | 0 to 100. |
| `SixM.SetPlayerModel`, `SixM.SetPlayerOutfit`, `SixM.SetPlayerOutfitPiece` | [`player:SetSkin(skin)`](ref:method/Player:SetSkin) | `{ model = name, pieces = { ... } }`, kept for the account ([Characters and clothing](characters.md)). |
| `SixM.ReadPlayerOutfit` | [`player:GetSkin()`](ref:method/Player:GetSkin) | |
| `SixM.PlayPlayerAnim` | [`player:PlayAnimation(dictionary, clip, options)`](ref:method/Player:PlayAnimation) | |
| `SixM.GetCameraTarget` | [`player:GetAimTarget()`](ref:method/Player:GetAimTarget) | What they aim at. For a target on things in the world, use an `Interaction`. |
| `SetEntityCoords` on the player | [`player:SetPosition(position)`](ref:method/Player:SetPosition) | On the server, so there is nothing to declare first. |
| `SetPlayerRoutingBucket(id, bucket)` | [`player:SetBucket(bucket)`](ref:method/Player:SetBucket) | |
| `Player(id).state.job = value` | [`player:SetData('job', value)`](ref:method/Player:SetData) | On the server only. |

### Vehicles and the world

| ZexM | ROME VI | Note |
| --- | --- | --- |
| `CreateVehicle` in a client script | [`Vehicle.Create(model, position, heading)`](ref:function/Vehicle.Create) | On the server. |
| `SixM.GetNetworkVehicles()` | [`Vehicle.All()`](ref:function/Vehicle.All) | |
| `SixM.GetVehicleNetworkId`, `SixM.GetVehicleFromNetworkId` | [`vehicle.Id`](ref:property/Entity.Id), [`Vehicle.Get(id)`](ref:function/Vehicle.Get) | One id, the same everywhere. |
| `SixM.SetVehiclePlateText(id, text)` | [`vehicle:SetPlate(text)`](ref:method/Vehicle:SetPlate) | |
| `SixM.SetVehicleLock(id, true)` | [`vehicle:SetLocked(true)`](ref:method/Vehicle:SetLocked) | |
| `SixM.RepairVehicle(id)` | [`vehicle:Repair()`](ref:method/Vehicle:Repair) | |
| `SixM.SetVehicleEngine(id, on)`, `SixM.SetVehicleEngineBlocked` | [`vehicle:SetEngineOn(on)`](ref:method/Vehicle:SetEngineOn), [`vehicle:SetEngineLocked(locked)`](ref:method/Vehicle:SetEngineLocked) | |
| `SixM.SetVehicleEngineHealth(id, health)` | [`vehicle:SetEngineHealth(health)`](ref:method/Vehicle:SetEngineHealth) | The game's own scale, -4000 to 1000, not 0 to 1. |
| `SixM.SetVehiclePreset` | [`vehicle:SetParts(parts)`](ref:method/Vehicle:SetParts) | One of the model's versions as `preset`, and single parts ([Vehicles](vehicles.md#parts)). |
| `SixM.CreateNetworkObject(...)` | [`Object.Create(model, position)`](ref:function/Object.Create) | |
| `CreatePed` for a shopkeeper | [`Ped.Create(model, position, heading)`](ref:function/Ped.Create) | Peds can also walk, follow and fight ([Peds](peds-and-objects.md)). |
| `SixM.SetDoorLocked` | [`door:SetLocked(locked)`](ref:method/Door:SetLocked) | On a door of [`Door.Add(name, model, position)`](ref:function/Door.Add). |
| `SixM.SetWorldWeather`, `SixM.SetWorldTime` | [`bucket:SetWeather(weather)`](ref:method/Bucket:SetWeather), [`bucket:SetTime(hour, minute)`](ref:method/Bucket:SetTime) | On [`Bucket.Get(0)`](ref:function/Bucket.Get), when the owner allows it ([Routing buckets](routing-buckets.md)). |
| `AddBlipForCoord` and the calls after it | [`Blip.Create(position, options)`](ref:function/Blip.Create) | Label, icon and colour in one table. |
| `SixM.PlaySound` | a sound in a page | [Playing a sound from the server](pages.md#playing-a-sound-from-the-server). |

### Events, data and pages

| ZexM | ROME VI | Note |
| --- | --- | --- |
| `RegisterCommand(name, fn, restricted)` | [`Command.Register(name, fn, { restricted = true })`](ref:function/Command.Register) | `fn(player, args)`. |
| `RegisterNetEvent`, `TriggerServerEvent`, `TriggerClientEvent` | none | A page: [`Nui.OnCallback(name, fn)`](ref:hook/Nui.OnCallback), [`Nui.Send(player, data)`](ref:function/Nui.Send). |
| `AddEventHandler`, `TriggerEvent` for your own events | [`Event.On(name, fn)`](ref:function/Event.On), [`Event.Emit(name, ...)`](ref:function/Event.Emit) | |
| `RegisterKeyMapping(command, text, 'keyboard', 'E')` | [`Key.OnPressed('E', fn)`](ref:hook/Key.OnPressed) | |
| `GlobalState.x` | `Storage`, or a variable behind [`Resource.Export(name, fn)`](ref:function/Resource.Export) | |
| `SetResourceKvp`, `GetResourceKvpString` | [`Storage.Set(key, value)`](ref:function/Storage.Set), [`Storage.Get(key)`](ref:function/Storage.Get) | |
| `MySQL.query.await`, `MySQL.single.await` | [`Database.Query(sql, params)`](ref:function/Database.Query) | No `.await`. A single row is `[1]`. |
| `MySQL.scalar`, `MySQL.insert`, `MySQL.update` | [`Database.Scalar(sql, params)`](ref:function/Database.Scalar), [`Database.Insert(sql, params)`](ref:function/Database.Insert), [`Database.Execute(sql, params)`](ref:function/Database.Execute) | `?` only, no named parameters. |
| `PerformHttpRequest(url, cb)` | [`Http.Get(url)`](ref:function/Http.Get), [`Http.Request(options)`](ref:function/Http.Request) | Promises. |
| `SendNUIMessage`, `SetNuiFocus` | [`Nui.Send(player, data)`](ref:function/Nui.Send), [`Nui.SetFocus(player, focus, cursor)`](ref:function/Nui.SetFocus) | |
| `sixm:focusLost` | [`Nui.OnFocusLost(fn)`](ref:hook/Nui.OnFocusLost) | |

### The ZEX framework

ROME VI has no framework of its own, but the server keeps much of what one is used for.

| ZEX | ROME VI | Note |
| --- | --- | --- |
| `ZEX.GetPlayer(source)` | the `Player` the handler gets | |
| `player.addMoney`, `player.removeMoney` | [`player:AddCash(amount)`](ref:method/Player:AddCash), [`player:RemoveCash(amount)`](ref:method/Player:RemoveCash), [`player:AddBank(amount)`](ref:method/Player:AddBank), [`player:RemoveBank(amount)`](ref:method/Player:RemoveBank) | `RemoveCash` answers `false` when they have too little ([Money](money.md)). |
| `player.notify` | [`player:Notify(text)`](ref:method/Player:Notify) | |
| `player.hasJob` | [`player:GetData('job')`](ref:method/Player:GetData) | Set it with [`player:SetData('job', 'medic', { persist = true })`](ref:method/Player:SetData). |
| `ZEX.AddPoint`, `ZEX.AddTarget` | [`Interaction.Create(target, options)`](ref:function/Interaction.Create) | |
| `ZEX.RegisterCommand` | [`Command.Register(name, fn, options)`](ref:function/Command.Register) | |
| `ZEX.RegisterItem`, `player.addItem` | none | An inventory is a resource of yours. |

## The events

| ZexM | ROME VI | Note |
| --- | --- | --- |
| `playerConnecting` with deferrals, `SixM.HoldArrival` | [`Player.OnConnecting(fn)`](ref:hook/Player.OnConnecting) | [`arrival:Hold(message)`](ref:method/Arrival:Hold), then [`arrival:Allow()`](ref:method/Arrival:Allow) or [`arrival:Refuse(message)`](ref:method/Arrival:Refuse). |
| `playerJoining` | [`Player.OnJoining(fn)`](ref:hook/Player.OnJoining) | |
| `playerDropped` | [`Player.OnLeft(fn)`](ref:hook/Player.OnLeft) | `fn(player, reason)`. |
| `playerSpawned` | [`Player.OnSpawned(fn)`](ref:hook/Player.OnSpawned) | On the server. |
| `sixm:playerDied`, `sixm:playerKilled` | [`Player.OnDied(fn)`](ref:hook/Player.OnDied) | `fn(player, death)`, with `death.killer`. |
| `sixm:playerShot` | [`Player.OnDamaged(fn)`](ref:hook/Player.OnDamaged), [`Player.OnShot(fn)`](ref:hook/Player.OnShot) | A handler of `OnDamaged` that returns `false` refuses the hit. |
| `sixm:enteredVehicle`, `sixm:leftVehicle` | [`Vehicle.OnEntered(fn)`](ref:hook/Vehicle.OnEntered), [`Vehicle.OnLeft(fn)`](ref:hook/Vehicle.OnLeft) | |
| `sixm:pickupTaken` | [`Pickup.OnCollected(fn)`](ref:hook/Pickup.OnCollected) | |
| `sixm:zoneEntered`, `sixm:zoneLeft` | [`Area.OnEntered(fn)`](ref:hook/Area.OnEntered), [`Area.OnLeft(fn)`](ref:hook/Area.OnLeft) | |
| `sixm:entityCreated`, `sixm:entityRemoved`, `sixm:explosion` | [`Entity.OnCreated(fn)`](ref:hook/Entity.OnCreated), [`Entity.OnRemoved(fn)`](ref:hook/Entity.OnRemoved), [`World.OnExplosion(fn)`](ref:hook/World.OnExplosion) | |
| `onResourceStart`, `onResourceStop` | [`Resource.OnStarted(fn)`](ref:hook/Resource.OnStarted), [`Resource.OnStopping(fn)`](ref:hook/Resource.OnStopping) | |

## Before and after

A mechanic's command that repairs the car you sit in. On ZexM the client knows the car and the server
repairs it:

```lua before
-- client.lua
RegisterNetEvent('mechanic:which', function()
    local vehicle = GetVehiclePedIsIn(PlayerPedId(), false)
    if vehicle ~= 0 then
        TriggerServerEvent('mechanic:repair', SixM.GetVehicleNetworkId(vehicle))
    end
end)

-- server.lua
local waiting = {}

RegisterCommand('repair', function(source)
    if source == 0 or not IsPlayerAceAllowed(source, 'mechanic.repair') then return end
    waiting[source] = true
    TriggerClientEvent('mechanic:which', source)
end, false)

RegisterNetEvent('mechanic:repair', function(id)
    if not waiting[source] then return end
    waiting[source] = nil
    SixM.RepairVehicle(id)
end)
```

On ROME VI the server knows who sits where:

```lua
Command.Register('repair', function(player)
    if not player or not player:IsAllowed('mechanic.repair') then return end
    local vehicle = player:GetVehicle()
    if not vehicle then
        player:Notify('Get in the car first.')
        return
    end
    if vehicle:Repair() then
        player:Notify('As good as new.')
    end
end)
```

## What has no counterpart

- **A loading page of your own** (`loadscreen`).
- **JavaScript scripts.** JavaScript runs in pages only.
- **`GlobalState` and state bags that reach the games.** Data stays on the server; send what a page shows.
- **`provide`** and shared library files from another resource. Use exports.
- **MariaDB.** SQL that only MySQL knows (`AUTO_INCREMENT`, `ON DUPLICATE KEY UPDATE`) has to be written for
  SQLite.
- **ZEX's inventory, jobs and character screens** as ready parts. Port your own, or build on
  [player data](player-data.md) and [the character switcher](character-switcher.md).

## Checklist

1. Write `manifest.toml`: every script by its full path, no unknown key.
2. Sort what the client scripts do; move the decisions to the server first.
3. Delete each net event with its handler, and call the method where the event was sent from.
4. Replace `SixM.` calls from the tables, ids with objects, and check scales such as engine health.
5. Turn `sixm_migrations` into `CREATE TABLE IF NOT EXISTS`, and test the SQL on SQLite.
6. Replace `license:` keys with `player.Account`, and plan how players bring their old data.
7. Move the page to `Nui.call` and `Nui.onMessage`.
8. Take out what a `6m_` setting was for. Start it, read the console, and try it with two players.
