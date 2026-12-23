---
title: Server scripts
description: How a resource's scripts run on the server: load order, require, the sandbox and its limits, print and settings.
audience: developers
order: 5
section: Scripting
---

# Server scripts

A server script is a file of [Pluto](pluto.md), a superset of Lua 5.5, that the manifest's
[`scripts`](ref:manifest/scripts) lists. Scripts end in `.pluto` or `.lua`; both are read the same
way. Every resource has its own state: two resources never see each other's variables. This page
says how the scripts run and what they have to work with.

## How a resource starts

When a resource starts, its scripts run one after the other, in the order `scripts` lists them.
The top of each script runs once. That is where a script registers its hooks, commands, page
callbacks and in-game functions, and starts timers and threads:

```lua
local greeting = 'Welcome'

local function greet(player)
    print($"{greeting}, {player.Name}")
end

Player.OnSpawned(greet)
```

Keep variables and helpers `local`. A global is seen by every script of the same resource, and
by nothing else.

A script's top level may wait ([`Thread.Wait`](ref:function/Thread.Wait),
[`promise:Await()`](ref:method/Promise:Await)). It goes on from the next server tick, and the
resource's next script starts at once, without waiting for it.

A resource that starts while players are on the server sees them from its first line.
[`Player.OnJoining`](ref:hook/Player.OnJoining) is for players who arrive later, so a script that
wants those already here loops over [`Player.All()`](ref:function/Player.All):

```lua
for _, player in ipairs(Player.All()) do
    print('Already here:', player.Name)
end
```

If a script fails while the resource starts, the resource does not start, and the console names
the file and the line:

```text
server.pluto line 3: attempt to index a nil value (local 'player')
```

What its scripts did before the failure is undone as at a stop: the vehicles, peds and objects it
made leave the world (but those its orphan mode keeps), its rules for fights, explosions and game
systems go, and the entity sets, map parts, scenery, phone screens, pages and spectators it held
are given back.

## Several files and require

[`require`](ref:global/require) runs another of the resource's scripts and gives what it returns.
`require('lib.util')` runs `lib/util.pluto`, or `lib/util.lua` when that is the one listed;
`require('lib/util.pluto')` names the file in full. A manifest that lists both does not start. Only
the scripts `scripts` lists can be required. Each runs once: the first time it is required, or in
its turn in `scripts` if nothing required it before. Later calls give what it returned without
running it again. A script that returns nothing gives `true`.

A resource of three files:

```lua
scripts { 'config.pluto', 'server.pluto' }
```

`config.pluto`:

```lua
return {
    greeting = 'Welcome',
    spawn = Vector3(-990.0, -2700.0, 20.0),
}
```

`server.pluto`:

```lua
local config = require('config')

Player.OnJoining(function(player)
    print(config.greeting, player.Name)
    player:Spawn(config.spawn)
end)
```

Here `server.pluto` requires `config.pluto`, which already ran in its turn, so `require` gives what
it returned and does not run it again. Had `server.pluto` come first, its `require` would have run
`config.pluto` then, and `config.pluto` would not run again in its turn. Either way, every listed
script runs once, so its hooks and commands are registered once.

## The sandbox

Every resource runs in a sandbox.

