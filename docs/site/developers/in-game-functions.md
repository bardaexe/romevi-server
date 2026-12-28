---
title: In-game functions
description: Code of a resource that runs in a player's game, frame by frame, with tasks, reports, messages, keys and the page.
audience: developers
order: 13
section: In players' games
---

# In-game functions

Some things must happen in the player's game, every frame: a HUD that follows the player's
health, a key that opens a menu, a control that stays disabled. A resource writes these as
**in-game functions**: functions of its server script that the server runs in a player's game
when it decides to.

## A first one

```lua
local showHealth = InGameFunction(function(colour)
    while true do
        local ped = Native.Player.PLAYER_PED_ID()
        Nui.Send({ health = Native.Entity.GET_ENTITY_HEALTH(ped), colour = colour })
        Thread.Wait(500)
    end
end)

Player.OnSpawned(function(player)
    showHealth:Run(player, 'green')
end)
```

- [`InGameFunction(fn)`](ref:class/InGameFunction) marks the function as one that runs in
  players' games, and returns it as an `InGameFunction`.
- [`showHealth:Run(player, ...)`](ref:method/InGameFunction:Run) runs it in that player's game,
  with those arguments, as a thread there. It returns a [`Task`](ref:class/Task).
- Inside, the function calls the game's natives directly (`Native.Entity.GET_ENTITY_HEALTH`),
  waits with `Thread.Wait`, and sends the resource's [page](pages.md) in that game a message with
  `Nui.Send`, which takes no player: it is that player's page.

The function's text is sent to the game and compiled there. It never runs on the server. Every
game gets a resource's definitions before any run of them: when the player joins, and again when
the resource restarts (`restart`, `refresh`) with players in. A game that still answers that it
lacks a function gets the definitions again and the run with them, once, and the console says so
with a warning. A run whose arguments are over 16 KiB of JSON is not sent again: it fails.

## Defining one

`InGameFunction(fn)` has rules, because the function's text is what the game gets:

- **Only while the resource loads**, at the top of a server script. Not in a hook, a command or a
  timer.
- **Only a function written in the resource's scripts**, inline. An error in it names your file
  and line, in the player's game and on the server console.
- **No local variable of the server script.** The function runs where the script's variables are
  not. One that uses a local of the script is refused when the resource starts, naming the
  variable. Pass the value as an argument instead:

```lua
local paint = InGameFunction(function(colour)
    Nui.Send({ colour = colour })
end)

Player.OnSpawned(function(player)
    paint:Run(player, '#e0338a')
end)
```

A global the function reads that a game does not have is a warning on the console when the
resource starts: it is nil in the game.

**It is a thread.** A run starts in the game's next frame. Loop with `Thread.Wait` for something
that lasts; return for something that ends. A run that goes on without waiting is stopped.

## Running one

| Method | Returns | What it does |
| --- | --- | --- |
| [`fn:Run(player, ...)`](ref:method/InGameFunction:Run) | [`Task`](ref:class/Task) | Runs it in one player's game (a `Player` or their id), with these arguments. |
| [`fn:RunForAll(...)`](ref:method/InGameFunction:RunForAll) | [`TaskGroup`](ref:class/TaskGroup) | Runs it in every player's game, and in the game of each player who joins later. |

**A player whose game is not ready yet.** A player scripts can find may still be joining, their
game not ready for in-game functions. `fn:Run` does not refuse them: the task waits, and the run
is sent as soon as their game is ready, followed by what `task:Send` handed it meanwhile.
`task:Cancel()` before then drops it.

**A player who leaves.** A run for a player who is not on the server rejects its task at once. A
player who leaves before the run ends takes it with them, and so does a resource that stops: the
task rejects, and a thread waiting in `task:Await()` simply ends, with one line in the debug log.
`task:Then`'s second function gets the reason.

## What the function sees

Inside an in-game function the globals are these, and nothing else:

