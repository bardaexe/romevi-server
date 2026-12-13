---
title: Server scripts
description: The Lua environment a server script runs in: threads, timers, players, storage, exports, variables and limits.
audience: developers
order: 4
section: Scripting
---

# Server scripts

A server script is a Lua 5.4 file named in the manifest's `server_scripts`. Each resource
gets its own Lua state: two resources never see each other's variables. This page covers
what a script has to work with.

## Shape of a script

The top of a script runs once, when the resource starts. That is where you register event
handlers, commands, page callbacks and in-game functions, and start threads:

```lua
local Config = { greeting = 'Welcome' }

local function greet(player)
    print(('%s, %s'):format(Config.greeting, GetPlayerName(player)))
end

AddEventHandler('romevi:playerSpawned', function()
    greet(source)
end)
```

Keep helpers `local`. A global is visible to every script of the same resource, and to
nothing else.

## Threads and timers

| Function | What it does |
| --- | --- |
| [`CreateThread(fn)`](ref:function/CreateThread) | Runs `fn` as a thread, from the next tick. Also `Citizen.CreateThread` |
| [`Wait(ms)`](ref:function/Wait) | Inside a thread: pauses it. `Wait(0)` is the next tick |
| [`SetTimeout(ms, fn)`](ref:function/SetTimeout) | Runs `fn` once, `ms` milliseconds from now |
| [`GetGameTimer()`](ref:function/GetGameTimer) | Milliseconds since the server started |

```lua
-- Every 30 seconds, tell the console how many are on.
CreateThread(function()
    while true do
        Wait(30000)
        print(('%d players online'):format(#GetPlayers()))
    end
end)
```

Only a thread can wait. `Wait` at a script's top level fails with
`a script called Wait outside CreateThread; only threads can wait`; in an event handler with
`event handlers must schedule Wait in CreateThread`; in a page callback with
`NUI callbacks must schedule Wait in CreateThread (and may answer from there)`. Start a
thread inside the handler and wait there.

`Wait` takes whole milliseconds. `Wait(1.5 * 1000)` is a float in Lua 5.4 and is refused with
`Wait requires nonnegative integer milliseconds`; write `Wait(1500)`, or
`Wait(math.floor(x))` for a computed delay.

## Limits

The server runs every resource in a sandbox. These hold for each resource:

- **16 MiB of memory.** Past it: `it used more than 16 MiB of memory; keep less in Lua tables`.
- **100,000 Lua instructions per run** of the top level, a handler or a thread between two
  `Wait`s. Past it the run is stopped with
  `a script ran too long without returning (100,000 Lua instructions); move long work into CreateThread and Wait between steps`.
  Split long work into a thread that waits between steps.
- **The standard library** has `table`, `string`, `math`, `utf8` and `coroutine`, and from
  `os` only `time`, `clock`, `date` and `difftime`. There is no `io`, `debug`, `package`,
  `require`, `load`, `loadfile`, `dofile`, `collectgarbage` or `string.dump`. A script reads
  files only through `LoadResourceFile` and has no network access.
- **`print`** writes one line to the console, at most 2048 characters.

## Players

A player is a number: their server id, the same `source` events give you.

| Function | What it gives |
| --- | --- |
| [`GetPlayers()`](ref:function/GetPlayers) | Every player's id |
| [`GetPlayerName(player)`](ref:function/GetPlayerName) | Their name |
| [`GetPlayerIdentifiers(player)`](ref:function/GetPlayerIdentifiers) | `romevi:<profile>` and `account:<portal account id>` |
| [`GetEntityCoords(player)`](ref:function/GetEntityCoords) | Where they are, as a `vector3`; the server tracks it, no native needed |
| [`IsPlayerDead(player)`](ref:function/IsPlayerDead) | Whether they are dead |
| [`GetPlayerHealth(player)`](ref:function/GetPlayerHealth) | The health the server keeps for them |
| [`IsPlayerAdmin(player)`](ref:function/IsPlayerAdmin) | Whether they are in `group.admin` |
| [`GetPlayerPed(player)`](ref:function/GetPlayerPed) | The player's id again: on the server a player's ped is the player |
| [`DropPlayer(player, reason)`](ref:function/DropPlayer) | Removes them from the server |

The account id is the stable way to recognise a player across visits: use it as the key in
your saved data.

```lua
local function accountOf(player)
    for _, id in ipairs(GetPlayerIdentifiers(player)) do
        if id:sub(1, 8) == 'account:' then
            return id:sub(9)
        end
    end
end
```

## Saving data

