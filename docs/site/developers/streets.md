---
title: Shared streets
description: How the pedestrians and traffic every player sees are shared, how a resource keeps models out or places clear with Streets, and how a routing bucket turns its streets off.
audience: developers
order: 23
section: The shared world
---

# Shared streets

Every player sees the same pedestrians and traffic. They come from the players' own games: each
game's population makes them, and the server shares them, so two players standing together see
one crowd, not two. The owner sets how busy the streets are in `server.toml`; a resource decides
what may come in with the [`Streets`](ref:class/Streets) group and, per routing bucket, with
[`Bucket`](ref:class/Bucket).

Each player's game reads its own lists of pedestrians and cars from memory, checks every entry,
and does nothing with a list that does not add up. It only ever deals with what the game made for
its streets: never a player, a copy of a shared entity, the player's own car, or anything a
resource or the server made. This has **not been tried in the game yet**: the reading, which
entries count as the game's own, and how the deletions look.

## How it works

- The map is cut into squares of 128 m (cells). Every cell within 160 m of a player has one
  player whose game **populates** it. A game shows the copies of what that game shares in its
  cells, and removes what its own population makes there once those copies have arrived: once a
  copy of the same sort (a pedestrian, a car that drives, a parked car) is in that cell, or after
  10 seconds at most. A street does not empty while the copies are on their way.
