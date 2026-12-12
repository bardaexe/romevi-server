# Porting a FiveM resource to ROME VI

This guide is for whoever does the port: a person, or an AI coding agent working through
a resource file by file. It says how ROME VI differs from FiveM, what each FiveM idea
becomes, and what to do in which order. [HOSTING.md](HOSTING.md) is the reference for
every function named here; [natives/README.md](natives/README.md) lists the game's natives.

## The one difference that matters

On FiveM a resource is two programs: a client script in every player's game, which calls
natives, draws, reads keys and owns what it creates, and a server script they talk to
with events.

On ROME VI a resource is one program, and it runs on the server.

- The **server script decides and does everything**. When something has to happen in a
  player's game, the server tells that game: run this native, show this page, move here.
- The **server owns the world's entities**. A player's game shows them and reports; it
  does not decide who owns what.
- A **player's game runs no code of yours**. The only thing a resource sends to players
  is its page (NUI: HTML, CSS, JavaScript), and the server drives that too.

So a port is not a translation of the client script. It is moving the client script's
logic into the server script, and replacing "do it here" with "tell that player's game to
do it".

Why: what runs in a player's game can be read and changed by the player. On ROME VI there
is nothing there to change. Money, items, permissions and positions are decided where the
player cannot reach.

## What a ported resource looks like

```lua
-- manifest.lua
fx_version 'cerulean'                 -- read and ignored
server_scripts { 'config.lua', 'server/main.lua' }
files { 'ui/**/*' }                   -- the page's files
ui_page 'ui/index.html'               -- optional: a page over the game
dependency 'base'
```

No `client_scripts`. `shared_scripts` still works and means "runs before the server
scripts"; nothing is shared with players. `files` without a `ui_page` is data the scripts
read with `LoadResourceFile` (`.lua`, `.json`, `.txt`).

## Concept by concept

