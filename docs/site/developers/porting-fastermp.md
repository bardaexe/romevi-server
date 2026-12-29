---
title: Porting from FasterMP
description: Moving a FasterMP resource (Luau, resource.toml) to ROME VI's API. What stays, what changes, the calls and events side by side, a before and after, and a checklist.
audience: developers
order: 25
section: Moving over
---

# Porting from FasterMP

For resources with a `resource.toml` and `.luau` scripts. The project was called SixM before; a resource
with `fxmanifest.lua` and calls like `SixM.GiveWeapon` belongs to [another platform that had that
name](porting-zexm.md). FasterMP also runs FiveM resources: port one of those with the [FiveM
guide](porting.md).

This page follows FasterMP's public documentation of December 2026. Read [what changes wherever you come
from](porting-overview.md#what-changes-wherever-you-come-from) first.

## What stays the same

- A resource is a folder with a manifest, scripts and an optional page.
- Both games are the same one: model keys, weapon names and places on the map carry over.
- Server code that keeps values by key, runs SQL on SQLite, registers commands and sets timers has the same
  shape here.
- An action on a thing, picked by the player and handled on the server (`target.add`), is an
  `Interaction` here.
- The server can hold a joining player while it checks them.

## What is different

- **No client scripts.** `client_scripts` and everything in `client.luau` has to find a place on the server,
  in an in-game function or in a page.
- **Natives can be called.** FasterMP's scripts have host functions only. Here a script calls the game's natives
  by name, for one player with [`player.Native`](ref:property/Player.Native) or inside an in-game function
  ([Natives](natives.md)).
- **Lua, not Luau.** Take out type annotations (`local n: number`), write `if ... then ... else` statements for `if`
  expressions, and `pairs` or `ipairs` for `for _, row in rows`. `a += 1` and `continue` work in Pluto.
- **Objects, not numbers.** `player(id)` gave a table of the moment; a `Player` is the player, asked anew
  each time: [`player:GetPosition()`](ref:method/Player:GetPosition).
- **No callbacks for the database.** A query returns its rows.
- **Mistakes raise.** A name the manifest or the API does not know is an error, not something ignored.

## The manifest

```toml
# not server.toml
# resource.toml:
description = "Notes for the front desk"
version = "1.0"
server_scripts = ["server.luau"]
client_scripts = ["client.luau"]
ui_page = "ui/index.html"
files = ["ui/index.html", "ui/app.js"]
dependencies = ["bank"]
```

```toml
# manifest.toml
description = "Notes for the front desk"
version = "1.0"
scripts = ["server.lua"]
ui_page = "ui/index.html"
files = ["ui/index.html", "ui/app.js"]
dependencies = ["bank"]
```

| `resource.toml` | `manifest.toml` | Note |
| --- | --- | --- |
| `server_scripts` | [`scripts`](ref:manifest/scripts) | `.lua` files, each with its full path. |
| `client_scripts` | none | See above. |
| `files`, `ui_page`, `dependencies`, `description`, `version` | the same names | |
| `stream`, `stream_required`, `models` | the `stream/` folder | What is in it is sent; [`replace`](ref:manifest/replace) lists the files that stand in for the game's own ([Custom assets](custom-assets.md)). |
| `maps` | [`maps`](ref:manifest/maps) | Our own format: placements in a `.lua` file. |
| `autostart` | none | The owner lists the resources to start in the server's settings. |
| `voice`, `wanted`, `world`, `area`, `roads`, `minimap`, `default_locale` | none | A setting of the server or a call in the script: [Voice](voice.md), [game systems](game-systems.md), [buckets](routing-buckets.md). |

## The calls

### The basics

| FasterMP | ROME VI | Note |
| --- | --- | --- |
| `on(name, fn)`, `emit(name, ...)` | [`Event.On(name, fn)`](ref:function/Event.On), [`Event.Emit(name, ...)`](ref:function/Event.Emit) | For a resource's own events. The server's are hooks ([below](#the-events)). |
| `net.on`, `net.emit` | none | No scripts on two sides. A page uses [`Nui.OnCallback(name, fn)`](ref:hook/Nui.OnCallback) and [`Nui.Send(player, data)`](ref:function/Nui.Send), an in-game function [`task:OnReport(fn)`](ref:method/Task:OnReport) and [`task:Send(data)`](ref:method/Task:Send). |
| `net.limit(name, count, ms)` | [`Nui.SetCallbackLimit`](ref:function/Nui.SetCallbackLimit) | For a page's calls. |
| `register_command(name, fn, { restricted = true })` | [`Command.Register(name, fn, { restricted = true })`](ref:function/Command.Register) | `fn(player, args, raw, options)`. `player` is nil for the console, where `source` was 0. |
| `set_timeout(ms, fn)`, `set_interval(ms, fn)`, `clear_timer(id)` | [`Timer.After(ms, fn)`](ref:function/Timer.After), [`Timer.Every(ms, fn)`](ref:function/Timer.Every), [`timer:Cancel()`](ref:method/Timer:Cancel) | |
| `now()` | [`Timer.Now()`](ref:function/Timer.Now) | Milliseconds. |
| `json.encode`, `json.decode` | [`Json.Encode(value)`](ref:function/Json.Encode), [`Json.Decode(text)`](ref:function/Json.Decode) | |
| `provide(name, fn)` | [`Resource.Export(name, fn)`](ref:function/Resource.Export) | |
| `call(resource, name, ...)` | [`Resource.Import('bank').GetBalance(player)`](ref:function/Resource.Import) | List the other resource in `dependencies`. |
| `invoking()` | [`Resource.GetCaller()`](ref:function/Resource.GetCaller) | |
| `convar.get(name, default)` | [`Server.GetSetting(name, default)`](ref:function/Server.GetSetting) | |
| `http.request(options, callback)` | [`Http.Request(options)`](ref:function/Http.Request) | A promise: `:Await()` it. |
| `random.token` | [`Server.RandomToken()`](ref:function/Server.RandomToken) | |
| `t`, `t_for` and locale files | none | A table of texts in a script. |

### Players

| FasterMP | ROME VI | Note |
| --- | --- | --- |
| `players()`, `player(id)` | [`Player.All()`](ref:function/Player.All), [`Player.Get(id)`](ref:function/Player.Get) | |
| `p.key` | [`player.Account`](ref:property/Player.Account) | The portal account; it is the same on every server. |
| `p.pos`, `p.heading`, `p.velocity`, `p.car` | [`player:GetPosition()`](ref:method/Player:GetPosition), [`player:GetHeading()`](ref:method/Player:GetHeading), [`player:GetVelocity()`](ref:method/Player:GetVelocity), [`player:GetVehicle()`](ref:method/Player:GetVehicle) | |
| `notice(id, text)`, `ui.notify(text, ms)` | [`player:Notify(text)`](ref:method/Player:Notify) | |
| `kick(id, reason)` | [`player:Kick(reason)`](ref:method/Player:Kick) | |
| `is_admin(id)`, `permission.allowed(id, object)` | [`player:IsAdmin()`](ref:method/Player:IsAdmin), [`player:IsAllowed(object)`](ref:method/Player:IsAllowed) | |
| `player_data.set`, `player_data.get` | [`player:SetData(key, value)`](ref:method/Player:SetData), [`player:GetData(key)`](ref:method/Player:GetData) | Kept on the server; games are not sent it. `{ persist = true }` saves it for the account. |
| `set_zone(id, zone)` | [`player:SetBucket(bucket)`](ref:method/Player:SetBucket) | |
| `teleport.to(x, y, z)` in the client | [`player:SetPosition(position)`](ref:method/Player:SetPosition) | |
| `health.set`, `health.revive`, `armour.set` | [`player:SetHealth(health)`](ref:method/Player:SetHealth), [`player:Spawn(position)`](ref:method/Player:Spawn), [`player:SetArmour(armour)`](ref:method/Player:SetArmour) | `Spawn` also brings back a dead player. |
| `give_weapon`, `take_weapon`, `set_ammo`, `add_ammo` | [`player:GiveWeapon(weapon, { ammo = 60 })`](ref:method/Player:GiveWeapon), [`player:RemoveWeapon(weapon)`](ref:method/Player:RemoveWeapon), [`player:SetAmmo(weapon, rounds)`](ref:method/Player:SetAmmo), [`player:GiveAmmo(weapon, rounds)`](ref:method/Player:GiveAmmo) | The whole `WEAPONSPEC_` name, not a part of it. |
| `skin.set`, `skin.outfit`, `skin.reset` | [`player:SetSkin(skin)`](ref:method/Player:SetSkin), [`player:ClearSkin()`](ref:method/Player:ClearSkin) | A model's name and a list of pieces ([Characters and clothing](characters.md)). |
| `wallet.get`, `wallet.add` in the client | [`player:GetCash()`](ref:method/Player:GetCash), [`player:AddCash(amount)`](ref:method/Player:AddCash), [`player:RemoveCash(amount)`](ref:method/Player:RemoveCash) | The server keeps cash and bank ([Money](money.md)). |
| `anim.play(dict, clip, opts)` | [`player:PlayAnimation(dictionary, clip, options)`](ref:method/Player:PlayAnimation) | On the server; everyone sees it. |
| `spectate(id, target)`, `attach_player(id, to)` | [`player:Spectate(target)`](ref:method/Player:Spectate), [`player:AttachTo(target, options)`](ref:method/Player:AttachTo) | |

### The world

| FasterMP | ROME VI | Note |
| --- | --- | --- |
| `spawn_car(id, model, { at, heading })`, `world_car.create` | [`Vehicle.Create(model, position, heading)`](ref:function/Vehicle.Create) | The server owns it: no player has to be near. |
| `car_lock`, `car_set_fuel`, `set_car_looks` | [`vehicle:SetLocked(locked)`](ref:method/Vehicle:SetLocked), [`vehicle:SetFuel(level)`](ref:method/Vehicle:SetFuel), [`vehicle:SetParts(parts)`](ref:method/Vehicle:SetParts), [`vehicle:SetPaint(paint)`](ref:method/Vehicle:SetPaint) | |
| `car_props` | [`vehicle:GetParts()`](ref:method/Vehicle:GetParts), [`vehicle:GetCondition()`](ref:method/Vehicle:GetCondition) | For cars that players own, use a `PersonalVehicle`. |
| `entity_data.set`, `entity_data.get` | [`vehicle:SetData(key, value)`](ref:method/Entity:SetData), [`vehicle:GetData(key)`](ref:method/Entity:GetData) | |
| `remove_object(id)` | [`entity:Delete()`](ref:method/Entity:Delete) | |
| `npc.create({ ... })`, `world_ped.create` | [`Ped.Create(model, position, heading)`](ref:function/Ped.Create) | [`ped:SetFrozen(true)`](ref:method/Ped:SetFrozen) and [`ped:SetInvincible(true)`](ref:method/Ped:SetInvincible) for a shopkeeper. |
| `prop.place`, `props.attach` | [`Object.Create(model, position)`](ref:function/Object.Create), [`object:AttachTo(target, options)`](ref:method/Object:AttachTo) | |
| `target.add({ kind, label })` | [`Interaction.Create(target, options)`](ref:function/Interaction.Create) | `kind = "model"` is [`Interaction.CreateOnModel(model, options)`](ref:function/Interaction.CreateOnModel); all cars or all players [`Interaction.CreateOnEvery(kind, options)`](ref:function/Interaction.CreateOnEvery). |
| `map.marks` | [`Blip.Create(target, options)`](ref:function/Blip.Create) | |
| `fire.start(x, y, z)` | [`World.StartFire(position)`](ref:function/World.StartFire) | |
| `SixM.SetDoorLocked`, `SixM.SetDoorOpen` | [`door:SetLocked(locked)`](ref:method/Door:SetLocked), [`door:SetOpen(open)`](ref:method/Door:SetOpen) | On a door of [`Door.Add(name, model, position)`](ref:function/Door.Add). |

### Saving

| FasterMP | ROME VI | Note |
| --- | --- | --- |
| `store.get(key)`, `store.set(key, value)` on the server | [`Storage.Get(key)`](ref:function/Storage.Get), [`Storage.Set(key, value)`](ref:function/Storage.Set) | |
| `store` in the client | `Storage`, with the account in the key | Nothing is kept on a player's PC. |
| `data.read`, `data.write`, `data.list`, `data.remove` | [`Files.Read(name)`](ref:function/Files.Read), [`Files.Write(name, text)`](ref:function/Files.Write) and the rest of `Files` | |
| `db.all(sql, params, callback)` | [`Database.Query(sql, params)`](ref:function/Database.Query) | The rows. The first row, for `db.one`, is `[1]`. |
| `db.scalar`, `db.insert`, `db.run` | [`Database.Scalar(sql, params)`](ref:function/Database.Scalar), [`Database.Insert(sql, params)`](ref:function/Database.Insert), [`Database.Execute(sql, params)`](ref:function/Database.Execute) | |

All resources share one database: put your resource's name before a table's
(`desk_notes`, not `notes`). It is SQLite unless the owner chose
PostgreSQL, MySQL or MariaDB ([Databases and backups](../owners/databases-and-backups.md)).

### Screen and input

| FasterMP | ROME VI | Note |
| --- | --- | --- |
| `SendNUIMessage(data)`, `SetNuiFocus(...)` | [`Nui.Send(player, data)`](ref:function/Nui.Send), [`Nui.SetFocus(player, focus, cursor)`](ref:function/Nui.SetFocus) | From the server script. |
| `RegisterNUICallback(name, fn(data, cb))` | [`Nui.OnCallback(name, fn)`](ref:hook/Nui.OnCallback) | `fn(player, data)`; what it returns is the answer. |
| `fetch('/buy')` and a `message` listener in the page | [`Nui.call('buy', data)`](ref:page/call), [`Nui.onMessage(fn)`](ref:page/onMessage) | |
| `input.pressed(key)` | [`Key.OnPressed(key, fn)`](ref:hook/Key.OnPressed) | `fn(player)` on the server. |
| `input.down(key)` | [`Key.IsDown(key)`](ref:function/Key.IsDown@ingame) in an in-game function | |
| `screen.fade`, `camera.set`, `screen.effect` | natives in an in-game function | For a camera over the map, [`player.SkyCamera:Rise(options)`](ref:method/PlayerSkyCamera:Rise). |
| `phone.app_add` | [`player.Phone:AddApp(options)`](ref:method/PlayerPhone:AddApp) | [The phone](phone.md). |
| `discord.presence` | [`Discord.SetPresence`](ref:function/Discord.SetPresence) | [Discord presence](discord-presence.md). |

## The events

| FasterMP | ROME VI | Note |
| --- | --- | --- |
| `player_connecting`, `connecting.hold`, `connecting.done` | [`Player.OnConnecting(fn)`](ref:hook/Player.OnConnecting) | `fn(arrival)`, with [`arrival:Hold(message)`](ref:method/Arrival:Hold), [`arrival:Allow()`](ref:method/Arrival:Allow) and [`arrival:Refuse(message)`](ref:method/Arrival:Refuse) ([Letting players in](joining.md)). |
| `player_joined` | [`Player.OnJoining(fn)`](ref:hook/Player.OnJoining) | Use [`Player.OnSpawned(fn)`](ref:hook/Player.OnSpawned) for what needs them in the world. |
| `player_left` | [`Player.OnLeft(fn)`](ref:hook/Player.OnLeft) | `fn(player, reason)`. |
| `player_died`, `player_respawned` | [`Player.OnDied(fn)`](ref:hook/Player.OnDied), [`Player.OnSpawned(fn)`](ref:hook/Player.OnSpawned) | |
| `player_car` | [`Vehicle.OnEntered(fn)`](ref:hook/Vehicle.OnEntered), [`Vehicle.OnLeft(fn)`](ref:hook/Vehicle.OnLeft) | `fn(vehicle, player, seat)`. |
| `impact`, returning `false` | [`Player.OnDamaged(fn)`](ref:hook/Player.OnDamaged), returning `false` | |
| `explosion`, returning `false` | [`World.SetExplosionAllowed(type, allowed)`](ref:function/World.SetExplosionAllowed) | [`World.OnExplosion(fn)`](ref:hook/World.OnExplosion) only hears. |
| `object_created`, `object_removed`, `car_owner_changed` | [`Entity.OnCreated(fn)`](ref:hook/Entity.OnCreated), [`Entity.OnRemoved(fn)`](ref:hook/Entity.OnRemoved), [`Entity.OnSimulatorChanged(fn)`](ref:hook/Entity.OnSimulatorChanged) | |
| `target_selected`, `npc_interact`, `prop_interact` | the option's `action` | Or [`Interaction.OnUsed(fn)`](ref:hook/Interaction.OnUsed) for all of them. |
| `player_data`, `entity_data` | [`Player.OnDataChanged(fn)`](ref:hook/Player.OnDataChanged), [`Entity.OnDataChanged(fn)`](ref:hook/Entity.OnDataChanged) | On the server. |
| `money_changed` | [`Player.OnMoneyChanged(fn)`](ref:hook/Player.OnMoneyChanged) | |
| `resource_started`, `resource_stopping` | [`Resource.OnStarted(fn)`](ref:hook/Resource.OnStarted), [`Resource.OnStopping(fn)`](ref:hook/Resource.OnStopping) | |
| `command`, `tick` | none | A command belongs to who registered it. For every frame, a loop with [`Thread.Wait(0)`](ref:function/Thread.Wait) in an in-game function. |

## Before and after

A desk where players sign in, with a count that stays. On FasterMP, all on the server:

```lua before
-- server.luau
local desk = { x = -990.0, y = -2700.0, z = 20.0, radius = 2.0 }

target.add({ kind = "zone", zone = desk, label = "Sign in" })

on("target_selected", function(id, action, what, data)
    local who = player(id)
    if not who or not who.key then return end
    local visits = (store.get("visits:" .. who.key) or 0) + 1
    store.set("visits:" .. who.key, visits)
    notice(id, "Visit number " .. visits)
end)

register_command("visits", function(source)
    local who = player(source)
    if who and who.key then
        notice(source, "Visits: " .. (store.get("visits:" .. who.key) or 0))
    end
end, { help = "How often you signed in" })
```

On ROME VI:

```lua
-- server.lua
local DESK = Vector3(-990.0, -2700.0, 20.0)

local function keyOf(player)
    return player.Account and 'visits:' .. player.Account
end

Interaction.Create(DESK, {
    {
        id = 'sign_in',
        label = 'Sign in',
        radius = 2.0,
        action = function(player)
            local key = keyOf(player)
            if not key then return end
            local visits = (Storage.Get(key) or 0) + 1
            Storage.Set(key, visits)
            player:Notify('Visit number ' .. visits)
        end,
    },
})

Command.Register('visits', function(player)
    local key = player and keyOf(player)
    if key then
        player:Notify('Visits: ' .. (Storage.Get(key) or 0))
    end
end)
```

## What has no counterpart

- **Values every game sees** (`player_data`, `entity_data` read in client scripts). Data stays on the server. Send
  what a page or an in-game function shows.
- **`store` in the client**, and any file on the player's PC.
- **`command` as a filter** over other resources' commands.
- **Native mods in Rust or C++** beside a resource. A resource is scripts, pages and assets.
- **`resource.toml` tables that set up the server.** The owner decides those in the server's own settings.

## Checklist

1. Write `manifest.toml`; rename `server.luau` to `server.lua` and take Luau's own syntax out.
2. Move each `client.luau` handler to the server, an in-game function or the page.
3. Replace `net.on` and `net.emit` pairs with one handler.
4. Replace ids with `Player` objects, and `p.key` with `player.Account`.
5. Turn callbacks of `db` and `http` into plain calls and `:Await()`.
6. Give every table in the database your resource's name in front.
7. Replace `target.add` and `target_selected` with interactions that have an `action`.
8. Start it, read the console, then try it in the game with two players.
