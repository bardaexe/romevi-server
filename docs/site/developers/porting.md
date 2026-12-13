---
title: Porting from FiveM
description: What each FiveM idea becomes on ROME VI, how to move client logic to the server, compatibility mode, and a checklist.
audience: developers
order: 17
section: Moving over
---

# Porting from FiveM

A port is not a translation of the client script. It is moving the client script's logic into
the server script, replacing "do it here" with "tell that player's game to do it", and keeping
in [in-game functions](in-game-functions.md) only what has to run in the game every frame.

Read [How a ROME VI resource works](index.md) first if you have not.

## What maps to what

| On FiveM | On ROME VI |
| --- | --- |
| `fxmanifest.lua` | `manifest.lua`, the same words. `tools/convert-fivem.py` writes it |
| `client_scripts` | None. Their logic moves to the server. Until then: [compatibility mode](#compatibility-mode-while-you-port) |
| `shared_scripts` | Server scripts that run first. Nothing is shared with players |
| A native in a client script: `SetEntityHealth(ped, 200)` | `InvokeNative(player, 'SET_ENTITY_HEALTH', ped, 200)` |
| A native whose result you need | `AwaitNative(player, ...)` in `CreateThread`, or `InvokeNative(..., function(ok, result) end)` |
| `PlayerPedId()` | `AwaitNative(player, 'PLAYER_PED_ID')`: a handle for that player's game only |
| OneSync `GetEntityCoords(GetPlayerPed(source))` | `GetEntityCoords(player)`: no native needed |
| OneSync `GiveWeaponToPed`, `SetPedArmour`, `SetEntityHealth` on `GetPlayerPed(source)` | The same calls with the player's id: their game does it. Use `WEAPONSPEC_` names. Other ped functions take shared peds only: do those in an in-game function |
| `TriggerServerEvent` / `RegisterNetEvent` | Gone with the client script. A player's action arrives as a command, a page callback, a key mapping or a `Report` |
| `TriggerClientEvent(name, player, ...)` | The server does what the client handler did: `InvokeNative`, `SendNUIMessage` |
| `TriggerEvent`, `AddEventHandler`, `exports` | The same, between server scripts. Manifest `exports { }` lists become `exports('name', fn)` calls |
| `RegisterCommand` on the client | `RegisterCommand` on the server |
| Chat and `/commands` | No built-in chat: a resource with a page runs the line with `ExecuteCommand(line, player)` ([Commands](commands.md)) |
| `RegisterKeyMapping` | The same words in the **server** script; the key raises a server event |
| A `while true do Wait(0)` loop: keys, drawing, distances | An in-game function, or a slow loop on the server when it knows enough |
| `DisableControlAction` every frame | `DisableControls(player, controls)` |
| `RequestModel` and a wait loop | `Preload(player, { models = { 'name', ... } }):await()` |
| `SendNUIMessage`, `SetNuiFocus`, `RegisterNUICallback` | The same three in the **server** script, with the player. The page does not change |
| oxmysql, mysql-async | Built in: `MySQL.query`, `insert`, `scalar`, `update`, `transaction`. The database is SQLite |
| `PerformHttpRequest`, `PerformHttpRequestAwait` | The same, on the server: callback `(status, body, headers, errorData)`; limits in [Server scripts](server-scripts.md#http-requests) |
| `promise.new`, `p:resolve`, `p:next`, `promise.all`, `Citizen.Await` | The same, on the server; `Citizen.Await` only inside a thread |
| `GetPlayerIdentifier(src, 0)`, `GetNumPlayerIdentifiers` | The same: index 0 is `account:<portal account id>` |
| KVP, ACEs, `onResourceStart`/`Stop`, `playerJoining`, `playerDropped` | The same |
| spawnmanager | `SpawnPlayer(player, x, y, z, heading)`, then `romevi:playerSpawned` |
| `SetEntityCoords(PlayerPedId(), ...)` | `SetEntityCoords(player, x, y, z)` |
| CfxLua: `` `adder` ``, `a += 1`, `a?.b` | Lua 5.4: `GetHashKey('adder')`, `a = a + 1`, `a and a.b` (a 32-bit hash: for a model, see below) |
| `GetHashKey(model)` for `CreateVehicle`, `RequestModel`, `GetEntityModel` comparisons | The model's name itself, or `GetModelKey(name)`: GTA VI's model keys are 64-bit |
| Entity handles are numbers | Handles are strings from a native, for one player's game. `nil` is no entity |
| State bags | A table in the server script |
| Routing buckets (`SetPlayerRoutingBucket`, `SetEntityRoutingBucket`, population, lockdown) | The same calls. A bucket nobody is in closes after `routing_bucket_idle_seconds` and its entities are deleted; time and weather are set per bucket on the server ([Routing buckets](routing-buckets.md#coming-from-fivem)) |
| A weather or time sync resource (vSync and the like) | Gone: the server sends each game its bucket's time and weather. `SetRoutingBucketTime`, `SetRoutingBucketWeather`, `FreezeRoutingBucketTime` for a bucket other than 0; `world_weather` for bucket 0 |
| Nothing: FiveM has no profile to ask for | `GetPlayerProfile(player, { 'nickname', 'avatar' }, function(profile, refused) end)`: the player's ROME VI profile, as they choose to share it ([Player profiles](player-profiles.md)) |
| `data_file`, `stream/`, maps, loading screens | Not there: resources stream no game assets |
| JavaScript and C# | Lua only |

## Game names are GTA VI's

Models, weapons, animations, their flags, coordinates and natives all belong to **GTA VI**.
ROME VI translates none of GTA V's:

- GTA V's `adder`, `WEAPON_PISTOL`, `prop_*` model names and `mp_*` animation dictionaries do
  not exist in GTA VI. Weapons are `WEAPONSPEC_` names
  (`GetHashKey('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')`); models are GTA VI's 64-bit keys.
- **A model is its name or its 64-bit key, never `GetHashKey`.** `GetHashKey` (and CfxLua's
  `` `name` ``) give the name's 32-bit hash, as in FiveM: right for weapons, relationship groups
  and controls. Model natives (`REQUEST_MODEL`, `IS_MODEL_VALID`, `HAS_MODEL_LOADED`,
  `GET_ENTITY_MODEL`...) and `CreateVehicle`, `CreatePed`, `CreateObject` take GTA VI's 64-bit
  model key: give the name itself (`CreateVehicle('airbus', ...)`) or
  [`GetModelKey('airbus')`](ref:function/GetModelKey). A 32-bit hash where a model key goes is
  simply the wrong key: nothing maps one to the other, and the game finds no such model. Compare
  `GetEntityModel(car) == GetModelKey('airbus')`, not `== GetHashKey('airbus')`.
- Many natives share a name with GTA V's, and some of those take other arguments. GTA V's
  `CREATE_VEHICLE` does not exist in GTA VI. Look each native up in the reference.
- `TaskPlayAnim` flags are GTA VI's own: `flags` its `eAnimFlags`, `aiFlags` (an argument GTA
  V's call does not have) its `eTaskAnimationAiFlags`. GTA V's values are passed as they are,
  not converted.
- Coordinates from GTA V's map mean nothing in GTA VI's.

## Moving client logic to the server

Take each thing the client script does and ask what it is.

**1. It decides something** (may they open the shop, the price, did they win). It was never
safe on the client. Move it to the server as it is.

**2. It does something in the game** (heal, give a weapon, play an animation). The server tells
the game:

```lua
-- FiveM, client.lua
RegisterNetEvent('hospital:heal', function()
    local ped = PlayerPedId()
    SetEntityHealth(ped, 200)
    ClearPedBloodDamage(ped)
end)

-- FiveM, server.lua
RegisterCommand('heal', function(source)
    if IsPlayerAceAllowed(source, 'hospital.heal') then
        TriggerClientEvent('hospital:heal', source)
    end
end, false)
```

```lua
-- ROME VI, server.lua: all of it
RegisterCommand('heal', function(player)
    if not IsPlayerAceAllowed(player, 'hospital.heal') then return end
    CreateThread(function()
        local ped = AwaitNative(player, 'PLAYER_PED_ID')
        InvokeNative(player, 'SET_ENTITY_HEALTH', ped, 200)
        InvokeNative(player, 'CLEAR_PED_BLOOD_DAMAGE', ped)
    end)
end, false)
```

**3. It asks the game something.** If the server knows (`GetEntityCoords(player)`,
`GetPlayers()`, what your script stored), use that. Otherwise `AwaitNative`, when it matters,
not every frame.

**4. It shows something** (HUD, menu, notification, text). That is a [page](pages.md). Drawing
natives called every frame (`DrawText`, `DrawMarker`) do not port: GTA VI's are not known yet.

**5. It listens for input.** A menu is a page with the focus. A key is `RegisterKeyMapping` on
the server. Anything else is a command.

**6. It loops every frame.** If the server knows enough, loop slowly there:

```lua
CreateThread(function()
    while true do
        for _, player in ipairs(GetPlayers()) do
            local at = GetEntityCoords(player)
            if at and #(at - SHOP) < 2.0 then
                offerShop(player)
            end
        end
        Wait(500)
    end
end)
```

What truly needs every frame in the game becomes an in-game function:

```lua
-- FiveM, client.lua
CreateThread(function()
    while true do
        SendNUIMessage({ action = 'health', value = GetEntityHealth(PlayerPedId()) })
        if IsControlJustPressed(0, 38) then TriggerServerEvent('shop:open') end
        Wait(0)
    end
end)
```

```lua
-- ROME VI, server.lua: written here, run in the player's game
local Hud = InGameFunction(function()
    while true do
        SendNUIMessage({ action = 'health', value = GET_ENTITY_HEALTH(PLAYER_PED_ID()) })
        if IsKeyJustPressed('E') then Report('open') end
        Wait(0)
    end
end)

AddEventHandler('romevi:playerSpawned', function()
    local player = source
    Hud:run(player):onReport(function(what)
        if what == 'open' and nearShop(player) then openShop(player) end   -- decided here
    end)
end)
```

## Pages

The page's own files stay as they are. Move `SendNUIMessage`, `SetNuiFocus` and
`RegisterNUICallback` to the server with the player as the first argument (`source` in a
callback). Then:

- Have the page call a `ready` callback when it has loaded, and send from there.
- List in `ui_sites` every site the page loads from (search its files for `https://`), or ship
  those files with the resource.
- Check what plays: MP4 needs Windows' own decoders; WebM plays everywhere.

See [Pages](pages.md).

## Data

```lua
-- oxmysql
local rows = MySQL.query.await('SELECT * FROM users WHERE identifier = ?', { id })
-- ROME VI: the same call, built in. Remove '@oxmysql/lib/MySQL.lua' and the dependency.
```

`MySQL.Async.*`, `MySQL.Sync.*`, `MySQL.single`, `MySQL.prepare` and `exports.oxmysql:...`
become `MySQL.query`, `insert`, `scalar`, `update` or `transaction`. Rewrite MySQL-only SQL for
SQLite. FiveM's `license:` identifiers become `account:<id>`, which is always
`GetPlayerIdentifier(source, 0)` (see [Server scripts](server-scripts.md#players)).

## What has no place yet

Say so in the port rather than working around it badly:

- **Streamed assets**: maps, vehicles, clothes, loading screens.
- **Drawing natives**: draw with a page.
- **Another resource's files** (`@ox_lib/init.lua`): depend on it and use its exports.
- **Frameworks** (ESX, QBCore, ox_lib): port them first, or port your resource to not need
  them. Their client halves are most of what they are.

## Compatibility mode while you port

A FiveM resource with client scripts does not start:

```text
manifest.lua line 4: `client_scripts` lists `client/main.lua`, but ROME VI resources have no client scripts: ...
```

`legacy_client_scripts 'yes'` in the manifest lets it start, and runs those scripts in players'
games the FiveM way:

```lua
legacy_client_scripts 'yes'
client_scripts { 'client/main.lua', 'client/hud.lua' }
shared_script 'config.lua'       -- now runs in the game too
files { 'data/items.json' }      -- now sent to players too
```

What a legacy client script has: GTA VI's natives by name and `Citizen.InvokeNative`, vectors,
threads, `RegisterNetEvent`/`TriggerServerEvent` (the server's `TriggerClientEvent` reaches
them), its page as on FiveM, `exports`, `LoadResourceFile`, and CfxLua syntax in every script of
the resource. What it does not have: FiveM's functions that are not game natives, state bags,
and GTA V natives GTA VI lacks.

The server warns each time such a resource starts:

```text
resource  warning: hud runs 2 client scripts in players' games (legacy_client_scripts): compatibility mode for FiveM resources. ROME VI resources run on the server; docs/PORTING.md shows how to move them
```

Use it to keep a resource running while you move it one feature at a time. **The port is done
when the line is gone.** What runs in a player's game can be changed by that player, so nothing
in a legacy script can be trusted.

## The manifest, by tool

```sh
python tools/convert-fivem.py resources/[fivem]/shops -o resources/[local]/shops
```

It writes `manifest.lua` from `fxmanifest.lua`, sets `legacy_client_scripts 'yes'` when there
are client scripts, and copies the files. It does not touch the scripts. Add `--dry-run` to see
what it would write.

## Checklist

1. Read the whole resource first. List what the client script does under the six headings
   above.
2. Write `manifest.lua` (or run the tool). Remove `@oxmysql/...` and other `@resource/file`
   lines; add `dependency` for resources whose exports you use.
3. Start it in compatibility mode if you want it running while you work.
4. Move decisions to the server. Every net event the client used to send is a place a player
   could lie: check the player, the price, the distance.
5. Replace each native call with `InvokeNative`/`AwaitNative`, after looking the native up.
6. Move the three NUI functions to the server. Leave the page alone.
7. Replace client commands with server commands, page callbacks or key mappings.
8. Put what must run every frame in in-game functions, with values as arguments.
9. Replace per-player client state with a table by player on the server; clear it on
   `playerDropped`.
10. Rewrite CfxLua syntax and MySQL calls; check the SQL against SQLite.
11. Replace GTA V model, weapon and animation names and flags with GTA VI's.
12. Delete the client scripts and `legacy_client_scripts`. The resource starts without a
    warning.
13. Start it and read the console. Test with a player in the game: only the game proves a
    native call.

## With an AI agent

The server package ships two skills for Claude Code: `.claude/skills/port-fivem-resource`
follows this guide resource by resource, and `.claude/skills/romevi-resources` writes and fixes
ROME VI resources and server.cfg. Open the server's folder in Claude Code and ask it to port a
resource; it offers to connect the ROME VI docs MCP server (`https://api.romevi.net/mcp`), which
lets any AI tool look up every function, native and setting instead of guessing. Whatever does the port, the rules are the same: never
invent a native, never pass a handle from one player's game to another's, decide on the server,
and finish with a list of what moved, what was dropped, what stays legacy, and what needs
testing in the game.
