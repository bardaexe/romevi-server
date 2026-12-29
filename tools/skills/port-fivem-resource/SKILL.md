---
name: port-fivem-resource
description: Port a FiveM resource (fxmanifest.lua, client and server Lua, NUI page) to a ROME VI resource (manifest.toml, Pluto scripts), written in its scripting API of classes, groups and hooks, where a resource is one program on the server. Use when asked to port, convert or migrate a FiveM, ESX, QBCore or ox resource to ROME VI, or to fix a resource that still uses FiveM's functions, events or manifest keys.
---

# Port a FiveM resource to ROME VI

A FiveM resource does not run on ROME VI. Porting it means writing it again against ROME VI's API:
the same behaviour, in classes, groups and hooks (`Player.OnSpawned(function(player) ... end)`,
`player:SetArmour(100)`). There is no client script, no `source`, no named server event and no
global of FiveM's. Never write a compatibility layer, a shim or wrappers that recreate FiveM's
names: rewrite each call in ROME VI's API.

## Look every name up

Check every name you write against the ROME VI reference. The `romevi` MCP server
(`https://api.romevi.net/mcp`) answers from it:

| You need | Tool |
| --- | --- |
| A class with all its members, a function, method, property, hook, shape, manifest key | `get_reference` with `ref:<kind>/<name>` (`ref:class/Player`, `ref:method/Player:Spawn`, `ref:hook/Player.OnDied`), or `list_reference(kind)` |
| A native: does it exist, its domain, its parameters | `search_natives`, `get_native` |
| A vehicle, weapon, ped or object name of GTA VI | `get_catalog` |
| A guide (porting, natives, in-game functions, pages) | `search_docs`, then `get_page` |

If it is not connected, ask the user to add it
(`claude mcp add --transport http romevi https://api.romevi.net/mcp`) or read the same reference
and guides at `https://docs.romevi.net` (the porting guide is under "Moving over"). Do not
port from memory: a name you cannot find in the reference does not exist.

## How to work

1. **Read the whole resource**: `fxmanifest.lua`, every client script, every server script, the
   page. Write down what each client script does, sorted: decides something, does something in
   the game, asks the game, shows something, listens for input, loops every frame.
2. **Work on a copy**, never in place, and never inside a running server's `resources` folder
   unless the user says so.
3. **Write `manifest.toml`** (below): `scripts` with the shared and server scripts in order,
   `files`, `ui_page`, `dependencies`. Delete every other key. Scripts end in
   `.lua`.
4. **Move the client scripts to the server**, thing by thing:
   - a decision: to the server as it is;
   - something the server keeps (health, armour, weapon, position, seat, bucket, door): the
     class's method (`player:SetHealth(200)`);
   - one native call in the player's game: `player.Native.<Domain>.<NAME>(...)`, with the player
     object where the native wants the player's ped;
   - a question to the game: what the server knows first (`player:GetPosition()`), else
     `player.Native.Await.<Domain>.<NAME>(...)` in a thread, not every frame;
   - anything shown: the page, fed with `Nui.Send(player, data)`;
   - a key: `Key.OnPressed(key, function(player) ... end)` on the server; a menu: the page with
     `Nui.SetFocus(player, true, true)` and `Nui.OnCallback`;
   - a loop the server can do: `Timer.Every(ms, fn)` over `Player.All()`;
   - what truly needs the game every frame: an in-game function
     (`local f = InGameFunction(function(...) ... end)` at the top of a server script, run with
     `f:Run(player, ...)`), its values passed as arguments.
5. **Replace each call** with its home from the mapping below. Replace `source` with the object
   the handler gets, named events with hooks, and per-player client state with a table keyed by
   the player, cleared in `Player.OnLeft`.