Resources save into `db/framework.sqlite`, an SQLite database. There are two ways.

**Key-value pairs**, one table per resource:

```lua
SetResourceKvp('motd', 'Double money this weekend')
local motd = GetResourceKvp('motd')   -- nil if never set
```

[`SetResourceKvp`](ref:function/SetResourceKvp) and [`GetResourceKvp`](ref:function/GetResourceKvp)
take and give strings. Store tables with `json.encode` and `json.decode`. The int, float and
delete variants of FiveM's KVP family are not there.

**SQL**, with oxmysql's names built in:

```lua
MySQL.query.await([[
    CREATE TABLE IF NOT EXISTS shop_balances (
        account TEXT PRIMARY KEY,
        balance INTEGER NOT NULL DEFAULT 0
    )
]])

local function balanceOf(account)
    return MySQL.scalar.await('SELECT balance FROM shop_balances WHERE account = ?', { account }) or 0
end

local function addMoney(account, amount)
    MySQL.update.await([[
        INSERT INTO shop_balances (account, balance) VALUES (?, ?)
        ON CONFLICT(account) DO UPDATE SET balance = balance + excluded.balance
    ]], { account, amount })
end
```

| Function | Gives |
| --- | --- |
| [`MySQL.query`](ref:function/MySQL.query) | The rows, as a list of tables |
| [`MySQL.scalar`](ref:function/MySQL.scalar) | The first column of the first row |
| [`MySQL.insert`](ref:function/MySQL.insert) | The new row's id |
| [`MySQL.update`](ref:function/MySQL.update) | How many rows changed |
| [`MySQL.transaction`](ref:function/MySQL.transaction) | `true` once every statement ran: `{ { query = '...', values = { ... } }, ... }` |

Each also has `.await`, and takes an optional callback after the parameters, as oxmysql
does. Either way the call finishes before it returns. Things to know:

- It is **SQLite**, not MySQL. `AUTO_INCREMENT`, `ON DUPLICATE KEY UPDATE`, `NOW()` and
  MySQL-only types need rewriting (`INTEGER PRIMARY KEY`, `ON CONFLICT ... DO UPDATE`,
  `CURRENT_TIMESTAMP`).
- Parameters are positional `?` with a list of values.
- Limits: a statement up to 64 KiB, 100 ms per query, 4096 rows per result, 64 statements per
  transaction. Blobs are not supported. `ATTACH`, `PRAGMA` and extensions are refused.
- Every resource shares the one database file, so prefix your table names with your
  resource's name.

## Reading the resource's own files

```lua
local items = json.decode(LoadResourceFile(GetCurrentResourceName(), 'data/items.json'))
```

[`LoadResourceFile`](ref:function/LoadResourceFile) reads a file listed in the manifest's
`files`, from this resource only. It gives `nil` for anything else. There is no way to write
files.

## Exports

A resource offers functions to other resources with `exports`:

```lua
-- In the resource `money`:
exports('getBalance', function(player)
    return balanceOf(accountOf(player))
end)
```

```lua
-- In another resource, which lists `dependency 'money'`:
local balance = exports.money:getBalance(player)
```

`exports['money']:getBalance(player)` works too. The manifest's `exports { }` lists of FiveM
are not read: register each export from the script.

## Server variables

[`GetConvar(name, default)`](ref:function/GetConvar) and
[`GetConvarInt(name, default)`](ref:function/GetConvarInt) read the `set name "value"` lines of
`server.cfg` and the console:

```cfg
set shops_tax 0.08
```

```lua
local TAX = tonumber(GetConvar('shops_tax', '0.05'))
```

Prefix your variables with the resource's name to keep clear of the server's own settings.

## Other helpers

| Name | What it does |
| --- | --- |
| `vector2`, `vector3`, `vector4` (and `vec2`, `vec3`, `vec4`, `vec`, `quat`, `norm`) | Vectors with `+ - * /`, `==`, `.x .y .z .w`, `.xy`, `.xyz`, and `#v` for the length: `#(a - b)` is a distance |
| `json.encode`, `json.decode` | JSON |
| [`GetHashKey(name)`](ref:function/GetHashKey) | The game's 32-bit hash of a name: weapons, relationship groups, controls |
| [`GetModelKey(name)`](ref:function/GetModelKey) | The game's 64-bit key of a vehicle, ped or object model: what model natives and `GetEntityModel` use |
| [`GetCurrentResourceName()`](ref:function/GetCurrentResourceName) | This resource's name |

## Next

- [Events](events.md): what the server tells your script, and how resources talk.
- [Commands](commands.md).
