---
title: Your first resource
description: Build a small resource step by step: spawn players, see them on the console, heal them on a key, and restart it live.
audience: developers
order: 2
section: Getting started
---

# Your first resource

You will build `welcome`, a resource that spawns each player when they join, writes on the
console when they are in the world, and heals them when they press F5. It is two files.

You need a ROME VI server you can start (see [Install and run a server](../owners/install.md))
and a text editor.

## Step 1: make the folder

Resources live in the server's `resources` folder. Make a category for your own work (a folder
whose name is in brackets) and a folder for the resource:

```text
resources/
  [local]/
    welcome/
```

The folder's name is the resource's name: `welcome`. Names are lower-case letters, digits, `_`
and `-`, up to 64 characters.

## Step 2: write the manifest

Every resource has a `manifest.toml` that lists its scripts. Create
`resources/[local]/welcome/manifest.toml`:

```toml
# manifest.toml
description = "My first ROME VI resource"
scripts = ["server.lua"]
```

[`scripts`](ref:manifest/scripts) lists the scripts the server runs. A folder without
`manifest.toml` is not a resource. [The manifest](manifest.md) has every key.
Scripts end in `.lua`.

## Step 3: spawn the player

Players are hidden when they arrive, until a resource spawns them. Create
`resources/[local]/welcome/server.lua`:

```lua
print('welcome is running')

Player.OnJoining(function(player)
    player:Spawn(Vector3(-990.0, -2700.0, 20.0), 90.0)
end)
```

- [`Player.OnJoining`](ref:hook/Player.OnJoining) is a hook: the function runs each time a
  player's game reaches the server's world, and gets the [`Player`](ref:class/Player).
- [`player:Spawn`](ref:method/Player:Spawn) orders their game to put them at this position,
  facing 90 degrees. Positions are [`Vector3`](ref:class/Vector3) values, in metres.
- [`print`](ref:global/print) writes a line to the server's console.

A new server has a resource that spawns players already, `resources/spawnmanager`. It sees that yours spawns
them and leaves them to it
([its rule](../owners/resources.md#the-resource-that-spawns-players)).

## Step 4: see the spawn

The spawn is an order to the player's game. When the game has done it and others can see the
player, [`Player.OnSpawned`](ref:hook/Player.OnSpawned) follows. Add to the end of `server.lua`:

```lua
Player.OnSpawned(function(player)
    print($"{player.Name} spawned")
end)
```

[`player.Name`](ref:property/Player.Name) is a property: a fact about the player that does not
change, read without parentheses. `$"..."` puts the value of each `{...}` in the text: it is
[Pluto](pluto.md), the language of resources, a superset of Lua.

## Step 5: start it

Add its name to the list in `server.toml`:

```toml
[resources]
start = ["welcome"]
```

Start the server, or, if it already runs, type `ensure welcome` on its console. You should see:

```text
12:00:01  resource  welcome started · 1 script
12:00:01  script    welcome · welcome is running
```

If the resource has a mistake, the console names the file and the line instead, and the server
carries on without it.

## Step 6: join

Start the game from the launcher and join your server. On the console:

```text
12:01:15  script    welcome · Kai spawned
```

## Step 7: heal on a key

A player has no script of their own, but the server can hear a key in their game. Add to the
end of `server.lua`:

```lua
Key.OnPressed('F5', function(player)
    local ok, reason = player:SetHealth(200)
    print(player.Name, 'healed:', ok, reason)
end)
```

- [`Key.OnPressed`](ref:hook/Key.OnPressed) watches F5 in every player's game, and in the game
  of each player who joins later. The function gets the player who pressed it.
- [`player:SetHealth`](ref:method/Player:SetHealth) sets the health the server keeps for them,
  at most their maximum, and tells their game and the games that see them.
- It returns `true`, or `false` and a reason: [`'dead'`](ref:reason/dead) for a dead player,
  [`'not-spawned'`](ref:reason/not-spawned) before they are in the world. Nothing is wrong with
  the script in either case; the world said no. [The API at a glance](api-overview.md) has the
  rule.

A command does the same from the chat or the console. A command a player runs gets the player;
one run from the console gets `nil`:

```lua
Command.Register('heal', function(player)
    if not player then return end
    player:SetHealth(200)
end)
```

A real server would not heal anyone for free: a key press is the player's word.
[Security](security.md) says what to check.

## Step 8: restart it live

Save the file and type on the console:

```text
romevi › ensure welcome
```

`ensure` restarts a resource that runs. Your new code is live and the players on the server keep
playing. A restart does not hear `Player.OnJoining` again for the players already here: they are
already spawned. Press F5 in the game:

```text
12:02:40  script    welcome · Kai healed: true nil
```

## The whole resource

```text
resources/[local]/welcome/
  manifest.toml
  server.lua
```

Nothing was written for the player's game: the server told it what to do.

## Where to go next

- [The API at a glance](api-overview.md): how the names, objects, errors and waiting work.
- [Events](events.md) and [Commands](commands.md): the ways players and the server reach your
  script.
- [Pages](pages.md): show something on the player's screen.
- [A small game mode](example-game-mode.md): a complete worked example.