- A game **proposes** what its population made in its own cells. The server takes it unless it
  is a double, the cell or the game is full, the server holds 2048 street entities already (half
  of the world's 4096, so resources keep room), or a resource refuses it.
- Cars come with everyone in their seats: the driver and every passenger. Parked and empty cars
  are shared too, with limits of their own, so a car park does not crowd the traffic out.
- A car that moves with nobody at its wheel is never shared: it is the game's traffic before it
  got its driver. The game's own population takes such a car away; it is never removed by force,
  as that could crash the game while someone is about to get in.
- When the game simulating a pedestrian or car loses it (the game removed it, or could not make
  it), another game near it takes it over, never straight back to a game that lost it in the last
  30 seconds. One that no other game near can take leaves the world.
- A car another game takes over drives on at about the speed it had, up to about 120 km/h, so
  traffic on a fast road does not brake at the handover. Once it has gone slower than about
  50 km/h for 5 seconds (it left the fast road, or waits in a queue), it drives at the ordinary
  town speed again. Whether this keeps traffic smooth is **not tried in the game yet**.
- People in a car count with the car: a cell's and a game's pedestrian limits count pedestrians
  on foot, so a full bus is taken whole. Only the server's 2048 counts everyone.
- One of them leaves the world 5 seconds after no player is within 250 m (pedestrians) or 300 m
  (cars). A dead pedestrian or a wreck stays for
  [`ped_dead_remove_seconds`](ref:setting/ped_dead_remove_seconds).
- A pedestrian's outfit, and a car's dirt and plate, go with them: the other players' games
  dress their copies the same (a car's dirt and plate as any shared car's, see
  [Vehicles](vehicles.md#plates)). A car's colours, and a pedestrian's other looks, are each
  game's own for now. Whether outfits carry over is **not tried in the game yet**.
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

The people and cars of one of the game's own [street events](world-events.md) belong to that event
while it runs. When it ends they join the streets where they stand: from then on
[`entity:IsFromStreets()`](ref:method/Entity:IsFromStreets) is true for them, and they go once
nobody is near. `Streets.OnProposed` is not asked about them.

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

## Keeping a place clear

[`Streets.AddClearZone(name, zone)`](ref:function/Streets.AddClearZone) keeps a place free of the
game's own pedestrians in every player's game: a market square, a stage, the yard of a base.

```lua
Streets.AddClearZone('market', { center = Vector3(-990.0, -2700.0, 20.0), radius = 40.0 })
Streets.AddClearZone('hall', {
    low = Vector3(-1010.0, -2710.0, 15.0),
    high = Vector3(-980.0, -2690.0, 30.0),
})
```

- A place is a [`ClearZone`](ref:shape/ClearZone): a circle over the ground (`center` and
  `radius`, up to 500 m), which counts at every height unless you give it a `floor` or a
  `ceiling`, or a box from its `low` corner to its `high` corner (each side up to 1000 m). Its
  edges count as inside.
- Three things keep it clear. No game may bring a new pedestrian on foot there into the shared
  streets (it is refused as a resource's refusal, and its game deletes it). One of the streets'
  own that walks in leaves the world. And every player's game is told the places, and deletes the
  pedestrians on foot its own population makes in them, whether the streets are shared or not.
- Only the game's own pedestrians on foot go. Players, peds a resource made, the people of a
  [street event](world-events.md), and anyone in a vehicle, drivers and passengers, are never
  removed, and neither are cars.
- A place counts in every routing bucket.
- The same name again replaces the place. The places are your resource's own: another resource
  may have one of the same name. They go when your resource stops.
- The server keeps at most 64 places for all resources together.
  `Streets.AddClearZone` raises when the zone is neither shape, is too large or off the map, or
  the server keeps 64 already.
- [`Streets.RemoveClearZone(name)`](ref:function/Streets.RemoveClearZone) takes a place back and
  returns whether it was there;
  [`Streets.GetClearZones()`](ref:function/Streets.GetClearZones) gives your resource's places by
  name.

```lua
for name, zone in pairs(Streets.GetClearZones()) do
    print(name, zone.center or zone.low, zone.radius)
end
```

This has **not been tried in the game yet**: whether a game deletes its own pedestrians cleanly
in a place, how it looks when they vanish at a place's edge, and whether the game keeps making
new ones there that are deleted again.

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
  | `parked` | For a car: `true` when nobody is in it, its engine is off and it is at rest. `nil` for a pedestrian. |
  | `seat` | For someone in a car of the same proposal: the seat, `-1` the driver's and `0` and up the passengers'. `nil` on foot, and for a car. |

  ```lua
  Streets.OnProposed(function(player, proposal)
      if proposal.parked then return false end
      if proposal.seat == -1 then print(player.Name, 'brings a driver') end
  end)
  ```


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
| [`bucket:SetPopulationEnabled(enabled)`](ref:method/Bucket:SetPopulationEnabled) | Whether its players' streets have the game's own traffic and pedestrians. On in every bucket until a resource turns it off; turned off, the cars and pedestrians of its streets leave the world at once, its players' games make none, and each removes what its own streets had made. Nothing a resource or the server made is removed. |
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

The owner sets these in `server.toml` (see [Population](../owners/server-toml.md#population)). A
resource reads them with [`Server.GetSetting`](ref:function/Server.GetSetting), which gives the
value the server uses:

| Setting | Meaning | Default |
| --- | --- | --- |
| [`population_crowd`](ref:setting/population_crowd) | How many pedestrians the streets have: 1 is the game's own density, 0 none. | 1 |
| [`population_traffic`](ref:setting/population_traffic) | How many cars the streets have: 1 is the game's own density, 0 none. | 1 |
| [`street_cell_peds`](ref:setting/street_cell_peds) | The pedestrians a 128 m cell holds, scaled by `population_crowd`. | 12 |
| [`street_cell_vehicles`](ref:setting/street_cell_vehicles) | The cars that drive a cell holds, scaled by `population_traffic`. | 8 |
| [`street_cell_parked`](ref:setting/street_cell_parked) | The parked cars a cell holds, apart from the traffic, scaled by `population_traffic`. | 16 |
| [`street_player_peds`](ref:setting/street_player_peds) | How many pedestrians one player's game simulates at most. | 48 |
| [`street_player_vehicles`](ref:setting/street_player_vehicles) | How many cars that drive one player's game simulates at most. | 32 |
| [`street_player_parked`](ref:setting/street_player_parked) | How many parked cars one player's game simulates at most. | 64 |
| [`ped_dead_remove_seconds`](ref:setting/ped_dead_remove_seconds) | How long a dead pedestrian or a street wreck stays; 0 for ever. | 60 |

With `street_cell_peds` and `street_cell_vehicles` both at 0 the streets are not shared (parked
cars neither): each game's streets are its own, whatever a resource does to a routing bucket. A
routing bucket with its population off still has empty streets.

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
settings that control them: see [Population](../owners/server-toml.md#population).