6. **Look every native up** (`search_natives`, `get_native`): its domain, its exact name, every
   parameter. GTA VI's natives are not GTA V's: many share a name and take other arguments, and
   some of GTA V's do not exist. If it is not there, it does not exist: say so and leave that
   feature out. Never invent a native or guess a hash. Where a class method does the same, use
   the method.
7. **Replace every game name** with GTA VI's (below). Never translate a GTA V name or hash.
8. **Check for keywords.** Scripts are Pluto, where `switch`, `continue`, `enum`, `new`, `class`,
   `parent` and `export` are keywords. Ported code often has `class`, `new` or `parent` as a
   variable: rename it, or put `compatible_mode = true` in the manifest and say so in the report. As
   a field (`t.new`) or a `goto` label (`::continue::`) they are fine, and so is `default`.
9. **Check every name** you wrote against the reference, then list for the user what has no
   equivalent and what needs testing in the game.

## The manifest

`fxmanifest.lua` becomes `manifest.toml`, a TOML file with only these keys: `scripts`, `files`,
`dependencies`, `needs_mods`, `ui_page`, `dui_pages`, `gfx_movies`, `ui_sites`, `permissions`, `replace`,
`data_files`, `maps`, `compatible_mode`, `description`, `author`, `version`. Every list is in square brackets,
also with one entry; tables (`[permissions]`, `[[data_files]]`) come last.

| FiveM | ROME VI |
| --- | --- |
| `server_scripts`, `server_script` | `scripts`: full paths, no wildcards, in the order they run |
| `shared_scripts`, `shared_script` | first in `scripts` |
| `client_scripts`, `client_script` | none: their work moves to the server |
| `files`, `dependencies`, `ui_page`, `description`, `author`, `version` | the same |
| `exports { ... }`, `server_exports { ... }` | `Resource.Export(name, fn)` in the script |
| `@oxmysql/lib/MySQL.lua` and other `@resource/file` entries | none: `Database` is built in; another resource's functions come from `Resource.Import` |
| `data_file 'TYPE' 'path'` | a `[[data_files]]` table with `file` and `as`: named by the game file it stands in for |
| `this_is_a_map` and map files | `maps`: script files that return a list of placements |
| `fx_version`, `game`, `lua54`, `loadscreen`, `provide` and every other key | none: delete the line (an unknown key stops the resource) |

A page that loads anything from the web needs each host in `ui_sites = ["https://host"]`, or
those files shipped in `files`.

```lua before
fx_version 'cerulean'
game 'gta5'
shared_script 'config.lua'
client_script 'client.lua'
server_script 'server.lua'
```

```toml
# manifest.toml
description = "A small shop"
scripts = ["config.lua", "server.lua"]
```

## The mapping

FiveM call on the left, ROME VI on the right. `player`, `vehicle`, `ped`, `entity`, `bucket`,
`door`, `group`, `task`, `promise` are objects of those classes.

**Threads and the resource**

| FiveM | ROME VI |
| --- | --- |
| `CreateThread(fn)`, `Citizen.CreateThread` | `Thread.Create(fn)` (handlers are threads already) |
| `Wait(ms)`, `Citizen.Wait` | `Thread.Wait(ms)` |
| `SetTimeout(ms, fn)`, `Citizen.SetTimeout` | `Timer.After(ms, fn)` |
| a repeating loop | `Timer.Every(ms, fn)` |
| `GetGameTimer()` | `Timer.Now()` |
| `Citizen.Await(p)` | `promise:Await()` |
| `Citizen.Trace` | `print` |
| `promise.new`, `p:resolve`, `p:reject`, `p:next` | `Promise.New`, `promise:Resolve`, `promise:Reject`, `promise:Then` |
| `promise.all`, `promise.first`, `promise.map` | `Promise.All`, `Promise.First`, `Promise.Map` |
| `GetConvar`, `GetConvarInt` | `Server.GetSetting(name, default)`: the default's type comes back |
| `GetCurrentResourceName()` | `Resource.Name` (a property) |
| `LoadResourceFile(name, path)` | `Resource.LoadFile(path)`: own files only |
| `SaveResourceFile(name, path, text, -1)` | `Files.Write(name, text)` / `Files.Read(name)`: a folder apart from the shipped files |
| `exports('Name', fn)` | `Resource.Export('Name', fn)` |
| `exports.bank:Name(...)` | `Resource.Import('bank').Name(...)`: a dot; list `bank` in `dependencies` |
| `AddEventHandler` for a resource's own event | `Event.On(name, fn)` |
| `TriggerEvent(name, ...)` | `Event.Emit(name, ...)` |
| `json.encode`, `json.decode` | `Json.Encode`, `Json.Decode` |