**The library.** A script has Lua's base functions (`print`, `pairs`, `ipairs`, `tostring`,
`tonumber`, `type`, `pcall`, `error`, `select`, `setmetatable` and the others), and `table`,
`string`, `math`, `utf8` and `coroutine`, with most of what Pluto adds to them ([Library
additions](pluto.md#library-additions)). From `os` it has only the clocks: `time`, `clock`, `date`,
`difftime`, `seconds`, `millis`, `micros`, `nanos` and `unixseconds`. There is no `io`, `debug`,
`package`, `load`, `loadfile`, `dofile`, `collectgarbage` or `string.dump`. A bare `coroutine.yield`
at a script's top level is an error: wait with `Thread.Wait`.

**Files.** A script reads only its own resource's files, and only those the manifest lists in
`files`, with [`Resource.LoadFile`](ref:function/Resource.LoadFile). It gives the text, or nil
for any other path, and never changes them. A resource writes its own files apart from them,
with [`Files`](ref:class/Files) ([Storage, files and the database](storage.md#files)).

```lua
local text = Resource.LoadFile('data/items.json')
local items = text and Json.Decode(text) or {}
print('Items:', #items)
```

**Network.** The only way out is [`Http`](ref:class/Http): requests from the server to the web.
See [HTTP](http.md).

**Memory.** A resource has 16 MiB. Past it, the code that asked for more fails with:

```text
it used more than 16 MiB of memory; keep less in tables
```

**Finalizers.** `__gc` is not available: a metatable may have the field, but it is never called. Free
what you hold when your code is done with it, or in
[`Resource.OnStopping`](ref:hook/Resource.OnStopping).

**Instructions.** A thread may run 100,000 instructions between two waits: the top level, a
handler, a command, a timer's call or a thread. A loop that never waits is stopped with:

```text
a script ran too long without returning (100,000 instructions); move long work into Thread.Create and Thread.Wait between steps
```

Library functions that do much in one call count too, by the length of the list or the text they
work on (`table.insert` at the front of a list, `table.sort`, `string.rep`). Lists and texts of an
ordinary size cost next to nothing.

A script stopped by the limit does not run its error handler (the second argument of `xpcall`); for
every other error it runs as always. The same holds in in-game functions.

Split long work into steps and wait between them:

```lua
Command.Register('count', function()
    local total = 0
    for i = 1, 1000000 do
        total = total + i
        if i % 5000 == 0 then
            Thread.Wait(0)
        end
    end
    print('Total:', total)
end)
```

**Threads and handlers.** A resource has at most 128 threads (threads it created, timers, and
handlers that are waiting) and 256 handlers of hooks, events and page callbacks.
[Threads and timers](threads-and-timers.md) has the rest.

## print

[`print`](ref:global/print) writes one line to the server's console, after the resource's name.
The values are joined with spaces, each written as `tostring` writes it: API objects and vectors
as they read (`Player 3 (Ana)`, `Vector3(1.0, 2.0, 3.0)`), and text, numbers, booleans and `nil`
as they are. A table of your own is `<table>` (unless it has `__tostring`), a function
`<function>`: use [`Json.Encode`](ref:function/Json.Encode) to see what a table holds. A line is
cut at 2048 bytes.

```lua
Player.OnSpawned(function(player)
    print(player, 'spawned at', player:GetPosition())
end)
```

On the console:

```text
12:01:15  script    welcome · Player 3 (Kai) spawned at Vector3(-990.0, -2700.0, 20.0)
```

In an [in-game function](in-game-functions.md), `print` goes to the log of the player's game,
not to the server.

## Settings

[`Server.GetSetting(name, default)`](ref:function/Server.GetSetting) reads a variable. The
owner writes it in `server.toml`, under `[variables]`, or changes it on the console with
[`set`](ref:command/set):

```toml
[variables]
welcome_greeting = "Hello"
welcome_bonus = 50
```

```lua
local greeting = Server.GetSetting('welcome_greeting', 'Welcome')
local bonus = Server.GetSetting('welcome_bonus', 0)

Player.OnSpawned(function(player)
    print(greeting, player.Name, 'bonus:', bonus)
end)
```

The result has the default's type: a number default gives a number, a boolean default a boolean
(`true`, `1`, `yes`, `on` and their opposites), a string or no default a string. When the
variable is not set, or does not read as that type, the result is the default.

It also reads the shared world's settings, as the server uses them: what `server.toml` set, or
the server's own default. [`sv_maxclients`](ref:command/sv_maxclients) gives the player slots
now:

```lua
Command.Register('slots', function()
    print(Player.Count(), 'of', Server.GetSetting('sv_maxclients', 32), 'slots are taken')
end)
```

Name your variables after the resource (`welcome_greeting`) to keep clear of the server's own
settings and of other resources. A variable's name is up to 64 letters, digits, `_`, `-`, `.`
and `:`, and its value one line of up to 1024 characters. A variable whose name contains `key`,
`secret`, `token`, `password` or `connection_string` is never shown on the console.

## Next

- [The language: Pluto](pluto.md): what it adds to Lua.
- [Threads and timers](threads-and-timers.md): waiting, repeating and promises.
- [Events](events.md) and [Commands](commands.md): what reaches your script.
- [Storage, files and the database](storage.md), [HTTP](http.md) and [Resources together](resources-together.md).
