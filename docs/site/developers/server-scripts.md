---
title: Server scripts
description: The Lua environment a server script runs in: threads, timers, promises, players, storage, HTTP, exports, variables and limits.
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

## Promises

A promise is a value that comes later, as in FiveM's Lua: `promise.new()` makes one,
`p:resolve(value)` or `p:reject(err)` settles it once, and
[`Citizen.Await(p)`](ref:function/Citizen.Await) waits for it in a thread:

```lua
local ready = promise.new()

AddEventHandler('onResourceStart', function(name)
    if name == 'database' then ready:resolve(GetGameTimer()) end
end)

CreateThread(function()
    local at = Citizen.Await(ready)   -- waits here; a rejected promise raises its error
    print(('the database started at %d ms'):format(at))
end)
```

| Function | What it does |
| --- | --- |
| [`promise.new()`](ref:function/promise.new) | A pending promise |
| [`p:resolve(value)`](ref:function/Promise:resolve), [`p:reject(err)`](ref:function/Promise:reject) | Settle it; only the first call counts |
| [`p:next(onResolved, onRejected)`](ref:function/Promise:next) | Call one of them when it settles; a new promise of what that returns |
| [`promise.all(list)`](ref:function/promise.all) | A promise of every value, in order |
| [`promise.first(list)`](ref:function/promise.first) | Settles as the first of them does |
| [`promise.map(list, fn)`](ref:function/promise.map) | `fn` on each item in turn, waiting for each |
| [`Citizen.Await(p)`](ref:function/Citizen.Await) | Inside a thread: waits, and returns the value or raises the error |

Callbacks given to `p:next` run at once when the promise settles, as on FiveM. `p.state` is 0
while pending, 3 resolved and 4 rejected; `p.value` holds the value or the error. As FiveM's,
`promise.all` waits for every promise even when one fails, then rejects with the list.

`Citizen.Await` waits, so only a thread may call it: at a script's top level, in an event
handler or in a callback it fails with
`Citizen.Await waits for the promise, so it runs only in a thread: ...`, even for a promise that
has settled. Start a thread and await there.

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
  files only through `LoadResourceFile`, and reaches the network only through
  [HTTP requests](#http-requests).
- **`print`** writes one line to the console, at most 2048 characters.

## Players

A player is a number: their server id, the same `source` events give you.

| Function | What it gives |
| --- | --- |
| [`GetPlayers()`](ref:function/GetPlayers) | Every player's id |
| [`GetPlayerName(player)`](ref:function/GetPlayerName) | Their name |
| [`GetPlayerIdentifiers(player)`](ref:function/GetPlayerIdentifiers) | `account:<portal account id>`, then `romevi:<profile>` |
| [`GetPlayerIdentifier(player, index)`](ref:function/GetPlayerIdentifier) | One of them, from 0: `GetPlayerIdentifier(player, 0)` is the account |
| [`GetNumPlayerIdentifiers(player)`](ref:function/GetNumPlayerIdentifiers) | How many there are |
| [`GetEntityCoords(player)`](ref:function/GetEntityCoords) | Where they are, as a `vector3`; the server tracks it, no native needed |
| [`IsPlayerDead(player)`](ref:function/IsPlayerDead) | Whether they are dead |
| [`GetPlayerHealth(player)`](ref:function/GetPlayerHealth) | The health the server keeps for them |
| [`IsPlayerAdmin(player)`](ref:function/IsPlayerAdmin) | Whether they are in `group.admin` |
| [`GetPlayerPed(player)`](ref:function/GetPlayerPed) | The player's id again: on the server a player's ped is the player. Its reference lists the ped functions that take it |
| [`DropPlayer(player, reason)`](ref:function/DropPlayer) | Removes them from the server |

The account id is the stable way to recognise a player across visits: use it as the key in
your saved data. It is always the first identifier:

```lua
local function accountOf(player)
    return GetPlayerIdentifier(player, 0)   -- 'account:3f2a-77', or nil when they are gone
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

## HTTP requests

[`PerformHttpRequest`](ref:function/PerformHttpRequest) calls a web service, FiveM's way: a
Discord webhook, your own site's API.

```lua
local WEBHOOK = GetConvar('logs_webhook', '')

PerformHttpRequest(WEBHOOK, function(status, body, headers, errorData)
    if status < 200 or status >= 300 then
        print(('webhook failed: %d %s'):format(status, errorData or ''))
    end
end, 'POST', json.encode({ content = 'Server started' }), { ['Content-Type'] = 'application/json' })
```

`PerformHttpRequest(url, callback, method, data, headers, options)`: `method` is `GET` if left
out, `data` a string (`json.encode` a table first), `headers` a table, and
`options` `{ followLocation = false }` to get a redirect instead of following it. The callback
runs later, in a server tick, and gets:

| What happened | `status` | `body` | `headers` | `errorData` |
| --- | --- | --- | --- | --- |
| An answer under 400 | Its status | The body, a string | Its headers | nil |
| An answer of 400 or more | Its status | nil | Its headers | `HTTP 404: <body>` |
| No answer: no such host, refused, timed out, too large, too many redirects | 0 | nil | `{}` | Why |

Header names come lower case, and `headers['Content-Type']` finds `content-type`. A header
sent twice is a list.

In a thread, [`PerformHttpRequestAwait`](ref:function/PerformHttpRequestAwait) returns the same
four values instead:

```lua
RegisterCommand('weather', function(player)
    CreateThread(function()
        local status, body = PerformHttpRequestAwait('https://api.example.com/weather')
        if status == 200 then print(json.decode(body).summary) end
    end)
end, false)
```

Limits, for each resource:

- `http://` and `https://` only; any address.
- **30 seconds** a request, from sending to the answer's last byte, redirects included.
- **16 MiB** an answer.
- **5 redirects** followed.
- **32 requests out at once.** More wait their turn, up to 256; past that,
  `PerformHttpRequest` fails with `too many HTTP requests at once`.
- A request still out when the resource stops is forgotten: its callback never runs.

Failures are logged at debug level (`verbosity debug script`), naming the method and host, never
the path or query, where tokens live. See [Security](security.md#outgoing-http-from-server-scripts).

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