**Events become hooks** (the handler gets the object, never `source`)

| FiveM | ROME VI |
| --- | --- |
| `playerJoining` | `Player.OnJoining(function(player) end)`: not for players already here when the resource starts; loop `Player.All()` at the top level for those |
| `playerDropped` | `Player.OnLeft(function(player, reason) end)` |
| FiveM's spawnmanager: `playerSpawned` | `Player.OnSpawned(function(player) end)` |
| `onResourceStart`, `onResourceStop` | `Resource.OnStarted(function(name) end)`, `Resource.OnStopping(function(name) end)` (cannot wait) |
| `entityCreated`, `entityRemoved` | `Entity.OnCreated`, `Entity.OnRemoved` |
| `explosionEvent` | `World.OnExplosion(function(explosion) end)`; to refuse a type, `World.SetExplosionAllowed` |
| a death or a hit the client watched for | `Player.OnDied(function(player, death) end)`, `Player.OnDamaged(function(player, hit) end)` |
| `CancelEvent()` | return `false` from an asking hook: `Player.OnConnecting`, `Player.OnDamaged`, `Player.OnMoneyChanging`, `Vehicle.OnProposed`, `Vehicle.OnEntering`, `Pickup.OnPickingUp`, `Streets.OnProposed` |

**Players, commands, keys**

| FiveM | ROME VI |
| --- | --- |
| `GetPlayers()` | `Player.All()` (objects) |
| an id | `Player.Get(id)` |
| `GetPlayerName(id)` | `player.Name` |
| `GetPlayerIdentifiers(id)`, `GetNumPlayerIdentifiers(id)` | `player:GetIdentifiers()`, `#player:GetIdentifiers()` |
| `GetPlayerIdentifier(id, 0)`, `license:` | `player.Account` (`'account:<id>'`) |
| `DropPlayer(id, reason)` | `player:Kick(reason)` |
| `IsPlayerAceAllowed(id, object)` | `player:IsAllowed(object)`; `player:IsAdmin()` |
| `IsAceAllowed(object)`, `IsPrincipalAceAllowed(principal, object)` | `Resource.IsAllowed(object)`, `Permission.IsAllowed(principal, object)` |
| FiveM's spawnmanager: `spawnPlayer` | `player:Spawn(position, heading?)`: heading in degrees |
| a dependency on FiveM's `spawnmanager` | none: remove it. ROME VI's own `spawnmanager` is another resource with the same name: it spawns who joins and has no exports |
| `GetEntityCoords(GetPlayerPed(id))`, `SetEntityCoords(...)` | `player:GetPosition()`, `player:SetPosition(position)` |
| health, armour, weapons on a player's ped | `player:GetHealth()`, `player:SetHealth(h)`, `player:GetArmour()`, `player:SetArmour(a)`, `player:GiveWeapon(weapon)`, `player:RemoveWeapon()`, `player:GetWeapon()`, `player:IsDead()` |
| `GetVehiclePedIsIn`, `SetPedIntoVehicle`, `TaskLeaveVehicle` on a player's ped | `player:GetVehicle()`, `player:GetSeat()`, `player:PutInVehicle(vehicle, seat?)`, `player:LeaveVehicle()` |
| `GetPlayerRoutingBucket`, `SetPlayerRoutingBucket` | `player:GetBucket()`, `player:SetBucket(bucket)` |
| `RegisterCommand(name, fn, restricted)` | `Command.Register(name, function(player, args, raw, options) end, { restricted = true })`: `player` is nil for the console |
| `ExecuteCommand(line)` | `Command.Run(line)`; as a player `player:RunCommand(line)` |
| `ExecuteCommand('sv_hostname ...')`, `ExecuteCommand('sv_maxclients ...')` | The same names: `Command.Run('sv_hostname "Name"')`, `Command.Run('sv_maxclients 16')`; any other server setting is `Command.Run('set <name> <value>')` (`set voice_radius 30`) |
| `RegisterKeyMapping` with its command | `Key.OnPressed(key, function(player) end)`, `Key.OnReleased` |
| `DisableControlAction` every frame | `player:DisableControls(controls, pad?)` until `task:Cancel()` |
| `RequestModel` and a wait loop | `player:Preload({ models = { ... } }):Await()` |

