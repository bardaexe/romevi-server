---
title: Visibility
description: Boxes that block sight, marking who is always or never shown, asking whether a player can see something before you send it, and hearing who comes into view.
audience: developers
order: 31
section: The shared world
---

# Visibility

The server does not send a player's game what that player cannot see: a player or an entity
behind a wall is left out of their game's view, as one far away is. A cheat that draws through
walls then has nothing to draw. What blocks sight are boxes: the server owner's (`occluder` in
`server.toml`) and your resource's ([`Occluder`](ref:class/Occluder)). Without boxes nothing is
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
it moves is shown within 70 m, one sounding its horn or siren within 150 m (a siren whose sound
the driver switched off, with its lights on, is not heard). These ranges are fixed; you can change how far a weapon is heard, for one with a suppressor or a loud one:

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
- [`entity:SetShownTo(viewer, true|false|nil)`](ref:method/Entity:SetShownTo): the same for a vehicle,
  a ped or an object. With `entity:SetHidden(true)` and `SetShownTo(player, true)`, only that player
  sees it.
- [`player:SetShownTo(viewer, true|false|nil)`](ref:method/Player:SetShownTo): always shown to
  that viewer, never sent to their game, or back to sight.
- [`player:SetSeesAll(true)`](ref:method/Player:SetSeesAll): this player's game is sent
  everything in range.

Each mark is your resource's, and goes when it lets go (`false` or `nil`), when it stops, or
when the player leaves. Range and routing buckets still count: a mark never sends a player in
another bucket or out of range.

A [spectator](players.md#spectating) is judged from their camera: one who follows a player is
sent what that player is sent, with that player's marks, and the one followed is always shown.

## Hiding a player or an entity from everyone

A native that makes a body invisible hides nothing from a cheat: the game still receives the
player. Hiding is the server's: a hidden player or entity is sent to no game.

| Method | Returns | Meaning |
| --- | --- | --- |
| [`player:SetHidden(hidden)`](ref:method/Player:SetHidden), [`entity:SetHidden(hidden)`](ref:method/Entity:SetHidden) | `boolean, reason?` | `true`: sent to no game, whatever the distance and whatever stands between. `false`: your resource lets go. `gone` when the player left or the entity is gone. |
| [`player:IsHidden()`](ref:method/Player:IsHidden), [`entity:IsHidden()`](ref:method/Entity:IsHidden) | `boolean` | Whether any resource hides it. |

```lua
-- An admin hides, and the other admins still see them.
Command.Register('vanish', function(admin)
    if not admin then return end
    admin:SetHidden(not admin:IsHidden())
    admin:SetSeesAll(admin:IsHidden())
    return admin:IsHidden() and 'Hidden: only admins who see all see you' or 'Everyone sees you again'
end, { restricted = true })
```

- **Who still sees it**: a viewer who sees all (`SetSeesAll(true)`), and a viewer a player is
  shown to by name (`player:SetShownTo(viewer, true)`). `SetShownTo(viewer, false)` is still
  never. `SetAlwaysShown` does not show what is hidden.
- **Their own game does not change**: a hidden player sees their own body, and has the vehicle
  they drive or sit in.
- **It holds** until every resource that hid it lets go or stops, or the player leaves.
- **A vehicle is not hidden with its driver**: it drives on with nobody seen in it. Hide the
  vehicle too.
- **A hidden vehicle, ped or object** is simulated by no game that is not shown it. With nobody
  else near, it stays where it is until it is shown again.
- **What stays**: a hidden player's name and id in the player list, their voice (whoever is near
  hears it, and from where), and what your resources send themselves, such as a blip on them.
  Ask `player:CanSee(target)` first: it answers false for a hidden target.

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
entity to this player's game now: false out of range, in another bucket, behind a box or hidden.

## Hearing who comes into view

[`Player.OnSightGained`](ref:hook/Player.OnSightGained) is heard when the server starts sending
one player to another player's game, and [`Player.OnSightLost`](ref:hook/Player.OnSightLost)
when it stops: the other came into range or out of it, came round a box or went behind one,
moved to another bucket, or was hidden or shown. The handler gets `fn(viewer, target)`, both
players.

- **Each direction is its own.** `viewer` seeing `target` says nothing of `target` seeing
  `viewer`: two players who walk into each other's range make two events.
- **Players only.** For an entity, ask [`player:CanSee(entity)`](ref:method/Player:CanSee).
- **Looked at four times a second**, and only while a running resource listens to either hook:
  a server whose resources don't listen does no work for them. A player who came and went
  between two looks is not told.
- **The first look fires nothing.** When the first handler appears, the server notes who is in
  view and tells only what changes after. A resource that needs the start reads it itself with
  [`Player.All()`](ref:function/Player.All) and `CanSee`.
- **No event when a player leaves the server**, for them or for whoever saw them:
  [`Player.OnLeft`](ref:hook/Player.OnLeft) is heard instead.

```lua
local inSight = {}

-- The first look fires nothing: start from who is in view already.
for _, viewer in ipairs(Player.All()) do
    inSight[viewer.Id] = {}
    for _, target in ipairs(Player.All()) do
        if target ~= viewer and viewer:CanSee(target) then
            inSight[viewer.Id][target.Id] = true
        end
    end
end

Player.OnSightGained(function(viewer, target)
    inSight[viewer.Id] = inSight[viewer.Id] or {}
    inSight[viewer.Id][target.Id] = true
end)

Player.OnSightLost(function(viewer, target)
    if inSight[viewer.Id] then inSight[viewer.Id][target.Id] = nil end
end)

Player.OnLeft(function(player)
    inSight[player.Id] = nil
    for _, seen in pairs(inSight) do seen[player.Id] = nil end
end)
```