| Name | What |
| --- | --- |
| [`Native`](ref:class/Native) | Every native, called directly (`Native.Entity.GET_ENTITY_HEALTH(ped)`), and [`Native.Out`](ref:function/Native.Out). See [Natives](natives.md). |
| [`Thread.Wait(ms?)`](ref:function/Thread.Wait) | Pauses the run; 0 or nothing waits for the next frame. |
| [`Timer.Now()`](ref:function/Timer.Now) | The game's timer, in milliseconds. |
| [`Timer.ServerNow()`](ref:function/Timer.ServerNow) | The server's clock, in milliseconds, as this game reckons it: the same number the server's scripts read at that moment; `nil` until the game has heard from the server's world ([A clock everyone shares](threads-and-timers.md#a-clock-everyone-shares)). |
| [`Key.IsDown(key)`](ref:function/Key.IsDown@ingame), [`Key.WasPressed(key)`](ref:function/Key.WasPressed@ingame), [`Key.WasReleased(key)`](ref:function/Key.WasReleased@ingame) | The keyboard and mouse, below. |
| [`Nui.Send(data)`](ref:function/Nui.Send@ingame), [`Nui.SetFocus(focus, cursor?)`](ref:function/Nui.SetFocus@ingame), [`Nui.OnCallback(name, fn)`](ref:hook/Nui.OnCallback@ingame) | The resource's page in this game, below. |
| [`Server.Report(data)`](ref:function/Server.Report@ingame), [`Server.OnMessage(fn)`](ref:hook/Server.OnMessage@ingame) | The way to and from the server, below. |
| [`ScreenText`](ref:class/ScreenText) | The resource's own text on the player's screen, in the game's fonts. See [Text on the screen](screen-text.md). |
| [`MapProp.FindNear(position, radius, models)`](ref:function/MapProp.FindNear) | The map's own props of these models near a place, nearest first ([Pages in the world](world-pages.md#at-one-of-the-maps-own-props)). |
| [`Drivetrain.Read(vehicle)`](ref:function/Drivetrain.Read) | A car's live gears ([Vehicles](vehicles.md#gears-in-a-players-game)). |
| [`Json`](ref:class/Json), [`Hash`](ref:class/Hash), [`Vector2`](ref:class/Vector2), [`Vector3`](ref:class/Vector3), [`Vector4`](ref:class/Vector4) | As on the server. |
| [`Resource.Name`](ref:property/Resource.Name) | The resource's name. |
| [`print`](ref:global/print), and the language's own library | `print` writes to the player's debug log. The library is the server's without `os` ([The language: Pluto](pluto.md#in-game-functions)). |

A hook registered in the game returns a [`Handler`](ref:class/Handler), and
[`handler:Remove()`](ref:method/Handler:Remove) takes it off. There is no `Player`, no entity, no
hook of the server, no event, no file, no network and no storage: those are the server's.

Two more names are the resource's own:

- **Its other in-game functions, by their global names.** An in-game function that the server
  script keeps in a global (not a `local`) is a plain function of that name in the game. Another
  in-game function calls it there, in its own run, with any Lua values, and gets what it returns.
- **Globals its functions set in the game.** A global one of the resource's in-game functions
  sets is there for its other functions in that game, until the resource stops.

```lua
Label = InGameFunction(function(health)
    return 'Health: ' .. health
end)

local hud = InGameFunction(function()
    while true do
        local ped = Native.Player.PLAYER_PED_ID()
        Nui.Send({ text = Label(Native.Entity.GET_ENTITY_HEALTH(ped)) })
        Thread.Wait(500)
    end
end)

Player.OnSpawned(function(player)
    hud:Run(player)
end)
```

Neither reaches the server or another resource. A `local` in-game function has no name in the
game: one that uses it is refused when the resource starts, as for any local.

## Talking to the server

| In the game | On the server | What it does |
| --- | --- | --- |
| `Server.Report(data)` | [`task:OnReport(fn)`](ref:method/Task:OnReport) | Sends the server a value. |
| `Server.OnMessage(fn)` | [`task:Send(data)`](ref:method/Task:Send) | `fn(data)` gets what the server sends this run. |
| `return ...` | [`task:Await()`](ref:method/Task:Await), [`task:Then(fn)`](ref:method/Promise:Then) | What the function returns ends the task with those values. |
| An error | `task:Await()` raises | The task rejects with the message. |

