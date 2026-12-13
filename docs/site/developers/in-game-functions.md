---
title: In-game functions
description: Lua the server script writes and runs in a player's game, frame by frame, with tasks, messages and reports.
audience: developers
order: 7
section: In players' games
---

# In-game functions

Some things must happen in the player's game, every frame: a HUD that follows the player's
health, a key that opens a menu, a control that stays disabled. On FiveM a client script does
them. On ROME VI the **server script writes the function**, and the server runs it in a
player's game when it decides to.

## A first one

```lua
-- server.lua
local ShowHealth = InGameFunction(function(every)
    local last
    while true do
        local health = GET_ENTITY_HEALTH(PLAYER_PED_ID())
        if health ~= last then
            last = health
            SendNUIMessage({ action = 'health', value = health })
        end
        Wait(every)
    end
end)

AddEventHandler('romevi:playerSpawned', function()
    ShowHealth:run(source, 250)
end)
```

- [`InGameFunction(fn)`](ref:function/InGameFunction) defines the function and returns its
  handle. Call it at the top of a server script, while the resource loads.
- `ShowHealth:run(player, ...)` runs it in that player's game, with those arguments, as a
  thread there. It returns a **task**.
- Inside, the function has the game's natives by name (`GET_ENTITY_HEALTH`,
  `PLAYER_PED_ID`), `Wait`, and the resource's own page in that game (`SendNUIMessage` with no
  player: it is that player's page).

The function's text is sent to the game and compiled there. It never runs on the server.
Every game gets the definitions before any run of them: at join, and again when the resource
restarts (`restart`, `refresh`) with players in. A game that still answers that it lacks a
function gets the definitions again and the run with them, once; the console says so with a
warning. A run whose arguments are over 16 KiB of JSON is not sent again: it fails.

## Tasks: like a promise

A task always ends: with what the function returned, or failed. You can wait for it, or be
called when it ends.

```lua
local Ask = InGameFunction(function()
    return GET_ENTITY_COORDS(PLAYER_PED_ID(), true)
end)

-- Called when it ends.
Ask:run(player):onDone(function(ok, result)
    if ok then
        print(('%s is at %.1f %.1f %.1f'):format(GetPlayerName(player), result.x, result.y, result.z))
    else
        print('it failed: ' .. result)
    end
end)

-- Or wait for it, inside a thread.
CreateThread(function()
    local coords = Ask:run(player):await()     -- an error if it failed
    print(coords)
end)
```

| On a task | What it does |
| --- | --- |
| [`task:await()`](ref:function/InGameFunction), `Citizen.Await(task)` | Inside `CreateThread`: waits, and returns what the function returned. An error when it failed |
| `task:onDone(function(ok, ...) end)` | Called once it ends: `true` and what it returned, or `false` and why |
| `task:onReport(function(data) end)` | Called with each `Report(data)` the function makes |
| `task:send(data)` | Hands the running function `data`; its `OnMessage` handler gets it |
| `task:cancel()` | Stops it; the task fails with `cancelled` |

A task fails when the function errors, goes past its limits, the player leaves, the resource
stops, or you cancel it. Every failure that is not a leave, a stop or a cancel is printed on
the server console, with your script's file and line.

## Talking while it runs: `send` and `Report`

A function that keeps running can hear from the server and tell it things:

```lua
local Hud = InGameFunction(function(name)
    SendNUIMessage({ action = 'show', name = name })
    OnMessage(function(data)
        SendNUIMessage({ action = 'note', text = data.text })
    end)
    while true do
        if IsKeyJustPressed('F7') then
            Report({ pressed = 'F7' })
        end
        Wait(0)
    end
end)

AddEventHandler('romevi:playerSpawned', function()
    local player = source
    local task = Hud:run(player, GetPlayerName(player))
    task:onReport(function(data)
        print(('%s pressed %s'):format(GetPlayerName(player), data.pressed))
    end)
    task:send({ text = 'Welcome!' })
end)
```

- [`Report(data)`](ref:ingame/Report) sends `data` to the task's `onReport`. At most 16 KiB
  each, and at most 30 reports a second in one game, all functions together. Past that,
  `Report` returns `false` and the report is dropped.
- [`OnMessage(fn)`](ref:ingame/OnMessage) sets what runs when the server calls
  `task:send(data)`.

**A report is the player's word.** The player controls their game and can send any report.
Show and do with reports; decide money, items and permissions on the server.

## Running for everyone

`fn:run(-1, ...)` runs the function in every player's game, **and in the game of each player
who joins later**. It returns one task for everyone. Its `onReport` handler gets the player
first:

```lua
local hud = Hud:run(-1, 'ROME VI')

hud:onReport(function(player, data)
    print(('%s pressed %s'):format(GetPlayerName(player), data.pressed))
end)

RegisterCommand('hud-note', function(_, args)
    hud:send({ text = table.concat(args, ' ') })   -- every player's HUD
end, true)
```

