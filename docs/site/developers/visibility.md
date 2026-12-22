---
title: Visibility
description: Boxes that block sight, marking who is always or never shown, and asking whether a player can see something before you send it.
audience: developers
order: 31
section: The shared world
---

# Visibility

The server does not send a player's game what that player cannot see: a player or an entity
behind a wall is left out of their game's view, as one far away is. A cheat that draws through
walls then has nothing to draw. What blocks sight are boxes: the server owner's (`occluder` in
server.cfg) and your resource's ([`Occluder`](ref:class/Occluder)). Without boxes nothing is
hidden.

The server shows on doubt: what is near, what is about to come round a corner, what was just
seen, and what a resource marked are always sent. The owners' page
[Visibility and cover](../owners/visibility.md) says what the server checks and how.

## Boxes for your walls

Your resource knows walls the server does not: a building it put up, an arena, a level. Give the
server a box for each:

```lua
local walls = {}

local function buildArena(center)
    local x, y, z = center.x, center.y, center.z
    walls[#walls + 1] = Occluder.CreateBox(Vector3(x, y + 50.0, z), Vector3(100.0, 1.0, 12.0))
    walls[#walls + 1] = Occluder.CreateBox(Vector3(x, y - 50.0, z), Vector3(100.0, 1.0, 12.0))
    walls[#walls + 1] = Occluder.CreateBox(Vector3(x + 50.0, y, z), Vector3(100.0, 1.0, 12.0), { heading = 90.0 })
    walls[#walls + 1] = Occluder.CreateBox(Vector3(x - 50.0, y, z), Vector3(100.0, 1.0, 12.0), { heading = 90.0 })
end

buildArena(Vector3(-990.0, -2700.0, 25.0))
```

A box blocks sight in every routing bucket unless you give it one (`{ bucket = 3 }`). It is your
resource's: `Occluder.All()` lists only yours, and they all go when the resource stops. Keep a
box inside its wall: a box that sticks out past a corner hides someone who could be seen, and a
box over a door hides whoever stands in it.

Boxes also count for hits and explosions: with the owner's `hit_cover` setting, a hit no line
from round the shooter could have made past the boxes is logged or refused (see
[Fights](fights.md#cover)), and an explosion does not hurt a player a box shields.

## What is heard is shown

A player who fires is shown to everyone within 250 m for a moment after each shot, behind walls
too: their game makes the sound of the shot from the shooter. A vehicle whose engine runs while
it moves is shown within 70 m, one sounding its horn or siren within 150 m. These ranges are
fixed; you can change how far a weapon is heard, for one with a suppressor or a loud one:

```lua
Fight.SetWeaponLoudness('WEAPONSPEC_PISTOL_SERVICE_DEFAULT', 60)
print(Fight.GetWeaponLoudness('WEAPONSPEC_PISTOL_SERVICE_DEFAULT'))
```

A voice behind a wall is heard from where its speaker stands, without the speaker being drawn.

## Marking who is shown

Some things must be seen through walls, and some never:

```lua
-- The flag carrier is seen by everyone in range.
local function tookFlag(player)
    player:SetAlwaysShown(true)
end

-- Team-mates see each other through walls.
local function sameTeam(a, b)
    a:SetShownTo(b, true)
    b:SetShownTo(a, true)
end

-- A hidden role: never sent to the hunter's game.
local function hide(prey, hunter)
    prey:SetShownTo(hunter, false)
end

-- An admin sees everything in range.
local function watch(admin)
    admin:SetSeesAll(true)
end
```

- [`entity:SetAlwaysShown(true)`](ref:method/Entity:SetAlwaysShown) and
  [`player:SetAlwaysShown(true)`](ref:method/Player:SetAlwaysShown): sent to every game in range
  whatever stands between.
- [`player:SetShownTo(viewer, true|false|nil)`](ref:method/Player:SetShownTo): always shown to
  that viewer, never sent to their game, or back to sight.
- [`player:SetSeesAll(true)`](ref:method/Player:SetSeesAll): this player's game is sent
  everything in range.

Each mark is your resource's, and goes when it lets go (`false` or `nil`), when it stops, or
when the player leaves. Range and routing buckets still count: a mark never sends a player in
another bucket or out of range.

A [spectator](players.md#spectating) is judged from their camera: one who follows a player is
sent what that player is sent, with that player's marks, and the one followed is always shown.

## Don't send what the server hides

The server keeps out of a game only what it sends itself. What your resource sends is its own:
an event with another player's position, a blip on a player, a page that lists where everyone
is. Send those only for what the player can see:

```lua
local function tellNearby(player, others)
    for _, other in ipairs(others) do
        if player:CanSee(other) then
            Nui.Send(player, { ping = other.Id, at = other:GetPosition() })
        end
    end
end

Command.Register('radar', function(player)
    if not player then return end
    tellNearby(player, Player.All())
end)
```

[`player:CanSee(target)`](ref:method/Player:CanSee) is whether the server sends that player or
entity to this player's game now: false out of range, in another bucket or behind a box.
