---
title: Porting from VI:MP
description: Moving a VI:MP resource to ROME VI's API. What stays, what changes, the calls and events side by side, both manifests, a garage before and after, and a checklist.
audience: developers
order: 25
section: Moving over
---

# Porting from VI:MP

A VI:MP resource has the shape of a FiveM resource: an `fxmanifest.lua`, client and server scripts, net
events. Most of what the [FiveM guide](porting.md) says about that shape holds for it too, and its tables have the
calls the two share. This page has what is VI:MP's own, and the calls used most.

It follows VI:MP's public documentation of December 2026. Read [what changes wherever you come
from](porting-overview.md#what-changes-wherever-you-come-from) first.

## What stays the same

- The game is the same one: `WEAPONSPEC_` names, 64-bit model keys and places on the map carry over.
- Outfits are the game's own pieces, not GTA V's component numbers.
- Commands, ACE permissions, exports, routing buckets and a page with HTML, CSS and JavaScript.
- SQLite is what is under the database calls.
- Zones that say who comes in and goes out, without a loop that measures distances.

## What is different

- **No client scripts.** On VI:MP a client script makes the car, gives the weapon and draws the marker. Here the
  server does all three.
- **No net events, no server and client callbacks, no `source`.** One handler on the server gets the `Player`.
- **Lua only.** JavaScript and C# scripts are written again in Lua; JavaScript stays in pages.
- **Headings are degrees everywhere.** VI:MP's `GetEntityHeading` and some calls that make things take radians:
  `math.deg(heading) % 360` for values you saved.
- **Vehicle health has the game's own scale**: the engine -4000 to 1000, the body 0 to 1000, not 0 to 1.
- **State stays on the server.** Values on players and vehicles are not copied to the games.
- **Natives are called by their own name under their domain**, `Native.Ped.SET_PED_ARMOUR(ped, 100)`, and never by
  their hash.

## The manifest

```lua before
-- fxmanifest.lua
fx_version 'cerulean'
game 'common'

shared_script 'config.lua'
client_scripts { 'client.lua' }
server_scripts { 'server.lua' }
ui_page 'ui/index.html'
files { 'ui/index.html', 'ui/app.js' }
dependency 'oxmysql'
```

```toml
# manifest.toml
scripts = ["config.lua", "server.lua"]
ui_page = "ui/index.html"
files = ["ui/index.html", "ui/app.js"]
```

| `fxmanifest.lua` | `manifest.toml` | Note |
| --- | --- | --- |
| `server_scripts`, `shared_scripts` | [`scripts`](ref:manifest/scripts) | Lua files with their full paths. The manifest is only a list: no loops or conditions in it. |
| `client_scripts` | none | |
| `ui_page`, `files` | the same names | |
| `dependency` | [`dependencies`](ref:manifest/dependencies) | A list, also for one. |
| pages in the world (DUI) | [`dui_pages`](ref:manifest/dui_pages) | [Pages in the world](world-pages.md). |
| `map` files | [`maps`](ref:manifest/maps) | Our own format. |
| `provide`, `fx_version`, `game` and any other key | none | Take them out: an unknown key stops the resource. |
| a loading screen page | none | [`player.LoadingScreen`](ref:class/PlayerLoadingScreen) changes the game's own ([Loading screen](join-camera.md)). |

## The calls

### Players

| VI:MP | ROME VI | Note |
| --- | --- | --- |
| `GetPlayers()` | [`Player.All()`](ref:function/Player.All) | Objects; VI:MP gives ids as strings. |
| `GetPlayerIdentifierByType(id, 'license')` | [`player.Account`](ref:property/Player.Account) | The portal account. |
| `SetPlayerDisplayName(id, name)` | none | The name is the account's. |
| `GetEntityCoords(GetPlayerPed(id))` | [`player:GetPosition()`](ref:method/Player:GetPosition) | |
| `SetEntityCoords(PlayerPedId(), x, y, z)`, `VimpAllowTeleport(id, ms)` | [`player:SetPosition(position)`](ref:method/Player:SetPosition) | A move by the server needs no permission first. |
| `GiveWeaponToPed(ped, weapon, ammo)` | [`player:GiveWeapon(weapon, { ammo = 60 })`](ref:method/Player:GiveWeapon) | On the server. |
| `RemoveWeaponFromPed(ped, weapon)` | [`player:RemoveWeapon(weapon)`](ref:method/Player:RemoveWeapon) | |
| `SetPlayerModel(player, model)`, `SetPlayerOutfit(items, variants)` | [`player:SetSkin(skin)`](ref:method/Player:SetSkin) | `{ model = name, pieces = { ... }, variants = { ... } }`; everyone sees it and the server keeps it. |
| `SetPlayerRoutingBucket(id, bucket)` | [`player:SetBucket(bucket)`](ref:method/Player:SetBucket) | |
| `VimpSpectate(id, target)` | [`player:Spectate(target)`](ref:method/Player:Spectate) | It moves the camera too. |
| `DropPlayer(id, reason)` | [`player:Kick(reason)`](ref:method/Player:Kick) | |
| `IsPlayerAceAllowed(id, object)` | [`player:IsAllowed(object)`](ref:method/Player:IsAllowed) | |
| `Player(id).state` | [`player:SetData(key, value)`](ref:method/Player:SetData), [`player:GetData(key)`](ref:method/Player:GetData) | |
| `MumbleSetPlayerMuted` and the other Mumble calls | [`Voice.SetMuted(listener, speaker, muted)`](ref:function/Voice.SetMuted), [`Voice.SetPlayerRange(player, range)`](ref:function/Voice.SetPlayerRange), [`Voice.JoinChannel(player, channel)`](ref:function/Voice.JoinChannel) | [Voice](voice.md) is part of the server. |

### Vehicles, zones and the world

| VI:MP | ROME VI | Note |
| --- | --- | --- |
| `CreateVehicle(model, x, y, z, heading)` in a client thread | [`Vehicle.Create(model, position, heading)`](ref:function/Vehicle.Create) | On the server, no waiting. |
| `DeleteEntity(vehicle)` | [`entity:Delete()`](ref:method/Entity:Delete) | |
| `CreatePed`, `CreateObject` | [`Ped.Create(model, position, heading)`](ref:function/Ped.Create), [`Object.Create(model, position)`](ref:function/Object.Create) | |
| `Entity(vehicle).state` | [`vehicle:SetData(key, value)`](ref:method/Entity:SetData) | |
| `GetVehicleEngineHealth`, `GetVehicleBodyHealth` | [`vehicle:GetEngineHealth()`](ref:method/Vehicle:GetEngineHealth), [`vehicle:GetBodyHealth()`](ref:method/Vehicle:GetBodyHealth) | Another scale, above. |
| `CreateColshapeSphere(x, y, z, radius)` | [`Area.CreateSphere(center, radius)`](ref:function/Area.CreateSphere) | |
| `CreateColshapeCuboid`, `CreateColshapeRectangle` | [`Area.CreateBox(center, size, options)`](ref:function/Area.CreateBox) | |
| `CreateColshapePolygon(minZ, maxZ, points)` | [`Area.CreatePolygon(corners, options)`](ref:function/Area.CreatePolygon) | |
| `CreateColshapeCylinder(x, y, z, radius, height)` | [`Marker.Create(position, options)`](ref:function/Marker.Create) | A marker is a cylinder with `radius` and `height` that says who is inside; an `Area` is not drawn. |
| `CreateWorldMarker(type, x, y, z, ...)` | [`Marker.Create(position, options)`](ref:function/Marker.Create) | Drawn in every game that is near, by the server. |
| `UiPromptRegisterBegin` to `UiPromptRegisterEnd`, `UiPromptIsJustPressed` | [`Interaction.Create(target, options)`](ref:function/Interaction.Create) | One table, no loop: the `action` runs on the server. |
| `vimp_time`, `vimp_weather` set with `SetConvar` | [`bucket:SetTime(hour, minute)`](ref:method/Bucket:SetTime), [`bucket:SetWeather(weather)`](ref:method/Bucket:SetWeather) | On [`Bucket.Get(0)`](ref:function/Bucket.Get), when the owner allows it ([Routing buckets](routing-buckets.md)). |
| The `playerblips` resource | [`Blip.Create(player, options)`](ref:function/Blip.Create) | With `visibleTo` for who sees it. |

### Events, data and pages

| VI:MP | ROME VI | Note |
| --- | --- | --- |
| `RegisterServerCallback(name, fn)`, `TriggerClientCallback(...)` | none | From a page: [`Nui.OnCallback(name, fn)`](ref:hook/Nui.OnCallback); asking a game: `player.Native.Await`, or [`Server.Report(data)`](ref:function/Server.Report@ingame) in an in-game function. |
| `RegisterCommand(name, fn, restricted)` | [`Command.Register(name, fn, { restricted = true })`](ref:function/Command.Register) | |
| `SetResourceKvp`, `GetResourceKvpString` | [`Storage.Set(key, value)`](ref:function/Storage.Set), [`Storage.Get(key)`](ref:function/Storage.Get) | |
| `VimpDbQuery(sql, params)`, `oxmysql` | [`Database.Query(sql, params)`](ref:function/Database.Query), [`Database.Execute(sql, params)`](ref:function/Database.Execute), [`Database.Insert(sql, params)`](ref:function/Database.Insert) | SQLite, or the database the owner chose: MySQL's words are not translated. `?` only, no `@name`. |
| `VimpDbTransaction` | [`Database.Transaction(statements)`](ref:function/Database.Transaction) | |
| `PerformHttpRequestAwait(url, method, data, headers)` | [`Http.Request(options)`](ref:function/Http.Request) | `:Await()` gives one table: `status`, `body`, `headers`. |
| `SetHttpHandler(fn)` | none | A resource answers no web requests. Let it ask your site instead. |
| `SendNUIMessage`, `RegisterNUICallback` | [`Nui.Send(player, data)`](ref:function/Nui.Send), [`Nui.OnCallback(name, fn)`](ref:hook/Nui.OnCallback) | On the server. |

## The events

| VI:MP | ROME VI | Note |
| --- | --- | --- |
| `playerConnecting` with deferrals | [`Player.OnConnecting(fn)`](ref:hook/Player.OnConnecting) | [Letting players in](joining.md). |
| `playerJoining`, `playerDropped` | [`Player.OnJoining(fn)`](ref:hook/Player.OnJoining), [`Player.OnLeft(fn)`](ref:hook/Player.OnLeft) | |
| `playerDied(playerId, killerId, weaponHash)` | [`Player.OnDied(fn)`](ref:hook/Player.OnDied) | `fn(player, death)`: `death.killer`, `death.weapon`. |
| `playerRevived` | [`Player.OnSpawned(fn)`](ref:hook/Player.OnSpawned) | |
| `weaponDamageEvent`, with `CancelEvent()` | [`Player.OnDamaged(fn)`](ref:hook/Player.OnDamaged) | Return `false` to refuse the hit. |
| `explosionEvent` | [`World.OnExplosion(fn)`](ref:hook/World.OnExplosion) | To refuse a type, [`World.SetExplosionAllowed(type, allowed)`](ref:function/World.SetExplosionAllowed). |
| `playerWeaponChanged` | [`Player.OnHeldWeaponChanged(fn)`](ref:hook/Player.OnHeldWeaponChanged) | |
| `entityCreated`, `entityRemoved` | [`Entity.OnCreated(fn)`](ref:hook/Entity.OnCreated), [`Entity.OnRemoved(fn)`](ref:hook/Entity.OnRemoved) | They hear; they cannot refuse. |
| `onColshapeEnter`, `onColshapeExit` | [`Area.OnEntered(fn)`](ref:hook/Area.OnEntered), [`Area.OnLeft(fn)`](ref:hook/Area.OnLeft), or the `Marker` hooks of the same names | `fn(area, player)`: players only, not vehicles. |
| `weaponPickedUp` | [`Pickup.OnCollected(fn)`](ref:hook/Pickup.OnCollected) | |
| `chatMessage` | none | There is no built-in chat; the example resource `chat` is yours to change ([Commands](commands.md#replies)). |
| `onResourceStart`, `onResourceStop` | [`Resource.OnStarted(fn)`](ref:hook/Resource.OnStarted), [`Resource.OnStopping(fn)`](ref:hook/Resource.OnStopping) | |

## Before and after

A garage that hands out one car to each player who walks in. On VI:MP the server sees them come and the client
makes the car:

```lua before
-- server.lua
local garage = CreateColshapeCylinder(-990.0, -2700.0, 20.0, 2.0, 3.0)
local served = {}

AddEventHandler('onColshapeEnter', function(entity, shape)
    if shape ~= garage or not IsPedAPlayer(entity) or served[entity] then return end
    served[entity] = true
    TriggerClientEvent('garage:car', entity, 'airbus')
end)

AddEventHandler('playerDropped', function()
    served[source] = nil
end)

-- client.lua
RegisterNetEvent('garage:car', function(model)
    CreateThread(function()
        CreateVehicle(model, -980.0, -2700.0, 20.0, 90.0)
    end)
end)
```

On ROME VI one script does it, and the marker is drawn too:

```lua
local PLACE = Vector3(-990.0, -2700.0, 20.0)
local EXIT = Vector3(-980.0, -2700.0, 20.0)

local garage = Marker.Create(PLACE, { radius = 2.0, height = 3.0, colour = 'blue' })
local cars = {}

Marker.OnEntered(function(marker, player)
    if marker ~= garage or cars[player] then return end
    cars[player] = Vehicle.Create('airbus', EXIT, 90.0)
    player:Notify('Your ride is outside.')
end)

Player.OnLeft(function(player)
    local car = cars[player]
    if car then car:Delete() end
    cars[player] = nil
end)
```

## What has no counterpart

- **JavaScript and C# scripts**, and packages from npm or NuGet.
- **`SetHttpHandler`**: a resource cannot be a web server.
- **Replicated convars and state bags** in the games.
- **Colshape events for vehicles.** An `Area` hears players; ask a vehicle's [`vehicle:GetPosition()`](ref:method/Entity:GetPosition) in a timer with
  [`area:Contains(position)`](ref:method/Area:Contains).
- **Hashes with `Citizen.InvokeNative`.** Look the native up in the reference and call its name.
- **`SetPlayerDisplayName`** and resources that change what the built-in player list shows.

## Checklist

1. Write `manifest.toml`, with Lua scripts only and no unknown key.
2. Move making vehicles, giving weapons and drawing markers from client scripts to server methods.
3. Remove callbacks and net events; what a page needs becomes `Nui.OnCallback`.
4. Turn saved headings into degrees, and health of vehicles into the game's scale.
5. Turn colshapes into areas or markers, and prompts into interactions.
6. Rewrite MySQL's words, unless your server uses MySQL or MariaDB, and `@name` parameters as `?`.
7. Look up each native you call: its domain, its parameters, whether it is available.
8. Start it, read the console, and try it with two players.
