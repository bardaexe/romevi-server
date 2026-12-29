---
title: Porting from AmericasM
description: Moving an AmericasM resource to ROME VI's API, whether it is an easy script or a full one with client and server scripts. The calls and events side by side, a before and after, and a checklist.
audience: developers
order: 25
section: Moving over
---

# Porting from AmericasM

AmericasM has two ways to write a resource. An **`easy` script** is one file on the server; it is the closest
thing to a ROME VI resource, and mostly a matter of other names. A **full resource** has client and server scripts
and net events, like a FiveM one. A resource with `fx_version` in its manifest is a FiveM resource there: port it
with the [FiveM guide](porting.md).

This page follows AmericasM's public documentation of December 2026. Read [what changes wherever you come
from](porting-overview.md#what-changes-wherever-you-come-from) first.

## What stays the same

- The game is the same one: its models, weapons and places carry over.
- In an `easy` script: one program on the server, player objects with methods, prompts at places, menus and
  questions without a page, and handlers that may wait.
- In a full resource: the server keeps money, health, vehicles, doors, time and weather for each bucket.
- SQLite with `?` parameters, exports, ACE permissions, routing buckets.
- Headings are degrees.

## What is different

- **No client scripts**, no net events, no callbacks between the two sides, no `source`.
- **Scripts are Lua files** (Pluto). Luau, JavaScript, TypeScript, C# and WebAssembly are written again.
- **Positions are one `Vector3`**, not three numbers or a list of three.
- **Money has two accounts**, cash and bank, each with its own methods. Your own accounts are values you keep.
- **The database is shared by all resources.** There is no `res_<name>__` in front of a table: choose a name of your
  own that others will not use.
- **No capabilities.** What a resource wants of players it says in the manifest's
  [`permissions`](ref:manifest/permissions), and the player reads it before joining.

## The manifest

```lua before
-- asmanifest.lua
api_version '2'

author 'Ana'
description 'A shop with a menu'
version '1.0.0'

capabilities { 'nui', 'db' }
dependency 'bank >= 2.0.0'

shared_scripts { 'shared/**/*.lua' }
server_scripts { 'server/**/*.lua' }
client_script 'client/main.lua'

ui_page 'ui/index.html'
nui_files { 'ui/**/*.{html,css,js}' }
```

```toml
# manifest.toml
author = "Ana"
description = "A shop with a menu"
version = "1.0.0"

dependencies = ["bank"]

scripts = ["shared/config.lua", "server/main.lua"]

ui_page = "ui/index.html"
files = ["ui/**"]
```

| `asmanifest.lua` | `manifest.toml` | Note |
| --- | --- | --- |
| `server_scripts`, `shared_scripts` | [`scripts`](ref:manifest/scripts) | Every file by its full path, in the order they run. |
| `client_script` | none | |
| `nui_files` | [`files`](ref:manifest/files) | Patterns are fine here. |
| `ui_page`, `author`, `description`, `version` | the same names | |
| `dependency 'bank >= 2.0.0'` | `dependencies = ["bank"]` | A name only, no version. |
| `api_version`, `capabilities`, `game_functions`, `fivem_compat` | none | Take them out: an unknown key stops the resource. |

An `easy` script needs one line: `scripts = ["server.lua"]`.

## An `easy` script

| AmericasM | ROME VI | Note |
| --- | --- | --- |
| `easy.command(name, fn, { admin = true })` | [`Command.Register(name, fn, { restricted = true })`](ref:function/Command.Register) | `player` can be nil: the console runs commands too. `restricted` asks for the ACE `command.<name>`. |
| `easy.spot({ at, label, use })` | [`Interaction.Create(position, options)`](ref:function/Interaction.Create) | `use` is the option's `action`. |
| `blip = true` | [`Blip.Create(position, { label = 'Shop' })`](ref:function/Blip.Create) | |
| `easy.key(key, label, fn)` | [`Key.OnPressed(key, fn)`](ref:hook/Key.OnPressed) | |
| `easy.every(seconds, fn)` | [`Timer.Every(ms, fn)`](ref:function/Timer.Every) | Milliseconds. |
| `easy.onJoin(fn)`, `easy.onLeave(fn)` | [`Player.OnJoining(fn)`](ref:hook/Player.OnJoining), [`Player.OnLeft(fn)`](ref:hook/Player.OnLeft) | |
| `easy.players()`, `easy.player(id)` | [`Player.All()`](ref:function/Player.All), [`Player.Get(id)`](ref:function/Player.Get) | |
| `easy.save(key, value)`, `easy.load(key, default)` | [`Storage.Set(key, value)`](ref:function/Storage.Set), [`Storage.Get(key)`](ref:function/Storage.Get) | No default: [`Storage.Get('count') or 0`](ref:function/Storage.Get). |
| `player:save(key, value)`, `player:load(key, default)` | [`player:SetData(key, value, { persist = true })`](ref:method/Player:SetData), [`player:GetData(key)`](ref:method/Player:GetData) | Every resource sees the same key: name it after yours. |
| `player:notify(text, kind)` | [`player:Notify(text)`](ref:method/Player:Notify) | |
| `player:menu(title, rows)` | [`Menu.Create(options)`](ref:function/Menu.Create), [`menu:Open(player)`](ref:method/Menu:Open) | The choice comes to [`Menu.OnSelected(fn)`](ref:hook/Menu.OnSelected). |
| `player:confirm(...)` | [`Dialog.Ask(player, options)`](ref:function/Dialog.Ask) | `:Await()` gives the number of the choice, or nil. |
| `player:ask(...)`, `player:form(...)`, `player:progress(...)` | a page | A dialog has choices, not a field to type in. A command can take the value too. |
| `player:money()`, `player:giveMoney(n)`, `player:takeMoney(n)` | [`player:GetCash()`](ref:method/Player:GetCash), [`player:AddCash(n)`](ref:method/Player:AddCash), [`player:RemoveCash(n)`](ref:method/Player:RemoveCash) | For the bank: [`player:GetBank()`](ref:method/Player:GetBank) and the like. |
| `player:position()`, `player:teleport(place)` | [`player:GetPosition()`](ref:method/Player:GetPosition), [`player:SetPosition(position)`](ref:method/Player:SetPosition) | |
| `player:near(place, metres)` | [`player:GetPosition():Distance(place) < metres`](ref:method/Player:GetPosition) | `GetPosition` is nil before they are in the world. |
| `player:route(place)` | a waypoint | [The player's waypoint](blips-and-markers.md#the-players-waypoint). |
| `player:setHealth(n)` | [`player:SetHealth(n)`](ref:method/Player:SetHealth) | |
| `player:giveWeapon(weapon)` | [`player:GiveWeapon(weapon, { ammo = 60 })`](ref:method/Player:GiveWeapon) | |
| `player:spawnCar(model)`, `player:removeCar()` | [`Vehicle.Create(model, position, heading)`](ref:function/Vehicle.Create), [`vehicle:Delete()`](ref:method/Entity:Delete) | Keep the `Vehicle` it returns, by player. |
| `player:isAdmin()` | [`player:IsAdmin()`](ref:method/Player:IsAdmin) | |

## A full resource

| AmericasM | ROME VI | Note |
| --- | --- | --- |
| `NotifyPlayer(id, notice)` | [`player:Notify(text)`](ref:method/Player:Notify) | |
| `GetPlayerCoords(id)`, `SetPlayerCoords(id, x, y, z, heading)` | [`player:GetPosition()`](ref:method/Player:GetPosition), [`player:SetPosition(position)`](ref:method/Player:SetPosition) | |
| `SetPlayerHealth(id, health)`, `RevivePlayer(id)` | [`player:SetHealth(health)`](ref:method/Player:SetHealth), [`player:Spawn(position, heading)`](ref:method/Player:Spawn) | |
| `GivePlayerWeapon(id, weapon, ammo)`, `RemovePlayerWeapon(id, weapon)` | [`player:GiveWeapon(weapon, options)`](ref:method/Player:GiveWeapon), [`player:RemoveWeapon(weapon)`](ref:method/Player:RemoveWeapon) | |
| `AddPlayerMoney(id, 'cash', n)`, `RemovePlayerMoney(id, 'bank', n)` | [`player:AddCash(n)`](ref:method/Player:AddCash), [`player:RemoveBank(n)`](ref:method/Player:RemoveBank) | |
| `SetPlayerAppearance` | [`player:SetSkin(skin)`](ref:method/Player:SetSkin) | |
| `SetPlayerInvincible`, `SetPlayerSpawnHold` | [`player:SetInvincible(on)`](ref:method/Player:SetInvincible), [`player:SetSpawnHold(held)`](ref:method/Player:SetSpawnHold) | |
| `DropPlayer(id, reason)` | [`player:Kick(reason)`](ref:method/Player:Kick) | |
| `BanPlayer(...)` | [`Command.Run`](ref:function/Command.Run) with the server's ban command | The owner has to allow it ([Permissions](permissions.md)). |
| `SpawnServerVehicle(model, x, y, z, heading, opts)`, `DeleteServerVehicle(id)` | [`Vehicle.Create(model, position, heading)`](ref:function/Vehicle.Create), [`vehicle:Delete()`](ref:method/Entity:Delete) | For cars kept over restarts, [`PersonalVehicle.Add(owner, options)`](ref:function/PersonalVehicle.Add). |
| `SpawnServerPed`, `SpawnWorldProp` | [`Ped.Create(model, position, heading)`](ref:function/Ped.Create), [`Object.Create(model, position)`](ref:function/Object.Create) | |
| `SetVehicleDirt` | [`vehicle:SetDirt(level)`](ref:method/Vehicle:SetDirt) | |
| `SetDoorState` | [`door:SetLocked(locked)`](ref:method/Door:SetLocked), [`door:SetOpen(open)`](ref:method/Door:SetOpen) | On a door of [`Door.Add(name, model, position)`](ref:function/Door.Add). |
| `SetInstanceWeather(bucket, weather)`, `SetInstanceTime(bucket, ...)` | [`bucket:SetWeather(weather)`](ref:method/Bucket:SetWeather), [`bucket:SetTime(hour, minute)`](ref:method/Bucket:SetTime) | |
| `SetWorldWeather`, `SetWorldTime`, `FreezeWorldTime` | the same on [`Bucket.Get(0)`](ref:function/Bucket.Get), and [`bucket:SetTimeFrozen(frozen)`](ref:method/Bucket:SetTimeFrozen) | When the owner allows it ([Routing buckets](routing-buckets.md)). |
| `DbQuery(sql, params)`, `DbExecute(sql, params)`, `DbTransaction` | [`Database.Query(sql, params)`](ref:function/Database.Query), [`Database.Execute(sql, params)`](ref:function/Database.Execute), [`Database.Transaction(statements)`](ref:function/Database.Transaction) | The thread waits for the answer; there are no `Async` forms. |
| `SetResourceKvp`, `GetResourceKvpString` | [`Storage.Set(key, value)`](ref:function/Storage.Set), [`Storage.Get(key)`](ref:function/Storage.Get) | |
| `SchedulePersistentTask` | none | Save the time it is due with `Storage`, and look at it in a [`Timer.Every(ms, fn)`](ref:function/Timer.Every). |
| `RegisterNetEvent`, `RegisterTypedNetEvent`, `RegisterServerCallback` | none | A page: [`Nui.OnCallback(name, fn)`](ref:hook/Nui.OnCallback). |
| `RegisterKeyMapping` | [`Key.OnPressed(key, fn)`](ref:hook/Key.OnPressed) | |
| `GetInvokingResource()` | [`Resource.GetCaller()`](ref:function/Resource.GetCaller) | |
| `IsPlayerAceAllowed(id, object)` | [`player:IsAllowed(object)`](ref:method/Player:IsAllowed) | |
| `PlayPlayerSound` | a sound in a page | [Playing a sound from the server](pages.md#playing-a-sound-from-the-server). |

## The events

AmericasM's full resources use FiveM's names for the server's events, and the [FiveM guide](porting.md#events) has
those: `playerConnecting`, `playerJoining`, `playerDropped`, `onResourceStart` and `onResourceStop`. Three habits
to change:

- A hook is on its class and its handler gets objects: `Player.OnLeft(fn)` with `fn(player, reason)`.
- Where a handler called `CancelEvent()`, a [hook that asks](events.md#hooks-that-ask) takes `return false`.
- State bags become `player:SetData(key, value)` and [`Player.OnDataChanged(fn)`](ref:hook/Player.OnDataChanged), on the server.

## Before and after

A place where players earn a little for sweeping, and a command that tells the total. On AmericasM:

```lua before
-- server.lua
easy.spot({
    at = { -990.0, -2700.0, 20.0 },
    label = "Sweep the steps",
    blip = true,
    use = function(player)
        local times = player:load("swept", 0) + 1
        player:save("swept", times)
        player:giveMoney(5)
        player:notify("Thank you. That was number " .. times, "success")
    end,
})

easy.command("swept", function(player)
    player:notify("You swept " .. player:load("swept", 0) .. " times")
end)
```

On ROME VI, with one line in `manifest.toml` (`scripts = ["server.lua"]`):

```lua
-- server.lua
local STEPS = Vector3(-990.0, -2700.0, 20.0)

Blip.Create(STEPS, { label = 'Sweep the steps' })

Interaction.Create(STEPS, {
    {
        id = 'sweep',
        label = 'Sweep the steps',
        hold = 2000,
        action = function(player)
            local times = (player:GetData('sweeper.times') or 0) + 1
            player:SetData('sweeper.times', times, { persist = true })
            player:AddCash(5)
            player:Notify('Thank you. That was number ' .. times)
        end,
    },
})

Command.Register('swept', function(player)
    if not player then return end
    player:Notify('You swept ' .. (player:GetData('sweeper.times') or 0) .. ' times')
end)
```

## What has no counterpart

- **A question with a text field, a form or a progress bar** as a call. Make a [page](pages.md).
- **Money accounts of your own names.** Keep them with `player:SetData(key, value, options)` or in a table.
- **`SetHttpHandler`**: a resource answers no web requests.
- **Tasks the server keeps over a restart** (`SchedulePersistentTask`).
- **ASX and the FiveM frameworks AmericasM stands in for.** Port what your resources use of them, or write the
  resource so that it does not need one.
- **State that reaches the games.** Send what a page shows.

## Checklist

1. An `easy` script: write the one-line manifest, then go through the table from top to bottom.
2. A full resource: sort the client scripts first ([Moving a client script](porting.md#moving-a-client-script)).
3. Turn `{ x, y, z }` into `Vector3(x, y, z)`, seconds of `easy.every` into milliseconds.
4. Check `player` for nil in commands.
5. Rename `res_<name>__` tables, and move saved values with the new [`player.Account`](ref:property/Player.Account).
6. Give keys of player data your resource's name in front.
7. Start it, read the console, and try it with two players.