```lua
local watchKey = InGameFunction(function(key)
    while true do
        if Key.WasPressed(key) then
            Server.Report({ pressedAt = Timer.Now() })
        end
        Thread.Wait(0)
    end
end)

Player.OnSpawned(function(player)
    watchKey:Run(player, 'E'):OnReport(function(report)
        print(player.Name, 'pressed E at', report.pressedAt)
    end)
end)
```

- A report goes as JSON, up to 16 KiB. At most 30 reports a second leave one game, all functions
  together: past that `Server.Report` returns `false` and the report is dropped.
- A run may report less often still:
  [`task:SetReportLimit(count, milliseconds)`](ref:method/Task:SetReportLimit) and
  [`group:SetReportLimit(count, milliseconds)`](ref:method/TaskGroup:SetReportLimit) let at most
  `count` reports through in any `milliseconds` (for a group, from each player's run). The rest
  are dropped on the server before any `OnReport` handler hears them. Without `count` the limit is
  lifted.
- A run's reports reach the server before its end.
- `task:OnReport` handlers run as threads, so they may wait.
- In the game, `Server.OnMessage` handlers cannot wait. Messages that arrive while the run waits
  are handed over at its next frame, before it goes on. The handlers go when the run ends.

```lua
local notes = InGameFunction(function()
    Server.OnMessage(function(data)
        Nui.Send({ note = data.text })
    end)
    while true do
        Thread.Wait(1000)
    end
end)

Player.OnSpawned(function(player)
    notes:Run(player):Send({ text = 'Welcome' })
end)
```

**A report is the player's word.** The player controls their game and can send any report. Show
and do with reports; decide money, items and permissions on the server.

## Arguments and results

Arguments, results, reports and messages cross as JSON: tables, strings, numbers, booleans and
vectors. Functions do not cross.

An API object passed as an argument, at any depth, arrives as that game's handle for it, ready for
natives: a `Vehicle`, `Ped`, `Object` or `Pickup` as the game's entity, a `Player` as that
player's ped there. It arrives as nil when that game does not have it (out of range, another
bucket).

```lua
local hide = InGameFunction(function(vehicle)
    if vehicle then
        Native.Entity.SET_ENTITY_VISIBLE(vehicle, false)
    end
end)

Command.Register('hidecar', function(player)
    if not player then return end
    local vehicle = player:GetVehicle()
    if vehicle then hide:Run(player, vehicle) end
end)
```

Handles do not cross back: a handle in a result or a report is an error, because it would mean
nothing on the server. The player's own ped needs no argument: `Native.Player.PLAYER_PED_ID()`.

## Tasks

A [`Task`](ref:class/Task) is one run in one player's game. It is a [`Promise`](ref:class/Promise):
it resolves with what the function returned and rejects with its error, or with why the run ended
(the player left, the resource stopped, it was cancelled).

| Member | Returns | What it does |
| --- | --- | --- |
| [`task.Player`](ref:property/Task.Player) | `Player?` | The player whose game runs it; nil once they left. |
| [`task:Await()`](ref:method/Task:Await) | the values | Waits, in this thread, until the function ends in the game; returns what it returned. Raises the function's error. |
| [`task:Then(onDone?, onFailed?)`](ref:method/Promise:Then) | `Promise` | Calls one of the two when it ends, without waiting. |
| [`task:OnReport(fn)`](ref:method/Task:OnReport) | `Task` | `fn(data)` gets each `Server.Report(data)` of the run. |
| [`task:Send(data)`](ref:method/Task:Send) | `Task` | Hands the running function `data`: its `Server.OnMessage` handlers get it. Nothing is sent once the run ended. |
| [`task:Cancel()`](ref:method/Task:Cancel) | `boolean` | Stops the run in the game; the task rejects with `'cancelled'`. False when it had ended already. |
| [`task:GetState()`](ref:method/Promise:GetState) | `string` | `'pending'` while it runs, then `'resolved'` or `'rejected'`. |