| On FiveM | On ROME VI |
| --- | --- |
| `fxmanifest.lua` | `manifest.lua`, the same words. `tools/convert-fivem.py` writes it ([below](#the-manifest-by-tool)) |
| `client_scripts` | None. Their logic moves to the server scripts. Until then: [`legacy_client_scripts 'yes'`](#compatibility-mode-while-you-port) |
| `shared_scripts` | Server scripts that run first (config, shared tables) |
| A native in a client script: `SetEntityHealth(ped, 200)` | The server runs it in that player's game: `InvokeNative(player, 'SET_ENTITY_HEALTH', ped, 200)` |
| A native whose result you need: `GetEntityCoords(ped)` | `AwaitNative(player, 'GET_ENTITY_COORDS', ped, true)` inside `CreateThread`, or `InvokeNative(..., function(ok, coords) end)` |
| `PlayerPedId()` | `AwaitNative(player, 'PLAYER_PED_ID')`: a handle that means something in that player's game only |
| `GetPlayerPed(source)`, `GetEntityCoords(ped)` on the server (OneSync) | `GetEntityCoords(player)`: the server tracks where players are; no native needed |
| `TriggerServerEvent` from the client, `RegisterNetEvent` on the server | Gone with the client script. What the player does reaches the server as a command, or a page callback |
| `TriggerClientEvent(name, player, ...)` | Whatever the client handler did, the server does: `InvokeNative(player, ...)`, `SendNUIMessage(player, ...)` |
| `TriggerEvent`, `AddEventHandler` between resources | The same, on the server |
| `exports('name', fn)`, `exports.res:name()` | The same, between server scripts. Manifest `exports { }` lists become `exports('name', fn)` calls |
| `RegisterCommand` on the client | `RegisterCommand(name, function(player, args, raw) end, restricted)` on the server |
| Chat, and players typing `/commands` | No built-in chat: a resource with a page. Its server script runs what the player typed as that player with `ExecuteCommand(line, player)` ([Commands of your own](HOSTING.md#commands-of-your-own)) |
| `RegisterKeyMapping`, `IsControlJustPressed` each frame | No server-side key bindings yet: a command, or a focused page that hears keys. See [What has no place yet](#what-has-no-place-yet) |
| NUI: `SendNUIMessage(data)`, `SetNuiFocus(a, b)`, `RegisterNUICallback` in the client script | The same three in the **server** script, with the player: `SendNUIMessage(player, data)`, `SetNuiFocus(player, a, b)`, `RegisterNUICallback(name, function(data, cb) end)` where `source` is the player. The page itself does not change |
| `oxmysql` / `mysql-async` | Built in: `MySQL.query`, `insert`, `scalar`, `update`, `transaction`, each with `.await`. The database is SQLite: check the SQL |
| `SetResourceKvp` / `GetResourceKvp` | The same, on the server |
| ACEs: `IsPlayerAceAllowed`, `add_ace`, `add_principal` | The same ([Permissions](HOSTING.md#permissions-aces-and-principals)) |
| `playerConnecting`, `playerJoining`, `playerDropped` | `playerJoining` and `playerDropped` (`source` is the player) |
| `onResourceStart`, `onResourceStop` | The same |
| Spawning the player (spawnmanager) | `SpawnPlayer(player, x, y, z, heading)`; `romevi:playerSpawned` follows |
| `SetEntityCoords(PlayerPedId(), x, y, z)` to teleport | `SetEntityCoords(player, x, y, z)` |
| `vector3(x, y, z)`, `#(a - b)` | The same |
| `` `adder` ``, `GetHashKey('adder')`, `joaat` | `GetHashKey('adder')`. A `Hash` argument of a native also takes the name: `'adder'` |
| CfxLua syntax: `a += 1`, `a?.b` | Standard Lua 5.4: `a = a + 1`, `a and a.b` |
| Entity handles are numbers | Handles are strings a native gave you; `nil` is no entity. They mean nothing in another player's game |
| State bags, `Entity(e).state`, `Player(id).state` | A table in the server script. Tell the games what they need to show |
| `data_file`, `stream/`, `this_is_a_map`, `loadscreen` | Not there: ROME VI streams no game assets from resources |
| JavaScript and C# scripts | Lua only |
| GTA V natives, models, coordinates, animations | GTA VI's. Many natives share a name with GTA V's, some take other arguments; models and places differ. Look each one up |

## Moving client logic to the server

Take each thing the client script does and ask what it is.

**1. It decides something** (may this player open the shop, how much does it cost, did
they win). It was never safe in the client. Move it to the server as it is.

**2. It does something in the game** (heal, give a weapon, put the player in a vehicle,
play an animation). The server tells the game:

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

`InvokeNative` without a callback sends and returns at once. `AwaitNative` waits for the
answer, so it lives in `CreateThread`. A player's ped handle stays the same until they
respawn: ask once and keep it in a table by player; drop it on `playerDropped`.

**3. It asks the game something** (where am I, what am I driving, am I aiming). If the
server already knows (`GetEntityCoords(player)`, `GetPlayers()`, what your own script
stored), use that. Otherwise ask with `AwaitNative`, when it matters, not every frame: an
answer takes up to about half a second, and it is the player's game answering, so do not
trust it with money.

**4. It shows something** (a HUD, a menu, a notification, text on screen). That is a
page: put it in `ui_page`, and send it what to show with `SendNUIMessage(player, data)`.
Drawing natives called every frame (`DrawText`, `DrawMarker`) do not port; a page does
the same without a loop.

**5. It listens for input.** A menu or form is a page with the focus
(`SetNuiFocus(player, true, true)`) calling back (`RegisterNUICallback`). Something the
player triggers anywhere is a command.

**6. It loops every frame** (`while true do Wait(0) ... end`) to check a distance, disable
a control or draw. On the server, loop slowly (`Wait(500)`) over what the server knows:
`#(GetEntityCoords(player) - shop.coords) < 2.0`. What truly needs every frame in the
game has [no place yet](#what-has-no-place-yet).

### A page (NUI)

```lua
-- FiveM, client.lua
RegisterNUICallback('buy', function(data, cb)
    TriggerServerEvent('shop:buy', data.item)
    cb('ok')
end)
RegisterNetEvent('shop:open', function(items)
    SendNUIMessage({ action = 'open', items = items })
    SetNuiFocus(true, true)
end)
```

```lua
-- ROME VI, server.lua
RegisterNUICallback('buy', function(data, cb)
    local player = source
    local item = Items[data.item]                 -- the page is the player's word: check it
    if not item or not pay(player, item.price) then return cb({ ok = false }) end
    give(player, item)
    cb({ ok = true })
end)

local function open(player)
    SendNUIMessage(player, { action = 'open', items = Items })
    SetNuiFocus(player, true, true)
end

RegisterNUICallback('close', function(_, cb)
    SetNuiFocus(source, false, false)             -- always give the focus back
    cb('ok')
end)
```

The page's own files (`fetch('https://' + GetParentResourceName() + '/buy', ...)`,
`window.addEventListener('message', ...)`) stay as they are. A page hears messages only
after it has loaded: have it call a `ready` callback and send from there. The engine is
Servo, not Chromium: sound and video in a page do not play yet.
`examples/resources/[examples]/nui-demo` is a complete small resource.

### Entities

A script does not create an entity in "its" game and own it. The server owns the world's
entities and keeps them across players coming and going
([Persistence and shared world](HOSTING.md#persistence-and-shared-world)). What a native
creates in one player's game (`VI_CREATE_VEHICLE_ASYNC` through `InvokeNative`; GTA V's
`CREATE_VEHICLE` is not in GTA VI) exists in that game only: fine for something only that player should see, not a way to put a car in the
world for everyone. Keep in the server script who has what; hand a game only handles that
game gave you.

### Data

```lua
-- oxmysql
local rows = MySQL.query.await('SELECT * FROM users WHERE identifier = ?', { id })
-- ROME VI: the same call, built in. Remove '@oxmysql/lib/MySQL.lua' and the dependency.
```

`MySQL.Async.*`, `MySQL.Sync.*`, `MySQL.single`, `MySQL.prepare` and
`exports.oxmysql:...` become `MySQL.query`, `insert`, `scalar`, `update` or
`transaction`. The database is SQLite (`db/framework.sqlite`): `AUTO_INCREMENT`,
`ON DUPLICATE KEY`, `NOW()` and MySQL-only types need rewriting.

## What has no place yet

Say so in the port instead of working around it badly:

- **Every-frame work in the game**: reading a key the moment it is pressed, disabling a
  control each frame, drawing with natives each frame. A page covers drawing and focused
  input; a command covers triggers. Anything else stays in a legacy client script for
  now.
- **Key bindings** (`RegisterKeyMapping`).
- **Streamed assets**: maps, vehicles, clothes, loading screens.
- **Sound and video in a page.**
- **Another resource's files** (`@ox_lib/init.lua`): depend on the resource and use its
  exports.
- **Framework resources** (ESX, QBCore, ox_lib): port them first, or port your resource
  to not need them; their client halves are most of what they are.

## Compatibility mode while you port

A FiveM resource with client scripts does not start:

```text
manifest.lua line 4: `client_scripts` lists `client/main.lua`, but ROME VI resources have no client scripts: ...
```

`legacy_client_scripts 'yes'` in the manifest lets it start and runs those scripts in
players' games the FiveM way: natives by name, `Citizen.*`, `vector3`, client and server
events, and CfxLua syntax (`` `hash` ``, `+=`, `?.`) in every script of the resource
([what is there](HOSTING.md#legacy-client-scripts)). The server warns each time such a
resource starts. Use it to keep a resource running while you move it over one feature at
a time; the port is done when the line is gone. It does not make GTA V's natives exist in
GTA VI, and FiveM functions that are not game natives are missing.

## The manifest, by tool

```text
python tools/convert-fivem.py <resource or resources folder> [-o OUTPUT] [--dry-run]
```

It writes `manifest.lua` from `fxmanifest.lua` (wildcards expanded, names lowercased,
the page and its files, manifest exports, MySQL includes dropped), sets
`legacy_client_scripts 'yes'` if there are client scripts, and copies the files. It does
not read or change the scripts: that is this guide. See [tools/README.md](../tools/README.md).

## Checklist

1. Read the whole resource first: the manifest, every client script, every server
   script, the page. List what the client script does under the six headings above.
2. Write `manifest.lua` (or run the tool). Remove `@oxmysql/...` and other
   `@resource/file` lines; add `dependency` for resources whose exports you use.
3. Start it in compatibility mode if you want it running while you work.
4. Move decisions to the server. Every `RegisterNetEvent` the client used to call is a
   place a player could lie: check the player, the price, the distance there.
5. Replace each native call with `InvokeNative(player, ...)` / `AwaitNative(player, ...)`,
   after looking the native up in [natives/](natives/README.md): GTA VI's name, its
   parameters, whether it exists. Do not assume a GTA V native is there.
6. Move `SendNUIMessage`, `SetNuiFocus` and `RegisterNUICallback` to the server with the
   player as the first argument (`source` in a callback). Leave the page alone.
7. Replace client commands and key bindings with server commands or page callbacks.
8. Replace per-player client state (`local isOpen = false`) with a table by player on
   the server; clear it on `playerDropped`.
9. Rewrite CfxLua syntax as Lua 5.4 and MySQL calls as the built-in ones; check the SQL
   against SQLite.
10. Delete the client scripts, `client_scripts` and `legacy_client_scripts` from the
    manifest. The resource now starts without a warning.
11. Start it and read the console: it names the file and line of anything wrong. Test
    with a player in game; natives are GTA VI's and only the game proves a call.

### For an AI agent

- Port one resource at a time, and its dependencies first.
- Never invent a native. Look the name up under `natives/` (one file per namespace, each
  native with its hash, parameters and return type); if GTA VI has no such native, say
  so and leave that feature out rather than guessing. Only natives listed under a name
  run: a bare hash the reference does not name is refused.
- Never pass an entity handle from one player's game to another's.
- Keep the page's files as they are unless they use sound, video or another resource's
  files.
- When something falls under [What has no place yet](#what-has-no-place-yet), keep it in
  a legacy client script, keep `legacy_client_scripts 'yes'`, and report it; do not
  emulate a frame loop with `AwaitNative` in a tight `Wait(0)` loop.
- Finish with a report: what moved to the server, what was dropped and why, what stays
  legacy, what needs testing in game.
