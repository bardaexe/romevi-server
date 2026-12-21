---
title: Game systems per player
description: Turn the phone, the wheels, the law, the place icons and the other parts of the game on or off for one player from a resource.
audience: developers
order: 31
section: The shared world
---

# Game systems per player

The server's owner turns parts of the game on or off for everyone in `server.cfg`: the phone, the
weapon wheel, the police, the cash machines' icons and the rest (see
[server.cfg](../owners/server-cfg.md#game-systems)). A resource can change any of them for one
player alone:

| Method | Returns | What it does |
| --- | --- | --- |
| [`player:SetGameSystem(name, enabled?)`](ref:method/Player:SetGameSystem) | `boolean, reason?` | Turns one game system or kind of place on (`true`) or off (`false`) in this player's game only. `nil` gives it back to the owner's setting. `false, 'gone'` once they left. |
| [`player:IsGameSystemEnabled(name)`](ref:method/Player:IsGameSystemEnabled) | `boolean` | What their game is told now: what a resource set for them, else the owner's setting. |
| [`player:GetGameSystems()`](ref:method/Player:GetGameSystems) | `table` | Every name with what their game is told, such as `{ phone = true, atms = false, ... }`. |

`name` is the setting's name, the same word the owner writes in `server.cfg`.

## A lobby without the phone and the wheels

Players who have just joined wait in a lobby until they pick a team. They should not take out a
phone or a weapon there.

```lua
local LOBBY_OFF = { 'phone', 'weapon_wheel', 'emote_wheel' }

Player.OnJoining(function(player)
    for _, name in ipairs(LOBBY_OFF) do
        player:SetGameSystem(name, false)
    end
end)

Command.Register('play', function(player)
    if not player then return end
    for _, name in ipairs(LOBBY_OFF) do
        -- Back to what the server's owner set.
        player:SetGameSystem(name, nil)
    end
    player:Spawn(Vector3(-990.0, -2700.0, 20.0), 90.0)
end)
```

## A job that hides the cash machines from one player

A courier on duty should see their delivery points, not every cash machine on the map.

```lua
local onDuty = {}

Command.Register('duty', function(player)
    if not player then return end
    onDuty[player] = not onDuty[player]
    player:SetGameSystem('atms', not onDuty[player])
    print(player.Name, onDuty[player] and 'is on duty' or 'is off duty')
end)

Player.OnLeft(function(player)
    onDuty[player] = nil
end)
```

## The names

**Game systems:**

| Name | Off means |
| --- | --- |
| `phone` | The phone key is disabled: no phone. One already in hand stays until it is put away. |
| `phone_camera` | The phone's camera key is disabled. |
| `weapon_wheel` | The key that opens the weapon wheel is disabled. |
| `character_wheel` | The story's character switch wheel is disabled (off by default). |
| `emote_wheel` | The key that opens the emote wheel is disabled. |
| `stunt_jumps` | Stunt jumps do not trigger; their icons leave the map. |
| `collectibles` | The collectibles' icons leave the map. |
| `photo_ops` | The photo ops' icons leave the map. |
| `police_incidents` | The game is told to start none of its own police incidents, investigations or police that appear on their own. |
| `police` | No wanted level (off by default). On: this player's game runs its own police, which no other player sees. |
| `robberies` | The game's own robberies. Not yet active. |
| `money_hud` | The cash and the bank leave the HUD. |
| `stamina` | Stamina never runs out; its bar leaves the HUD. On again: the game's own stamina. |
| `name_plates` | No other player's name is drawn over their head. On: the four nearest within 50 m that the player can see. |
| `combat_roll` | No combat roll (off by default). On: Jump while aiming rolls the player along the way they move, their aim kept. |

**Kinds of place:** `gun_shops`, `clothing_shops`, `barbers`, `tattoo_shops`, `pawn_shops`,
`jewelry_stores`, `convenience_stores`, `liquor_stores`, `restaurants`, `bars`, `mod_shops`,
`pay_and_spray`, `car_washes`, `gas_stations`, `clubs`, `banks`, `atms`, `safehouses`, `garages`,
`real_estate`. Off takes their icons off this player's map where the game can do so (cash
machines, property, and the shops once every shop type is off: the game has one map category for
all its shops). The places themselves open in a later update.

The map's switches (`map_revealed`, `map_idle_entry`), `activities` and `world_events` are the
owner's alone: they are not names a resource can set for one player.

A name that is neither a game system nor a kind of place is a mistake in the script: the call
raises an error that names the closest one (`'phnoe' is no game system or place type (did you
mean 'phone'?)`).

## A roll for one team

`combat_roll` is off unless the owner turns it on. A resource can give the roll to some players
alone, such as the players of a shooting match:

```lua
Command.Register('match', function(player)
    if not player then return end
    player:SetGameSystem('combat_roll', true)
end)

Command.Register('leave', function(player)
    if not player then return end
    -- Back to what the server's owner set.
    player:SetGameSystem('combat_roll', nil)
end)
```

With it on, Jump while aiming rolls the player along the way they move (or face, when they stand)
for about a second, their aim kept. The game does it all: the server stores nothing of a roll and
sends no hook for it. It needs the body poses on (the owner's `body_poses`, on by default).

## What "not yet active" means

`robberies` and most kinds of place are read and sent to the player's game, but the
game cannot act on them yet. `player:SetGameSystem('robberies', true)` is accepted, and
`IsGameSystemEnabled` reads it back, but nothing changes in the game until that part can run on a
server. A script written now keeps working when it does.

## How long a setting lasts

- What you set lasts while the player is on the server, also when their game reconnects, and goes
  when they leave.
- It belongs to no resource: the last call wins, whichever resource made it, and a resource that
  stops does not undo what it set. Give a setting back with `nil` when your resource is done with
  it.
- The player's game is told at once; it carries the change out within a second or so.
- For everyone at once, loop over [`Player.All()`](ref:function/Player.All) and set it in
  [`Player.OnJoining`](ref:hook/Player.OnJoining) for those who come later, or ask the owner to
  change `server.cfg`. [`Server.GetSetting('phone')`](ref:function/Server.GetSetting) reads the
  owner's own setting.
