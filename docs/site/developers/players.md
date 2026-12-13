---
title: Players
description: Joining, free roam, spawning, teleporting, and what every game sees of the other players.
audience: developers
order: 10
section: The shared world
---

# Players

This page follows a player from joining to leaving, and says what your script controls on
the way.

## Joining and free roam

1. The player picks your server in the launcher and presses Join. The launcher signs them in
   and starts the game.
2. Once the player is in control in their game, the game ends every game script but ROME VI's,
   and keeps doing so: **the game's own story never runs on a server.** Only then does it tell
   the server it has reached free roam.
3. Resources hear [`playerJoining`](ref:event/playerJoining) when the player takes a slot.
4. The player is **hidden** from everyone until a resource spawns them.

A game that has not reached free roam within 5 minutes of joining is removed and its slot
freed. The player is told `Your game did not leave the story for free roam. Restart it from the launcher.`

## Spawning

```lua
local SPAWNS = {
    vector4(-1020.0, -2730.0, 20.0, 0.0),
    vector4(-960.0, -2650.0, 20.0, 3.14),
}

AddEventHandler('playerJoining', function()
    local player = source
    local at = SPAWNS[math.random(#SPAWNS)]
    SpawnPlayer(player, at.x, at.y, at.z, at.w)
end)

AddEventHandler('romevi:playerSpawned', function()
    print(('%s is in the world'):format(GetPlayerName(source)))
end)
```

- [`SpawnPlayer(player, x, y, z, heading)`](ref:function/SpawnPlayer) orders the player's game
  to put them there. **The heading is in radians.** The coordinates above are placeholders.
- You can call it at any time after `playerJoining`, also after a database call. The player's
  game is usually still loading then: the server keeps the spawn and sends it once the game
  reports free roam. The console shows `spawn ordered at x, y, z · sent once in free roam`, then
  `spawned at x, y, z` when the game confirms. A later spawn replaces one that waits.
- The game does it and confirms with the spawn's one-time token. Only then is the player shown
  to everyone, and resources hear [`romevi:playerSpawned`](ref:event/romevi:playerSpawned). A
  wrong, old or reused token is refused.
- Spawning again later (after a death, to change place) works the same way. A dead player
  stays dead until a resource spawns them.
- [`DespawnPlayer(player)`](ref:function/DespawnPlayer) hides the player again.
- A player who reconnects needs a new spawn.

## Who a player is

A player's server id lasts one visit. To know them again, on any server and after a name
change, use their portal account: the first of their identifiers.

```lua
AddEventHandler('romevi:playerSpawned', function()
    local account = GetPlayerIdentifier(source, 0)   -- 'account:3f2a-77'
    print(('%s is %s'):format(GetPlayerName(source), account))
end)
```

| Index | Identifier |
| --- | --- |
| 0 | `account:<portal account id>`: the same on every server |
| 1 | `romevi:<profile>`: their ROME VI profile on this server |

[`GetPlayerIdentifiers(player)`](ref:function/GetPlayerIdentifiers) gives the list,
[`GetPlayerIdentifier(player, index)`](ref:function/GetPlayerIdentifier) one of them (nil past
the end), [`GetNumPlayerIdentifiers(player)`](ref:function/GetNumPlayerIdentifiers) how many.
With `identifier.` in front, each names the player in an ACE:
`add_principal identifier.account:3f2a-77 group.admin`.

## Moving a player

[`SetEntityCoords(player, x, y, z)`](ref:function/SetEntityCoords) teleports a player: the
server orders their game to, and it does.

```lua
RegisterCommand('bring', function(admin, args)
    local target = tonumber(args[1])
    local here = GetEntityCoords(admin)
    if target and here then
        SetEntityCoords(target, here.x + 1.0, here.y, here.z)
    end
end, true)
```

A player only moves far when the server allows it: the server checks each player's movement
against their last place and refuses impossible jumps that it did not order.

## What the server knows about a player

| Function | Answer |
| --- | --- |
| [`GetEntityCoords(player)`](ref:function/GetEntityCoords) | Where they are, as a `vector3` (`nil` before the first report) |
| [`GetPlayerHealth(player)`](ref:function/GetPlayerHealth) | The health the server keeps |
| [`IsPlayerDead(player)`](ref:function/IsPlayerDead) | Dead or not |
| [`GetVehiclePedIsIn(player)`](ref:function/GetVehiclePedIsIn) | The shared vehicle they sit in, or `0` |

No native is needed for any of these.

A player's ROME VI profile (their nickname, picture, email) is theirs to share:
[`GetPlayerProfile`](ref:function/GetPlayerProfile) asks, and the player decides, field by
field ([Player profiles](player-profiles.md)).

## What every game sees of the others

Each game sends its player's state 20 times a second: place, movement, model, vehicle and
seat, weapon, health and aim. It is sent the players within 250 m, as compact binary updates
of what changed.

Each player near you appears in your game as a **stand-in**: a ped of their model that walks,
runs and aims where they do, about 100 ms behind. A stand-in cannot be hurt or pushed around by
your game on its own; what happens to the player is the server's decision (see
[Fights](fights.md)).

Only the players of the same [routing bucket](routing-buckets.md) are sent: a player put in
another bucket ([`SetPlayerRoutingBucket`](ref:function/SetPlayerRoutingBucket)) vanishes from
the others' games, wherever they stand, and sees that bucket's players instead.

## What a character looks like

A character's look is the ped model the player's game uses. No model (Jason, Lucia or any
other) is special to the server. Changing a player's model from the server is still being
worked on in the game client.

## Leaving

When a player leaves, resources hear [`playerDropped`](ref:event/playerDropped) with
`'disconnected'`. Players also leave when they close the launcher: online play needs it open.