```lua
local readHealth = InGameFunction(function()
    return Native.Entity.GET_ENTITY_HEALTH(Native.Player.PLAYER_PED_ID())
end)

Command.Register('myhealth', function(player)
    if not player then return end
    local health = readHealth:Run(player):Await()
    print(player.Name, 'has', health, 'health in their game')
end)
```

A run that failed in the game is said on the server console too, with your script's file and
line. A task's rejection is never reported as an unhandled rejection.

## Running for everyone

[`fn:RunForAll(...)`](ref:method/InGameFunction:RunForAll) returns a
[`TaskGroup`](ref:class/TaskGroup): the runs of one function in everyone's games, now and later.
It is not a promise, because it has no end.

| Method | Returns | What it does |
| --- | --- | --- |
| [`group:OnReport(fn)`](ref:method/TaskGroup:OnReport) | `TaskGroup` | `fn(player, data)` gets each report, with the player it came from. |
| [`group:Send(data)`](ref:method/TaskGroup:Send) | `TaskGroup` | Sends `data` to every run. |
| [`group:Cancel()`](ref:method/TaskGroup:Cancel) | `boolean` | Stops every run, and stops starting it for players who join. False when it was cancelled already. |
| [`group:GetTask(player)`](ref:method/TaskGroup:GetTask) | `Task?` | The run in one player's game, the same `Task` each time while it goes on; nil when there is none. |

```lua
local watchKey = InGameFunction(function(key)
    while true do
        if Key.WasPressed(key) then Server.Report({ key = key }) end
        Thread.Wait(0)
    end
end)

local group = watchKey:RunForAll('F5')
group:OnReport(function(player, report)
    print(player.Name, 'pressed', report.key)
end)
```

## Keys

A key is named as a script writes it: a letter or a digit (`'E'`, `'7'`), `'F1'` to `'F24'`,
`'NUMPAD0'` to `'NUMPAD9'`, a name such as `'LSHIFT'`, `'RETURN'`, `'SPACE'` or `'MOUSE_LEFT'`
(any case), or a Windows virtual key's number. Nothing is pressed while a page has the keyboard
or the game is not in front. After a page lets go of the
keyboard, the keys still held from it (the Escape that closed it) are let go first; keys pressed
meanwhile count from then.

In an in-game function:

| Function | Returns | What it says |
| --- | --- | --- |
| [`Key.IsDown(key)`](ref:function/Key.IsDown@ingame) | `boolean` | Whether it is held now. |
| [`Key.WasPressed(key)`](ref:function/Key.WasPressed@ingame) | `boolean` | Whether it went down since the function's last frame. |
| [`Key.WasReleased(key)`](ref:function/Key.WasReleased@ingame) | `boolean` | Whether it went up since the function's last frame. |

A function that waits a frame at a time (`Thread.Wait(0)`) sees each press in the frame after it
happened. One that waited longer, or whose frame the game was too busy to give it, sees the presses
made meanwhile when it runs again: none is missed. A key pressed and let go between two frames is
both pressed and released in the next.

On the server, without writing an in-game function:

| Hook | Handler | When |
| --- | --- | --- |
| [`Key.OnPressed(key, fn)`](ref:hook/Key.OnPressed) | `fn(player)` | A player pressed the key. For every player, now and later. |
| [`Key.OnReleased(key, fn)`](ref:hook/Key.OnReleased) | `fn(player)` | A player let it go. |

```lua
Key.OnPressed('F5', function(player)
    print(player.Name, 'pressed F5')
end)
```

The first handler of a key starts one watcher for it in every game; it runs until the resource
stops, even when every handler is removed. Every press and release is reported once, in the order
it came, even when the game's reports to the server are at their limit (they wait their turn).

### Keys the game keeps

Some keys do something in every player's game, whatever the resources:

