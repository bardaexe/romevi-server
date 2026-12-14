---
title: Shared streets
description: How the pedestrians and traffic every player sees are shared, how a resource keeps models or places clear with Streets, and how a routing bucket turns its streets off.
audience: developers
order: 22
section: The shared world
---

# Shared streets

Every player sees the same pedestrians and traffic. They come from the players' own games: each
game's population makes them, and the server shares them, so two players standing together see
one crowd, not two. The owner sets how busy the streets are in `server.cfg`; a resource decides
what may come in with the [`Streets`](ref:class/Streets) group and, per routing bucket, with
[`Bucket`](ref:class/Bucket).

How the game is asked for its pedestrians and cars, and how the deletions look, have not been
tried in the game yet.

## How it works

- The map is cut into squares of 128 m (cells). Every cell within 160 m of a player has one
  player whose game **populates** it. A game deletes what its own population makes in cells
  another game populates, and shows that game's instead.
- A game **proposes** what its population made in its own cells. The server takes it unless it
  is a double, the cell or the game is full, the server holds 2048 street entities already (half
  of the world's 4096, so resources keep room), or a resource refuses it.
- Cars come with their drivers.
- One of them leaves the world 5 seconds after no player is within 250 m (pedestrians) or 300 m
  (cars). A dead pedestrian or a wreck stays for
  [`ped_dead_remove_seconds`](ref:setting/ped_dead_remove_seconds).
- A player who takes a street car's wheel pulls its driver out, and the car becomes theirs, as
  one they brought in (see [Vehicles](vehicles.md)).
- Each routing bucket has its own cells, populated by its own players, and its own street
  entities.

Street entities are entities like the others: a car is a [`Vehicle`](ref:class/Vehicle), a
pedestrian a [`Ped`](ref:class/Ped). [`entity:IsFromStreets()`](ref:method/Entity:IsFromStreets)
is true for them, and [`entity:GetCreator()`](ref:method/Entity:GetCreator) is nil. Resources
hear of one when a player deals with it (a seat, a death, a wreck), not of each one's coming and
going: there are many.

```lua
Ped.OnDied(function(ped, death)
    if ped:IsFromStreets() and death.killer then
        print(death.killer, 'killed a pedestrian of the streets')
    end
end)
```

## Keeping a model out

[`Streets.SetModelAllowed(model, allowed)`](ref:function/Streets.SetModelAllowed) keeps a model
out of the shared streets, or lets it back in. `model` is the model's name or its 64-bit key
([`Hash.Model(name)`](ref:function/Hash.Model)).

```lua
Command.Register('airbuses', function(player, args)
    local allowed = args[1] == 'on'
    Streets.SetModelAllowed('airbus', allowed)
    print('airbuses in the streets:', allowed)
end, { restricted = true, params = { { name = 'state', choices = { 'on', 'off' } } } })
```

- Any resource keeping a model out keeps it out. A model this resource kept out comes back when
  it stops.
- It is checked at once, without running Lua: it costs nothing.

## Deciding each proposal

For a rule a list of models cannot say, register
[`Streets.OnProposed(fn)`](ref:hook/Streets.OnProposed). It is a hook that asks: a handler that
returns `false` keeps the proposal out, and any other result lets it in.

```lua
Streets.OnProposed(function(player, proposal)
    local nearSpawn = proposal.position:Distance(Vector3(-990.0, -2700.0, 20.0)) < 30.0
    if proposal.kind == 'vehicle' and nearSpawn then
        return false
    end
end)
```

- The handler gets the player whose game proposes it and a
  [`StreetProposal`](ref:shape/StreetProposal):

  | Field | Meaning |
  | --- | --- |
  | `model` | The model's 64-bit key: compare it with `Hash.Model(name)`. |
  | `kind` | `'vehicle'` or `'ped'`. |
  | `position` | Where it is: a `Vector3`. |

- It is asked for each pedestrian and car a game proposes, unless its model is kept out already.
- **A car kept out takes its driver and passengers with it, and a driver or passenger kept out
  takes the car.**
- The proposing game deletes what was kept out, so nobody sees it.
- One `false` is enough, and every handler still runs. The answer is what the handler returns
  before it first waits: a handler that waits first has let it in.
- The proposal is put to the resources only while one has a handler. It comes for every
  proposal, so keep the handler short, and leave it out when `Streets.SetModelAllowed` is
  enough.

## Per routing bucket

A routing bucket can turn its streets off, or keep its players' games from bringing anything in
(see [Routing buckets](routing-buckets.md)):

| Method | Meaning |
| --- | --- |
| [`bucket:SetPopulationEnabled(enabled)`](ref:method/Bucket:SetPopulationEnabled) | Whether its players' streets have the game's own traffic and pedestrians. On in every bucket until a resource turns it off; turned off, the cars and pedestrians of its streets leave the world at once. |
| [`bucket:SetEntityLockdown(mode)`](ref:method/Bucket:SetEntityLockdown) | What its players' games may bring into the world: `'inactive'` (the default) cars they drive off in and their streets' population; `'relaxed'` their streets' population but no car of their own; `'strict'` neither, only what resources make. A bucket in `'strict'` lockdown takes no proposal. |

```lua
local race = Bucket.Get(5)
race:SetPopulationEnabled(false)
race:SetEntityLockdown('strict')

Command.Register('race', function(player)
    if not player then return end
    player:SetBucket(race)
end)
```

## The owner's settings

The owner sets these in `server.cfg` (see [Population](../owners/server-cfg.md#population)). A
resource reads them with [`Server.GetSetting`](ref:function/Server.GetSetting), which gives the
value the server uses:

| Setting | Meaning | Default |
| --- | --- | --- |
| [`population_crowd`](ref:setting/population_crowd) | How many pedestrians the streets have: 1 is the game's own density, 0 none. | 1 |
| [`population_traffic`](ref:setting/population_traffic) | How many cars the streets have: 1 is the game's own density, 0 none. | 1 |
| [`street_cell_peds`](ref:setting/street_cell_peds) | The pedestrians a 128 m cell holds, scaled by `population_crowd`. | 12 |
| [`street_cell_vehicles`](ref:setting/street_cell_vehicles) | The cars a cell holds, scaled by `population_traffic`. | 8 |
| [`street_player_peds`](ref:setting/street_player_peds) | How many pedestrians one player's game simulates at most. | 48 |
| [`street_player_vehicles`](ref:setting/street_player_vehicles) | How many cars one player's game simulates at most. | 32 |
| [`ped_dead_remove_seconds`](ref:setting/ped_dead_remove_seconds) | How long a dead pedestrian or a street wreck stays; 0 for ever. | 60 |

With both cell limits at 0 the streets are not shared: each game's streets are its own.

```lua
Command.Register('density', function()
    local crowd = Server.GetSetting('population_crowd', 1.0)
    local traffic = Server.GetSetting('population_traffic', 1.0)
    print('pedestrians', crowd, 'traffic', traffic)
end)
```

## What it costs

Street sharing is the most network-heavy part of the server: what one player receives levels off
near 22 KB/s however many players are near. The owners' guide has the measured costs and the
settings that control them: see [Population](../owners/server-cfg.md#population).
