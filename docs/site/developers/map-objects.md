---
title: Broken and looted map objects
description: The map's own objects (display cases, tills) that players break or loot, shared with every player near them, and what resources read, set and put back.
audience: developers
order: 21
section: The shared world
---

# Broken and looted map objects

A map object is one of the game's own objects of the map: a display case in a shop, a till, a
stand. The server did not create it and it is not an [entity](peds-and-objects.md); every game
loads its own copy when the player comes near. When a player smashes a case or empties a till,
the other players near that place see it broken and empty too, and cannot loot it again. A
player who walks in later finds it as it was left.

The server keeps what was broken or looted, and nothing else: an object it does not hold is as
the map has it. Resources read that list, change it, and hear each change.

None of this has been tried in the game yet.

## What is shared

| State | What players see |
| --- | --- |
| `broken` | The object's breakable parts are broken (a case's glass top), in every game near it |
| `looted` | The object is empty: no game near it offers it to be looted again |
| both false | Whole and full, as the map has it (the server holds nothing for it) |

An object is named by its model and the place it stands at. A player's game reports an object
it saw turn broken or looted within 60 m of that player; the server holds it and tells every
game within 150 m, and every game that comes that near later. What moves after that (a stand
knocked over) stays where each game's physics left it: only the two states are shared.

## Reading and changing the state

[`World.GetMapObjects`](ref:function/World.GetMapObjects) lists what the server holds around a
place, nearest first:

```lua
Command.Register('broken', function(player)
    if not player then return end
    for _, object in ipairs(World.GetMapObjects(player:GetPosition(), 50)) do
        print(object.model, object.position, object.broken, object.looted)
    end
end)
```

[`World.SetMapObject`](ref:function/World.SetMapObject) gives one object a state, whether a
player touched it or not. The state you give replaces what the server held; both false puts the
object back:

```lua
Command.Register('empty', function(player)
    if not player then return end
    local nearest = World.GetMapObjects(player:GetPosition(), 10)[1]
    if nearest then
        -- Broken already; now empty too.
        World.SetMapObject(nearest.model, nearest.position, { broken = nearest.broken, looted = true })
    end
end)
```

The model is a model's name or its key, as everywhere in the API.

[`World.ResetMapObjects`](ref:function/World.ResetMapObjects) puts back every held object within
a radius, or every one of the bucket with no position and radius, and says how many:

```lua
Command.Register('reopen', function(player)
    if not player then return end
    local count = World.ResetMapObjects(player:GetPosition(), 30)
    print(count .. ' objects put back')
end)
```

## Hearing a change

[`World.OnMapObjectChanged`](ref:hook/World.OnMapObjectChanged) is heard for every change: a
player's report (with that player), a resource's call, a reset and the timer (without a player).
An object with both states false was put back.

A robbery in a few lines: the player who empties a case is paid, and the shop is whole again ten
minutes later.

```lua
World.OnMapObjectChanged(function(object, player)
    if not object.looted or not player then return end
    player:AddCash(250)
    Timer.After(10 * 60 * 1000, function()
        World.ResetMapObjects(object.position, 20, { bucket = object.bucket })
    end)
end)
```

## Buckets

Each [routing bucket](routing-buckets.md) has its own map objects: a case broken in bucket 2 is
whole in bucket 0. The functions take `{ bucket = n }` as their last argument (bucket 0 without
it), and the hook names the bucket. A player who moves to another bucket sees that bucket's
objects.

## Limits

| What | Limit |
| --- | --- |
| Objects held | 4096 a bucket; past that the oldest is put back |
| How long one is held | `map_object_reset_seconds` (30 minutes unless the server sets it; 0 keeps them until a reset or a restart) |
| A player's reports | 8 a second, up to 32 at once; more are dropped |
| `GetMapObjects` and `ResetMapObjects` radius | up to 500 m |

A server restart puts every object back. Doors of the map are not map objects: the
[`Door`](ref:class/Door) class keeps them locked, or holds them open. A map of a resource's own,
far from the game's world, is in [Custom assets](custom-assets.md#maps-far-from-the-games-own-world).
