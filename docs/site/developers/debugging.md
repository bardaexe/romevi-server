---
title: Debugging
description: Where errors show up, how to see more on the console, the player's framework.log, and the common mistakes.
audience: developers
order: 20
section: Going further
---

# Debugging

Everything a resource does runs on the server, so the server's console is where you look
first. Things that ran in a player's game (in-game functions, pages, legacy client scripts) also
leave a trace in that player's `framework.log`.

## The console

The console prints each line with the time, a topic and the message:

```text
12:04:31  resource  shops started
12:04:40  script    shops · loaded 42 items
12:05:02  script    error: shops/playerJoining: server.lua line 88: attempt to compare nil with number
```

- `print` in a script writes a `script` line, `<resource> · <text>`.
- An error in a handler names the resource and the event (`shops/playerJoining`), then the
  file and the line as an error at start does: `server.lua line 88: ...` (at start, on a
  `resource` line). A thread's error names `thread`, a page's callback `nui callback <name>`.
- A resource that cannot start says why and the others start anyway. `resources` on the
  console lists every resource with its state or its reason.

## Seeing more

`verbosity` sets how much the console shows: `error`, `warn`, `info` (the default), `debug`,
`trace`. Give it one topic to see more of that only:

```text
romevi › verbosity debug resource
romevi › verbosity trace event
romevi › verbosity default event
```

| Topic | Shows |
| --- | --- |
| `script` | Your prints and script errors |
| `resource` | Resources loading, starting and stopping |
| `event` | At `trace`: every event resources handle |
| `command` | Commands run, and refused ones |
| `player` | Players joining and leaving |
| `hook` | At `debug`: the event handlers, net events and commands resources register |

`set verbosity debug` in `server.cfg` sets the level at start.

## A fast loop

1. Edit the file.
2. `ensure <resource>` on the console. It restarts the resource; players stay on.
3. Read the console.

`refresh` restarts every running resource, not just yours: use `ensure` for one.

## Looking at state

There is no debugger. Print what you need, as JSON for tables:

```lua
RegisterCommand('shops-dump', function(player)
    print(json.encode(Carts))
end, true)
```

Console commands that help:

| Command | What it shows |
| --- | --- |
| `players` | Who is on, with their ids |
| `status` | Players, resources, what syncs cost |
| `set` | Every setting and variable (secrets hidden) |
| `test_ace <principal> <object>` | Whether a permission is allowed, and why |

## In a player's game

Each game writes `framework.log`, in the game build's folder under `framework\home\`. In it:

- in-game functions' `print` output and errors;
- page script errors, and sites a page was refused (`a page may not reach https://...`);
- legacy client scripts' prints and errors;
- natives refused for a bad argument, naming the native, the parameter and the resource.

An in-game function's failure is also printed on the server console with your file and line,
so you rarely need the player's log for that.

With **Developer mode** on in the launcher, a build's ⋮ menu has **Run in console**, which shows
the game's output in a window as it runs. See [Developer mode](../players/developer-mode.md).

## Common mistakes

| You see | The cause |
| --- | --- |
| `a script called Wait outside CreateThread; only threads can wait` | `Wait` or `AwaitNative` outside a thread. Wrap it in `CreateThread(function() ... end)` |
| `event handlers must schedule Wait in CreateThread` | The same, inside an event handler |
| `Wait requires nonnegative integer milliseconds` | `Wait(1.5)` or `Wait(x / 2)`: pass a whole number |
| `a script ran too long without returning (100,000 Lua instructions)...` | A long loop without `Wait`. Split it in a thread |
| `it used more than 16 MiB of memory; keep less in Lua tables` | A table that only grows. Clear per-player data on `playerDropped` |
| The player never appears | No resource calls `SpawnPlayer` on `playerJoining` |
| `spawn ordered` shows, `spawned` never does | The game has not reported free roam: the spawn waits for it. A warning `was not spawned` names any other reason |
| A native fails with a type error | Look the native up: GTA VI's arguments differ from GTA V's |
| An in-game function is refused at start, naming a variable | It used a local of the server script. Pass the value to `run` |
| The page shows nothing from the server | The page had not loaded yet. Have it call a `ready` callback first |
| Players cannot type commands | ROME VI has no chat of its own. Add a chat resource |
| `Command unavailable or not permitted.` | The player lacks `command.<name>` for a restricted command |
| A heading is off by a lot | `SpawnPlayer` takes radians; `SetEntityHeading` on vehicles takes degrees |
