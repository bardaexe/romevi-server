---
title: Debugging
description: Where errors show up and how to read them, the messages the API gives for common mistakes, how to see more on the console, and the player's framework.log.
audience: developers
order: 27
section: Going further
---

# Debugging

Everything a resource does runs on the server, so the server's console is where you look first.
What ran in a player's game (in-game functions, pages) also leaves a trace in that player's
`framework.log`.

## The console

The console prints each line with the time, a topic and the message:

```text
12:04:31  resource  shops started
12:04:40  script    shops · loaded 42 items
12:05:02  script    error: shops/Player.OnDied: server.lua line 31: attempt to index a nil value (local 'killer')
```

- [`print`](ref:global/print) in a script writes a `script` line: `<resource> · <text>`. An object
  reads well in a log: `Player 3 (Ana)`, `Vehicle 1048590`, `Bucket 3`. Print a table as JSON
  with [`Json.Encode`](ref:function/Json.Encode).
- Colour codes in what you print (`\27[31m` turns the text red) show in a terminal that shows
  colours. In the server panel, over RCON, in the log's files and when the server's output goes
  to a file they are left out. Every other control character (a code that moves the cursor,
  clears the screen or sets the window's title, the bell, a backspace) is written out as text,
  such as `\x1b[2J`, and a carriage return is left out, so no line can change the terminal.
- Errors start with `error:`, warnings with `warning:`.
- A resource that cannot start says why, and the others start anyway.
  [`resources`](ref:command/resources) on the console lists every resource with its state, or why
  it failed.

## Reading an error

An error names where it happened, then the file and the line, then what went wrong:

```text
shops/Player.OnDied: server.lua line 31: attempt to index a nil value (local 'killer')
```

| Part | Meaning |
| --- | --- |
| `shops/` | The resource. |
| `Player.OnDied` | Where it ran: the hook whose handler failed before it first waited. A timer's function says `Timer`; any thread that fails after it has waited says `thread`; a promise nobody handled says `unhandled rejection`. An error while the resource starts has no such part. |
| `server.lua line 31` | The file of the resource, and the line. |
| The rest | The language's message, or the API's. |

A failing hook handler is logged with the resource, the hook and the traceback (the calls that
led there), and the other handlers of that hook still run. A file that is not valid Pluto
says `server.lua line 1: this is not valid Pluto: ...`, and the resource does not start.

**Warnings.** Pluto warns about lines that compile and are probably wrong. A warning is printed once,
when the script is loaded, with the file and the line; the resource starts all the same:

```text
warning: server.lua:12: too many arguments [excessive-arguments]
warning: server.lua:3: 'class' is a non-portable name [non-portable-name]; rename it, or put compatible_mode = true in the manifest
```

The word in brackets is the kind of warning. A comment on the line before,
`-- @pluto_warnings: disable-next`, silences one line. `-- @pluto_warnings: enable-var-shadow,
enable-unused` asks for two kinds that are off: a local that hides another, and a local nobody
uses. A script's own `warn('...')` prints the same way. The line that says the resource started
counts them: `shop started · 2 scripts · 1 warning`.

**The API's mistakes are errors that say what to write.** A wrong argument names the function,
the argument and what it takes:

```text
player:SetHealth: argument 1 (health) must be a number, not a string
```

**Nothing there is not an error.** A player who left or an entity that was deleted gives nil from
lookups and `Get...`, false from `Is...`, and `false, 'gone'` from anything that would change it.
When the world says no, a method returns `false` and a reason, one word such as `'dead'` or
`'not-spawned'`. Check the second value when a call seems to do nothing:

```lua
Command.Register('heal', function(player)
    if not player then return end
    local ok, reason = player:SetHealth(200)
    if not ok then
        print('could not heal', player.Name, reason)
    end
end)
```

**Awaited work fails by raising.** [`promise:Await()`](ref:method/Promise:Await) raises the
rejection, and `task:Await()` raises when the in-game function failed in the game. Catch either
with `pcall` where a failure is expected.

**Unhandled rejections.** A promise that is rejected with nothing to handle it by the end of the
tick (no `Then`, no `Await`, no promise built on it) is logged as the resource's error, with the
traceback of where it was rejected:

```text
shops/unhandled rejection: the price list is empty
```

**Quiet ends.** When the player a thread waits on leaves, or the resource is stopping, the waiting
thread simply ends: nothing the script could do next would matter. That is one line at `debug`
(`a waiting thread ended: ...`), not an error.

## Messages for common mistakes

| You see | The cause |
| --- | --- |
| `Player.Spawn: call it on a player, with a colon: player:Spawn(...)` | A method called with a dot. Methods take a colon on an object: `player:Spawn(position)`. |
| `Player.Get: call it on Player, with a dot: Player.Get(...)` | A class function called with a colon. |
| `Player.OnDied: call it with a dot: Player.OnDied(function(...) end)` | A hook registered with a colon. |
| `Player has no 'name'. Did you mean 'Name'?` | Objects are closed: a name the class does not have is an error. Properties and methods are `PascalCase`. Keep your own data in your own table: `money[player] = 500`. |
| `Player.Name cannot be changed: properties are read-only` | An assignment to a property. |
| `attempt to call a nil value (global 'spawnCar')` | A name that does not exist: a typo, or a `local function` called above the line that defines it. |
| `Native.Ped has no SET_PED_ARMOR. Did you mean SET_PED_ARMOUR?` | A native's name is exact: the one name in its domain. |
| `GET_ENTITY_COORDS is in Native.Entity` | The native is in another domain. |
| `natives run in a player's game: use player.Native.Ped.NAME(...), or call it inside an in-game function` | `Native.<Domain>` on the server. See [Natives](natives.md). |
| `Vehicle.Create: the server or this resource is at its entity limit` | Too many entities: delete some, or ask the owner for a higher `resource_entity_limit`. |
| `Vehicle.Create: the place is off the map, or the model or a number is not one` | A wrong position, model or number. |
| `Json.Encode: a Player is not JSON; send what you need of it, such as its id` | Objects stay on the server: send `player.Id` or `player.Name`. |
| `Thread.Wait waits, so it runs only in a thread: a handler, a command, a timer, Thread.Create or the top level of a script` | A wait where nothing can wait, such as inside a `promise:Then` function. |
| `Thread.Wait: the resource is stopping, so Resource.OnStopping handlers cannot wait` | `Resource.OnStopping` handlers cannot wait. |
| `a script ran too long without returning (100,000 instructions); move long work into Thread.Create and Thread.Wait between steps` | A loop that does not wait. A thread may run 100,000 instructions between two waits. |
| `it used more than 16 MiB of memory; keep less in tables` | A table that only grows. Clear per-player data in `Player.OnLeft`. |
| `Player.OnDied: a resource has at most 256 handlers; remove some with handler:Remove()` | Handlers registered again and again, such as inside another handler. |
| `manifest.toml:1: unknown key 'scirpts' (did you mean 'scripts'?)` | The manifest has only sixteen keys (see [The manifest](manifest.md)); any other stops the resource from starting. |
| `<folder> has no manifest.toml; every resource needs one, listing its scripts (scripts = ["server.lua"])` | A resource folder without a manifest. |
| `` in `scripts`, `server.pluto` ends in .pluto, which is not read: rename the file to `server.lua`, and its name here `` | Scripts and maps are `.lua` files. Pluto is the language in them. |
| `... 'new' is a keyword of Pluto: rename it, or put compatible_mode = true in the manifest to write this resource as plain Lua` | The line uses one of Pluto's keywords as a name. See [Keywords and compatible mode](pluto.md#keywords-and-compatible-mode). |
| `... this resource is in compatible mode (its manifest), where 'class' is a plain name: write pluto_class, or remove compatible_mode` | The line uses Pluto's own syntax in a resource whose manifest says `compatible_mode = true`. |
| `attempt to call a nil value (method 'insert'); ROME VI's tables have no methods: write table.insert(t, ...)` | `t:insert(x)` on a plain table, as Pluto's own documentation writes it. |
| `... has no value at 2, but one at 3: a list has no gaps` | A list given to the API has a nil inside. Leave the entry out, so that the list has no empty place. |
| An in-game function is refused at start, naming a variable | It used a local variable of the server script. Pass the value as an argument of `fn:Run`. See [In-game functions](in-game-functions.md). |
| The player never appears | No resource calls `player:Spawn` in `Player.OnJoining`. |
| A hook that asks never refuses | The handler waited before it returned `false`: a handler that waits first has allowed. At `debug`, the log says `Vehicle.OnEntering: a handler waited before it answered, so it allowed`. |
| The page shows nothing from the server | Its code never listens: it needs `Nui.onMessage` (or a `message` listener on `window`). Messages sent before it listens wait for it. See [Pages](pages.md). |
| Players cannot type commands | ROME VI has no chat of its own. Add a chat resource, which hears replies with `Command.OnReply`. |

## Seeing more

[`verbosity`](ref:command/verbosity) sets how much the console shows: `error`, `warn`, `info`
(the default), `debug`, `trace`. Give it one topic to see more of that only:

```text
romevi › verbosity debug resource
romevi › verbosity trace event
romevi › verbosity default event
```

| Topic | Shows |
| --- | --- |
| `script` | Your prints and your scripts' errors. |
| `resource` | Resources loading, starting and stopping. |
| `hook` | At `debug`: the hooks and commands resources register. |
| `event` | At `trace`: every event resources handle. |
| `command` | Commands run, and those refused. |
| `player` | Players joining and leaving. |

`verbosity = "debug"` under `[server]` in `server.toml` sets the level at start.

## A fast loop

1. Edit the file.
2. [`ensure <resource>`](ref:command/ensure) on the console. It starts the resource, or restarts
   it from its files if it runs; [`restart <resource>`](ref:command/restart) does the same for a
   running one. Players stay on.
3. Read the console.

An AI assistant can run this loop itself on a development server: see
[Driving a dev server from an AI assistant](ai-dev-server.md).

[`refresh`](ref:command/refresh) restarts every running resource, not just yours: use `ensure`
for one. A restarted resource does not hear `Player.OnJoining` for the players already on; loop
over `Player.All()` at the top level to deal with them.

## What is slow

[`profiler`](ref:command/profiler) on the console shows what each resource costs, and
`profiler start` records which of its functions run, how often and how long. See
[The profiler](profiler.md).

## Looking at state

There is no debugger. Print what you need, as JSON for tables, from a restricted command:

```lua
local carts = {}

Command.Register('carts', function()
    print(Json.Encode(carts))
end, { restricted = true })
```

Console commands that help:

| Command | What it shows |
| --- | --- |
| [`players`](ref:command/players) | Who is on, with their ids |
| [`status`](ref:command/status) | Players, resources, what synchronisation costs |
| [`set`](ref:command/set) | Every setting and variable (secrets hidden) |
| [`test_ace <principal> <object>`](ref:command/test_ace) | Whether a permission is allowed, and why |

## In a player's game

Each game writes `framework.log`, in the game build's folder under `framework\home\`. In it:

- in-game functions' `print` output and errors;
- pages' errors and warnings (`console.error`, `console.warn`, and errors no script caught), with the
  resource, the file and the line, and sites a page was refused. See
  [A page's console](#a-pages-console);
- natives refused for a bad argument, naming the native, the parameter and the resource, and
  natives that were not made because the game does not have the entity they name;
- each native your server script ran in that game (`player.Native...` and
  `player.Native.Await...`): `the server ran NAME(arguments) for your-resource -> [results]`, or
  why it was refused. At most a few hundred lines a minute; past that, one line says how many were
  left out;
- for each ped or vehicle your resources made, and each other player's stand-in: when the game
  starts making it, when its model has not loaded after about five seconds, when it could not be
  made and why, and when it is there. One line each, once per entity. A shared ped with none of
  these lines never reached that player's game: check that it is near the player and in the
  player's bucket;
- why the game ended, when a native failed in the game: the resource, the native with every
  argument it was given, the fault, and whether the game's native lock was still held. A native
  that fails ends the game, because it may hold that lock and the game would freeze. The launcher
  shows the player a short version, and the server's console shows the player's game ending itself
  with the resource and the native;
- at the start, `the game's native lock is checked`: one line that says the framework can read
  the lock in this game build. A line that says it `does not read as expected` is worth
  reporting;
- for each vehicle another game drives: how it is followed (`vehicle copy 7: pushed by velocity`,
  `flown on three axes`, `pushed by velocity, as a boat`), a line each time it is put in place at
  once and why (`far off` or `under the road`), and every five seconds how far off it was on
  average and at most, how often it was put in place, how often its brake lights came on, and its
  driver's steering, throttle, brake and handbrake. When its lights, indicators, siren, horn or
  doors change: `vehicle copy 7 shows: lights, left indicator; doors 0 open`; and in the driver's
  game, `vehicle 7 driven here shows: ...`. When its driver's controls start or stop being written
  to it: `vehicle copy 7: driver's controls written to its control component`, or `not written` when
  this game build does not have the functions they are written with. To compare
  with putting every copy in place each frame, start the game with the environment variable
  `ROMEVI_VEHICLE_PLACEMENT=1`; the lines then say `put in place each frame`;
- a `census:` line a minute while in the world: how many pedestrians and cars the game has, as
  read from its memory for the shared streets, and `census check:` lines comparing that reading
  with what the game's natives say. A line that says `DISAGREE`, `MISSES` or `not trusted` is
  worth reporting.
- when a page feels slow, start the game with the environment variable `ROMEVI_NUI_STATS=1`
  (on Windows: `setx ROMEVI_NUI_STATS 1` in a terminal, then start the launcher again; `setx
  ROMEVI_NUI_STATS 0` turns it off). Every five seconds a `page: pictures:` line says how many pictures a second the pages made,
  where each one's time went, the longest turn of the page program's loop and how long input
  took to show, and a `pages (NUI) numbers:` line says how often the game read input and
  presented frames, how long putting each picture into a frame took, how long the pages'
  callbacks took to reach the server and to be answered, and how much processor time the page
  program used of what it may use. A callback that takes long to be answered on a server on
  the same PC is usually its handler's own work.

### A page's console

What a page writes with `console.error` and `console.warn`, and every error its scripts do not catch,
is a line in the player's `framework.log`:

```text
page: shop/ui/app.js:12 warning: no items to show
page: shop/ui/app.js:40 error: ReferenceError: total is not defined
```

To see `console.log`, `console.info` and `console.debug` too, start your own game with the environment
variable `ROMEVI_NUI_CONSOLE=1` (on Windows: `setx ROMEVI_NUI_CONSOLE 1` in a terminal, then start the
launcher again; `setx ROMEVI_NUI_CONSOLE 0` turns it off). Those lines say `says`:

```text
page: shop/ui/app.js:8 says: opened with 14 items
```

It is a switch of the PC it is set on: a server or a resource can neither turn it on nor see it, and
the lines stay in that PC's log. The same holds for pages drawn into the world and for apps on the
phone.

**There are no browser developer tools for pages in the game.** To work on a page's look, open its HTML
file in a browser on your PC: `Nui` is not there, so guard the calls with `if (window.Nui)` and feed the
page test data.

An in-game function's failure is also printed on the server console with your file and line, and
rejects its task, so you rarely need the player's log for that.

With **Developer mode** on in the launcher, a build's menu has **Run in console**, which shows
the game's output in a window as it runs. See [Developer mode](../players/developer-mode.md).
