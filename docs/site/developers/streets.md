---
title: Shared streets
description: How the pedestrians and traffic every player sees are shared, and how a resource keeps models or places clear.
audience: developers
order: 15
section: The shared world
---

# Shared streets

Every player sees the same pedestrians and traffic. They come from the players' own games: each
game's population makes them, and the server shares them, so two players standing together see
one crowd, not two. The owner sets how busy the streets are in `server.cfg`
(see [Population](../owners/server-cfg.md#population)).

How the game is asked for its pedestrians and cars, and how the deletions look, are **not tried
in the game yet**.

## How it works

- The map is cut into squares of 128 m (cells). Every cell within 160 m of a player has one
  player whose game **populates** it. A game deletes what its own population makes in cells
  another game populates, and shows that game's instead.
- A game **proposes** what its population made in its own cells. The server takes it unless it
  is a double, the cell or the game is full, the server holds 2048 street entities already, or a
  resource refuses it.
- Cars come with their drivers.
- One of them leaves the world 5 seconds after no player is within 250 m (pedestrians) or 300 m
  (cars). A dead pedestrian or a wreck stays for `ped_dead_remove_seconds`.
- A player who takes a street car's wheel pulls its driver out, and the car becomes theirs.

Resources hear of street entities only when a player deals with one (a seat, a death, a wreck),
not of their coming and going: there are many. [`GetEntityPopulationType(entity)`](ref:function/GetEntityPopulationType)
is `5` for one of them.

## Keeping a model out

[`SetStreetModelAllowed(model, allowed)`](ref:function/SetStreetModelAllowed) keeps a model out of
the streets, or lets it back:

```lua
-- A GTA VI model name, or its 64-bit key (GetModelKey(name)), as romevi:entityCreated,
-- romevi:streetEntity and GetEntityModel report it.
SetStreetModelAllowed('bus2', false)

AddEventHandler('romevi:streetEntity', function(entity)
    if entity.model == GetModelKey('airbus') then CancelEvent() end
end)
```

- The refusal lasts while the resource runs. Any resource refusing a model keeps it out.
- It is checked at once, without running Lua: it costs nothing.

## Finer rules: `romevi:streetEntity`

For a rule a model list cannot say, handle [`romevi:streetEntity`](ref:event/romevi:streetEntity)
and call `CancelEvent()`:

```lua
-- No traffic on the airfield. The corners are placeholders.
local AIRFIELD = { minX = 1000.0, maxX = 1600.0, minY = -3300.0, maxY = -2900.0 }

AddEventHandler('romevi:streetEntity', function(entity)
    local x, y = entity.position[1], entity.position[2]
    if entity.kind == 'vehicle'
        and x > AIRFIELD.minX and x < AIRFIELD.maxX
        and y > AIRFIELD.minY and y < AIRFIELD.maxY then
        CancelEvent()
    end
end)
```

- It is raised for each pedestrian and car a game proposes, unless its model is refused already.
  `source` is the player whose game proposed it.
- The data is `{model, kind, position}`: `kind` is `'ped'` or `'vehicle'`, and `position` is a
  list (`position[1]`, `position[2]`, `position[3]`).
- **A refused car takes its people with it, and a refused driver or passenger takes the car.**
- The proposing game deletes what was refused, so nobody sees it.
- It runs for every proposal, so keep the handler short. With no handler anywhere, the event is
  not raised at all: leave it out when `SetStreetModelAllowed` is enough.

## What it costs

Street sharing is the most network-heavy part of the server. The owners' guide has the
measured costs and the settings that control them: see [Population](../owners/server-cfg.md#population).