**Entities**

| FiveM | ROME VI |
| --- | --- |
| `CreateVehicle(model, x, y, z, h, ...)` | `Vehicle.Create(model, position, heading?)` |
| `CreatePed(type, model, x, y, z, h, ...)`, `CreatePedInsideVehicle` | `Ped.Create(model, position, heading?)`, `Ped.CreateInVehicle(model, vehicle, seat?)` |
| `CreateObject`, `CreateObjectNoOffset` | `Object.Create(model, position)` |
| `CreatePickup` | `Pickup.Create(model, position, respawnMs?)` (milliseconds) and `Pickup.OnCollected` |
| `GetAllVehicles`, `GetAllPeds`, `GetAllObjects` | `Vehicle.All()`, `Ped.All()`, `Object.All()` |
| `DeleteEntity`, `DoesEntityExist` | `entity:Delete()`, `entity:Exists()` |
| `GetEntityCoords`, `SetEntityCoords`, `GetEntityHeading`, `SetEntityHeading` | `entity:GetPosition()`, `entity:SetPosition(position)`, `entity:GetHeading()`, `entity:SetHeading(degrees)` |
| `GetEntityVelocity`, `SetEntityVelocity`, `GetEntitySpeed` | `entity:GetVelocity()`, `entity:SetVelocity(v)`, `entity:GetSpeed()` |
| `GetEntityModel`, `GetEntityType` | `entity.Model` (64-bit key), `entity.Kind` |
| `GetEntityPopulationType`, `NetworkGetEntityOwner`, `SetEntityOrphanMode` | `entity:IsFromStreets()`, `entity:GetSimulator()`, `entity:SetLifetime(mode)` |
| `GetEntityRoutingBucket`, `SetEntityRoutingBucket` | `entity:GetBucket()`, `entity:SetBucket(bucket)` |
| engine, lock, engine and body health of a vehicle | `vehicle:IsEngineOn()`, `vehicle:SetEngineOn(on)`, `vehicle:IsLocked()`, `vehicle:SetLocked(locked)`, `vehicle:GetEngineHealth()`, `vehicle:SetEngineHealth(h)`, `vehicle:GetBodyHealth()`, `vehicle:SetBodyHealth(h)` |
| a vehicle's radio station | `vehicle:GetRadioStation()`, `vehicle:SetRadioStation(station)` (a station's name or hash, `'off'`, `'server'`, nil) |
| `GetPedInVehicleSeat(vehicle, seat)` | `vehicle:GetOccupant(seat)` |
| a ped's health, max health, armour, invincibility, freezing, weapons | `ped:GetHealth()`, `ped:SetHealth(h)`, `ped:GetMaxHealth()`, `ped:SetMaxHealth(m)`, `ped:GetArmour()`, `ped:SetArmour(a)`, `ped:IsInvincible()`, `ped:SetInvincible(on)`, `ped:IsFrozen()`, `ped:SetFrozen(on)`, `ped:GiveWeapon(weapon)`, `ped:RemoveWeapon()`, `ped:GetWeapon()` |
| `TaskGoToCoordAnyMeans`, `TaskGoStraightToCoord`, `TaskFollowNavMeshToCoord` | `ped:GoTo(position, speed?)` |
| `TaskGoToEntity`, `TaskFollowToOffsetOfEntity`, `TaskCombatPed` | `ped:Follow(target, distance?, speed?)`, `ped:FollowAtOffset(target, offset, speed?)`, `ped:Attack(target)` |
| `TaskEnterVehicle`, `TaskLeaveVehicle`, `TaskPlayAnim` | `ped:EnterVehicle(vehicle, seat?)`, `ped:LeaveVehicle()`, `ped:PlayAnimation(dictionary, name, { duration, flags, aiFlags })` |
| `TaskStandStill`, `TaskWanderStandard`, `ClearPedTasks` | `ped:StandStill()`, `ped:Wander()`, `ped:ClearTask()` |
| `AddRelationshipGroup`, `SetRelationshipBetweenGroups` | `RelationshipGroup.Create(name)`, `group:SetFeeling(other, 'hate')` (a word) |
| `SetPedRelationshipGroupHash`, `GetPedRelationshipGroupHash` | `ped:SetGroup(group)`, `ped:GetGroup()` |
| `FreezeEntityPosition` on an object | `object:SetFrozen(on)` |
| `AddDoorToSystem`, `DoorSystemSetDoorState`, `RemoveDoorFromSystem` | `Door.Add(name, model, position)`, `door:SetLocked(locked)`, `door:Remove()` |
| `SetRoutingBucketPopulationEnabled`, `SetRoutingBucketEntityLockdownMode` | `Bucket.Get(n):SetPopulationEnabled(on)`, `Bucket.Get(n):SetEntityLockdown(mode)` |
| a weather and time sync resource | `Bucket.Get(0):SetWeather(weather, seconds)`, `:SetTime(hour, minute)`, `:SetTimeFrozen(frozen)`, `:SetTimeSpeed(speed)` (the main world: needs the owner's `resources_set_weather_time = true` under `[world]` in server.toml) |

**Data, web, pages, vectors**

| FiveM | ROME VI |
| --- | --- |
| `SetResourceKvp*`, `GetResourceKvp*`, `DeleteResourceKvp` | `Storage.Set(key, value)`, `Storage.Get(key)`, `Storage.Set(key, nil)` |
| oxmysql `MySQL.query`, `scalar`, `insert`, `update`, `transaction` | `Database.Query`, `Database.Scalar`, `Database.Insert`, `Database.Execute`, `Database.Transaction`: SQLite, at once, `?` with a list, no `.await` |
| `PerformHttpRequest(url, cb, method, body, headers)` | `Http.Request({ url = ..., method = ..., body = ..., headers = ... })`, `Http.Get`, `Http.Post`: a promise of `{ status, ok, body, headers, error }` |
| `SendNUIMessage(data)` | `Nui.Send(player, data)`, `Nui.SendAll(data)` (in a game: `Nui.Send(data)`) |
| `SetNuiFocus(focus, cursor)` | `Nui.SetFocus(player, focus, cursor)` |
| `RegisterNUICallback(name, function(data, cb) end)` | `Nui.OnCallback(name, function(player, data) return answer end)` |
| page: `fetch('https://' + GetParentResourceName() + '/name', ...)` | page: `Nui.call(name, data)` (a promise of the answer) |
| page: a `message` event listener, `GetParentResourceName()` | page: `Nui.onMessage(fn)`, `Nui.resource` |
| `vector2/3/4`, `vec2/3/4` | `Vector2`, `Vector3`, `Vector4` |
| `#(a - b)`, `#v`, `norm(v)`, `v.xy`, `v.xyz` | `a:Distance(b)`, `v:Length()`, `v:Normalized()`, `v:ToVector2()`, `v:ToVector3()` |
| `GetHashKey(name)`, `` `name` `` | `Hash.Of(name)`: 32-bit, for weapons, relationship groups, controls, weather |
| `GetHashKey(model)` | the model's name, or `Hash.Model(name)`: a 64-bit key |

**Appearance** (GTA VI dresses a person as a model wearing pieces of its wardrobe, 32-bit
hashes; no drawables, textures, props, head blends, overlays or colour indexes)

| FiveM | ROME VI |
| --- | --- |
| `SetPedComponentVariation`, `SetPedPropIndex`, `ClearPedProp` | `player:SetSkin({ model = ..., pieces = { ... } })`: clothes, hats, glasses, watches are pieces (`get_catalog` peds' wardrobes, `clothing`) |
| `GetNumberOfPedDrawableVariations`, `GetNumberOfPedPropDrawableVariations` | `#Wardrobe.GetPieces(model, category)` or the `count` of `Wardrobe.GetCategories(model)`: a component or prop slot is a category, a drawable a piece (`Wardrobe.GetPieces(model, category)[index]`) |
| `GetNumberOfPedTextureVariations`, `GetNumberOfPedPropTextureVariations` | `#Wardrobe.GetVariants(model, piece)` (a piece's colour keys, worn through a skin's `variants`); a shop garment's other colour is another piece of the same category |
| `GetPedDrawableVariation`, `GetPedPropIndex` | the piece of `player:GetSkin().pieces` whose `Wardrobe.GetCategory(piece)` is that category |
| a menu looping over components 0-11 and props 0-7 | a loop over `Wardrobe.GetCategories(model)`; never a hardcoded list of pieces |
| `GetNumHairColors`, `GetNumMakeupColors`, head overlay counts | `#Wardrobe.GetPieces(model, 'haircolor')`, and the make-up and tattoo categories |
| `SetPedHeadBlendData`, `SetPedFaceFeature` | none: a face is a head piece with its eyes, teeth and eye caps, and a skin piece |
| `SetPedHeadOverlay`, `SetPedHairColor`, `SetPedEyeColor`, their colours and counts | a piece of each category (beard, eyebrows, make-up) and a colour piece beside it (`haircolor`, `beardcolor`, `browscolor`); another eyes piece; `get_catalog` kind `styles` |
| `AddPedDecorationFromHashes`, `ClearPedDecorations` | a tattoo piece in the skin's `pieces` (its category is its body zone); off: a skin without it |
| `SetPlayerModel` | `player:SetSkin({ model = name })` |
| a clothing shop's try-on | `player:PreviewSkin(skin, position, heading)` |
| reading what a ped wears | `player:GetSkin()`; in a game `_IS_PED_WEARING_ITEM_IN_CATEGORY`, `_GET_KIT_CATEGORY` |
| `DisplayRadar` | `_SET_SHOW_MINIMAP_OVERRIDE` in an in-game function (which value hides it is unconfirmed) |

A native that changes clothes changes one game only; the skin is what everyone sees and what
the server keeps. Keep the resource's menus and saved looks; turn each look into a skin.

**Natives**

| FiveM | ROME VI |
| --- | --- |
| a native in a client script, `SetPedArmour(ped, 100)` | in an in-game function `Native.Ped.SET_PED_ARMOUR(ped, 100)` |
| the same, for one player, from the server | `player.Native.Ped.SET_PED_ARMOUR(player, 100)`: sends, returns nothing |
| a native whose result the server needs | `player.Native.Await.Entity.GET_ENTITY_HEALTH(player)`: in a thread |
| `PlayerPedId()` | on the server the player object; in an in-game function `Native.Player.PLAYER_PED_ID()` |

One spelling per native, the game's, under its one domain. Every argument is required. Natives
return that game's handles, which mean nothing on the server or in another game.

## A before and after

```lua before
-- client.lua
RegisterNetEvent('hospital:heal', function()
    SetEntityHealth(PlayerPedId(), 200)
    ClearPedBloodDamage(PlayerPedId())
end)
-- server.lua
RegisterCommand('heal', function(source)
    if IsPlayerAceAllowed(source, 'hospital.heal') then
        TriggerClientEvent('hospital:heal', source)
    end
end, false)
```

```lua
Command.Register('heal', function(player)
    if not player then return end
    if not player:IsAllowed('hospital.heal') then return end
    player:SetHealth(200)
    player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
end)
```

Every frame in the game becomes an in-game function. Inside, only `Native`, `Thread.Wait`,
`Timer.Now`, `Key.IsDown`, `Key.WasPressed`, `Key.WasReleased`, `Nui.Send`, `Nui.SetFocus`,
`Nui.OnCallback`, `Server.Report`, `Server.OnMessage`, `Json`, `Hash`, the vectors,
`Resource.Name` and the standard library; no local of the server script.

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

Where the client used `TriggerServerEvent`, the in-game function calls `Server.Report(data)` and
the server hears it with `task:OnReport(fn)`.

## What has no equivalent

Tell the user, rather than working around it badly:

- client scripts as such (their work moved as above);
- `TriggerClientEvent`: use `Nui.Send`, `task:Send`, `player.Native`, or `fn:Run`;
- `RegisterNetEvent`, `TriggerServerEvent`: a page calls `Nui.call`, an in-game function
  `Server.Report`;
- `CancelEvent`, `WasEventCanceled`: an asking hook's handler returns `false`;
- `Citizen.InvokeNative` by hash: natives by name only;
- `quat`; `vec` (name the size); `GetPlayerPed` (pass the player); `GetGameMode` (a game mode is
  a resource);
- `-1` for everyone: loop `Player.All()`, `Nui.SendAll`, `fn:RunForAll`;
- state bags that reach the games: `player:SetData` and `entity:SetData` keep values on the server;
- other manifest keys, and loading pages (`player.LoadingScreen` changes the game's own); streamed assets in GTA V's formats (`stream/` takes this
  game's own formats only, and nothing converts);
- CfxLua's backtick hashes: they become `Hash.Of('name')` (`a += 1` and `a?.b` are Pluto's too and
  stay);
- JavaScript and C# resources: scripts are Pluto (JavaScript only in a page);
- frameworks (ESX, QBCore, ox_lib): port them first, or port the resource not to need them.

## Game names are GTA VI's

Models, weapons, animations and their flags, coordinates and natives belong to GTA VI. Never
translate GTA V's names or hashes (`WEAPON_` names, GTA V's vehicle, ped and object names, its
animation dictionaries, its coordinates). Weapons are `WEAPONSPEC_` names; models are names or
64-bit keys. Look GTA VI's up with `get_catalog`; when it is not known, leave a clear TODO and say
so, never GTA V's.

## Rules

- What a page or a player's game sends is the player's word. Check who, what, how much and how
  far on the server, every time.
- Never pass a handle from one game to another or keep one on the server as if it were an object.
- `player.Native.Await` only in a thread, never in a tight loop. Every-frame work goes in an
  in-game function.
- Pluto 0.14, a superset of Lua 5.5, written as plain Lua: four spaces, `local` for every variable.
  Tables have no methods (`table.insert(t, x)`), and Pluto's extra libraries (`json`, `http`...)
  are not there.
- Leave the page's HTML and CSS as they are; change only its calls to the resource.
- You cannot run the game. Say plainly what was not tested in it.

## Report

End with: what moved to the server; what became in-game functions and pages; which names you
checked in the reference; what was dropped and why (no equivalent, natives GTA VI does not have,
streamed assets); what the user must test in the game.
