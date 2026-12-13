---
title: Your first resource
description: Build a small resource step by step: spawn players, greet them, heal them on a key, and restart it live.
audience: developers
order: 2
section: Getting started
---

# Your first resource

You will build `welcome`, a resource that spawns each player when they join, greets them on
the console, and heals them when they press F6. It takes four files' worth of work and no
client script.

You need a ROME VI server you can start (see [Install and run a server](../owners/install.md))
and a text editor.

## Step 1: make the folder

Resources live in the server's `resources` folder. Make a category for your own work and a
folder for the resource:

```text
resources/
  [local]/
    welcome/
```

The folder's name is the resource's name: `welcome`.

## Step 2: write the manifest

Every resource has a `manifest.lua` that says which scripts it runs. Create
`resources/[local]/welcome/manifest.lua`:

```lua
-- welcome: spawns players, greets them, and heals them on F6.
fx_version 'cerulean'
game 'gta6'

description 'My first ROME VI resource'

server_script 'server.lua'
```

`fx_version` and `game` are read and ignored, so a FiveM habit does no harm.
`server_script` names the script the server runs. See [The manifest](manifest.md) for every
key.

## Step 3: write the server script

Create `resources/[local]/welcome/server.lua`:

```lua
-- Where players appear. These coordinates are placeholders: choose a spot on the map.
local SPAWN = { x = -1020.0, y = -2730.0, z = 20.0, heading = 0.0 }

print('welcome is running')

-- A player joined: put them in the world. `source` is the player's server id.
AddEventHandler('playerJoining', function()
    local player = source
    SpawnPlayer(player, SPAWN.x, SPAWN.y, SPAWN.z, SPAWN.heading)
end)

-- Their game put them there, and others can see them now.
AddEventHandler('romevi:playerSpawned', function()
    print(('%s spawned'):format(GetPlayerName(source)))
end)
```

What happens here:

- [`playerJoining`](ref:event/playerJoining) runs when a player joins. `source` is their
  server id. Keep it in a local (`local player = source`): `source` changes with every event.
- Players are **hidden until a resource spawns them.**
  [`SpawnPlayer`](ref:function/SpawnPlayer) orders the player's game to put the player there.
  The heading is in radians.
- When the game has done it, the server shows the player to everyone and raises
  [`romevi:playerSpawned`](ref:event/romevi:playerSpawned).
- `print` writes to the server's console.

## Step 4: start it

Add a line to `server.cfg`:

```cfg
ensure welcome
```

Start the server, or, if it already runs, type `ensure welcome` on its console. You should see:

```text
12:00:01  resource  welcome started
12:00:01  script    welcome · welcome is running
```

If the resource has a mistake, the console says which file and line instead, and the server
carries on without it.

## Step 5: join

Start the game from the launcher and join your server. On the console:

```text
12:01:15  script    welcome · Kai spawned
```

## Step 6: heal on a key

Players cannot run scripts of their own, so the server asks their game to tell it when a key
is pressed. Add this to the end of `server.lua`:

```lua
-- In every player's game, F6 raises the server event 'welcome_heal'.
RegisterKeyMapping('welcome_heal', 'Heal yourself', 'keyboard', 'F6')

AddEventHandler('welcome_heal', function()
    local player = source
    -- AwaitNative waits for the game's answer, so it runs inside a thread.
    CreateThread(function()
        local ped = AwaitNative(player, 'PLAYER_PED_ID')
        local max = AwaitNative(player, 'GET_ENTITY_MAX_HEALTH', ped, false)
        InvokeNative(player, 'SET_ENTITY_HEALTH', ped, max)
        print(('%s healed to %d'):format(GetPlayerName(player), max))
    end)
end)
```

What is new:

- [`RegisterKeyMapping`](ref:function/RegisterKeyMapping) runs a small watcher in every
  player's game. A press of F6 raises the **server** event `welcome_heal`, with `source` the
  player.
- [`AwaitNative`](ref:function/AwaitNative) runs a game native in that player's game and
  waits for its result. It waits, so it only works inside
  [`CreateThread`](ref:function/CreateThread).
- [`InvokeNative`](ref:function/InvokeNative) runs a native and does not wait.
- `PLAYER_PED_ID`, `GET_ENTITY_MAX_HEALTH` and `SET_ENTITY_HEALTH` are GTA VI natives. Their
  arguments are in the reference: [`SET_ENTITY_HEALTH`](ref:native/SET_ENTITY_HEALTH) takes
  the entity and the health first; arguments left off the end are zero.

Two things to know before you build on this:

- The server keeps its own count of each player's health, for fights. Without a respawn it
  lets that count rise by at most 5 points a second, whatever the game reports. A heal done
  with a native shows at once in the player's game, and the server's count catches up over
  time. There is no server function yet that sets a player's health directly.
- A real server would not let anyone heal for free: a key press is the player's word. That
  is fine for a first resource; [Security](security.md) explains what to check.

## Step 7: restart it live

Save the file and type on the console:

```text
romevi › ensure welcome
```

`ensure` restarts a resource that runs. Your new code is live; players who are on keep
playing. Press F6 in the game.

## The whole resource

```text
resources/[local]/welcome/
  manifest.lua
  server.lua
```

That is all. Nothing was written for the player's game; the server told it what to do.

## Where to go next

- [Events](events.md) and [Commands](commands.md): the ways players and the server reach
  your script.
- [Pages](pages.md): show something on the player's screen.
- [A small game mode](example-game-mode.md): a complete worked example.