| Key | What the game does with it | Reaches scripts |
| --- | --- | --- |
| F5 | Switches the on-foot mode (mouse and keyboard). | Yes. |
| F6 | Frees or catches the cursor (mouse and keyboard). | Yes. |
| F8 | Changes how the steering centres itself, while driving (mouse and keyboard). | Yes. |
| `[` and `]` | Lower and raise the aim's sensitivity, while the mouse looks around. | Yes. |

Watch other keys for a resource's own actions: a player who presses one of these gets the game's
action as well as the resource's. F1 to F4, F7 and F9 to F12 are free (players change the game's settings in the launcher, not in the game); the letters and digits are too,
though the player's controls for walking, driving and fighting use some of them.

## The page from a function

An in-game function reaches the resource's [page](pages.md) in its own game directly, without the
server. That suits a HUD fed every frame. The functions take no player:

| Function | What it does |
| --- | --- |
| [`Nui.Send(data)`](ref:function/Nui.Send@ingame) | Sends the page a message, as JSON: its `Nui.onMessage` handler gets `data`. |
| [`Nui.SetFocus(focus, cursor?)`](ref:function/Nui.SetFocus@ingame) | Gives the page the keyboard, and the mouse too with `cursor`; `false` gives them back to the game. |
| [`Nui.OnCallback(name, fn)`](ref:hook/Nui.OnCallback@ingame) | `fn(data)` answers the page's `Nui.call(name, data)` in this game, while the run goes on: what it returns is the answer, as JSON. |

- At most 256 messages and focus changes a frame, all together.
- For a name, the first handler answers. A handler cannot wait.
- A resource takes at most 64 callback names in one game; names are 1 to 64 characters.

```lua
local menu = InGameFunction(function()
    local open = true
    Nui.OnCallback('close', function() open = false end)
    Nui.SetFocus(true, true)
    while open do Thread.Wait(100) end
    Nui.SetFocus(false)
end)

Command.Register('menu', function(player)
    if not player then return end
    menu:Run(player)
end)
```

## ROME VI's own in-game functions

Three things many resources need are built in, as methods and hooks on the server:

| Call | Returns | What it does |
| --- | --- | --- |
| [`player:Preload(what)`](ref:method/Player:Preload) | `Task` | Loads in the player's game what is about to be used: a [`PreloadOptions`](ref:shape/PreloadOptions) table of `models`, `animDicts`, `collision` (a position) and `timeout` (milliseconds, 10000 when left out). The task ends when all are loaded, and fails after the timeout naming what did not load, or at once for a model or dictionary the game does not have. |
| [`player:DisableControls(controls, pad?)`](ref:method/Player:DisableControls) | `Task` | Disables game controls, by name or hash, every frame, until `task:Cancel()`. The pad is 0 when left out. |
| [`Key.OnPressed(key, fn)`](ref:hook/Key.OnPressed), [`Key.OnReleased(key, fn)`](ref:hook/Key.OnReleased) | `Handler` | Watch a key in every game and call `fn(player)` on the server. |

```lua
Player.OnSpawned(function(player)
    player:Preload({ models = { 'airbus' }, collision = Vector3(-990.0, -2700.0, 20.0) }):Await()
    print(player.Name, 'has the airbus and the airport loaded')
end)
```

A model is given by its name (`'airbus'`) or its 64-bit model key
([`Hash.Model(name)`](ref:function/Hash.Model)), never by [`Hash.Of`](ref:function/Hash.Of) of its
name: that is a 32-bit hash, and no model has it as its key.

`player:Preload` and `player:DisableControls` are per player. For everyone, call them in
[`Player.OnJoining`](ref:hook/Player.OnJoining) or loop over
[`Player.All()`](ref:function/Player.All).

## Limits

The same sandbox as every piece of a resource's code in a player's game:

- 16 MiB of memory for a resource in one game;
- 100,000 instructions between two waits;
- 2 ms a frame for all of them together;
- a resource defines at most 256 in-game functions (64 KiB each, 1 MiB together), and has at most
  64 runs going in one game and 4,096 in all.

A run past a limit fails, and the game goes on.