The everyone-task has `send`, `cancel` and `onReport`.

## What the function has in the game

| Inside the function | What it does |
| --- | --- |
| [`Wait(ms)`](ref:function/Wait) | Waits. `Wait(0)` is the next frame |
| Natives | Every named native of the game, under its name in either spelling (`GET_ENTITY_HEALTH` or `GetEntityHealth`), run at once in that game |
| [`IsKeyDown(key)`](ref:ingame/IsKeyDown), [`IsKeyJustPressed(key)`](ref:ingame/IsKeyJustPressed), [`IsKeyJustReleased(key)`](ref:ingame/IsKeyJustReleased) | The keyboard and mouse: `'E'`, `'F5'`, `'LSHIFT'`, `'RETURN'`, `'MOUSE_LEFT'`, or a Windows virtual key number. Nothing is down while a page has the keyboard or the game is not in front |
| `SendNUIMessage(data)`, `SetNuiFocus(hasFocus, hasCursor)`, `RegisterNUICallback(name, fn)` | The resource's own page in that game, directly, without the server. A callback registered here is answered here |
| `OnMessage(fn)` | What `task:send(data)` sends |
| `Report(data)` | Sends `data` to the task's `onReport` |
| `GetGameTimer()`, `GetHashKey`, `GetModelKey`, `json`, vectors, `print` | As in scripts. `print` writes to the player's `framework.log` |
| The resource's other in-game functions | By the global name that holds them on the server |

That is all. There are no events, no files, no network and nothing of another resource. What
the function returns goes back to the server, as do arguments, messages and reports, as JSON:
tables, strings, numbers, booleans and vectors.

## Rules to write by

**Write it in the script.** The function's text is what the game gets, so it must be written
inline in a script of the resource. An error in it names your file and line, in the player's
game and on the server console.

**Values go in as arguments.** The function runs where the server script's variables are
not. A function that uses a local variable of the script is refused when the resource starts,
naming the variable. Pass the value to `run` instead:

```lua
local COLOUR = '#e0338a'

-- Refused at start: COLOUR is a local of the server script.
local Bad = InGameFunction(function()
    SendNUIMessage({ colour = COLOUR })
end)

-- Right: the value travels as an argument.
local Good = InGameFunction(function(colour)
    SendNUIMessage({ colour = colour })
end)
Good:run(-1, COLOUR)
```

A global the function reads that the game will not have is a warning on the console.

**Call other in-game functions by their global name.** Store a helper in a global, and call
it like a function inside another one:

```lua
Distance = InGameFunction(function(a, b)
    return #(a - b)
end)

local Near = InGameFunction(function(target, radius)
    local here = GET_ENTITY_COORDS(PLAYER_PED_ID(), true)
    return Distance(here, target) < radius
end)
```

**It is a thread.** It runs from the next frame. Loop with `Wait` for something that lasts;
return for something that ends.

## Limits

The same sandbox as every piece of server code in a player's game:

- 16 MiB of memory for a resource in one game;
- 100,000 instructions between two `Wait`s;
- 2 ms a frame for all of them together;
- a resource defines at most 256 functions (1 MiB of text together, 64 KiB each), and has at
  most 64 runs going in one game and 4,096 in all.

A function past a limit fails, and the game goes on.

## ROME VI's own in-game functions

Three ready-made ones, called from the server script:

| Function | What it does |
| --- | --- |
| [`Preload(player, what)`](ref:function/Preload) | Loads models, animation dictionaries and collision in that game, and returns a task that ends when all are loaded, or fails after `timeout` ms naming what did not load |
| [`RegisterKeyMapping(name, description, 'keyboard', key)`](ref:function/RegisterKeyMapping) | In every game, a press of `key` raises the server event `name` |
| [`DisableControls(player, controls, pad)`](ref:function/DisableControls) | Disables the game's controls every frame until the task is cancelled. `-1` for everyone |

```lua
CreateThread(function()
    local ok, why = pcall(function()
        Preload(player, { animDicts = { 'example@dictionary' }, timeout = 10000 }):await()
    end)
    if not ok then print('did not load: ' .. tostring(why)) end
end)
```

`Preload` takes a model by its name (`'airbus'`) or by its 64-bit model key
([`GetModelKey(name)`](ref:function/GetModelKey), what
[`romevi:entityCreated`](ref:event/romevi:entityCreated) reports). Never `GetHashKey` of a
model's name: that is a 32-bit name hash, and no model has it as its key.

## A complete example

`resources/[examples]/hud-demo` in the server package is a HUD page fed by an in-game
function, with a panel on F7 handled entirely in the game, and a console command that sends
a note to everyone's HUD.
