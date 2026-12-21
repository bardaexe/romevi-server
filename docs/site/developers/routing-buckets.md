---
title: Routing buckets
description: Worlds side by side on one server with the Bucket class. Moving players and entities, each bucket's streets, time and weather, and closing buckets.
audience: developers
order: 24
section: The shared world
---

# Routing buckets

A routing bucket is a separate copy of the world on the same server. Players in different buckets
do not see, hear, hit or meet each other, even standing at the same place, and each bucket has its
own vehicles, peds, objects, street population, time and weather. Use them for matches, instances,
apartments, tutorials, or anything that must not meet the rest of the server.

A [`Bucket`](ref:class/Bucket) object stands for one. Routing buckets are built on the server and
in the game client, and **not tried in the game yet**.

## Bucket 0 and the others

- **Bucket 0** is the default world. Every player starts there, every entity a resource creates is
  there, and it never closes. Its time and weather are the server's
  ([`world_weather`](ref:setting/world_weather) in [server.cfg](../owners/server-cfg.md)).
- **Any other bucket** is a number from 1 to 4294967295. It needs no creating: it opens as soon as
  a player or an entity is put in it, or one of its settings is set. It starts with bucket 0's
  time and weather of that moment, and keeps its own from then on: its clock runs as the server's
  does, until it is set or frozen.

| Find | Returns |
| --- | --- |
| [`Bucket.Get(number)`](ref:function/Bucket.Get) | The bucket with this number. Always an object, and the same object for a number every time, before the bucket opens and after it closed. A number below 0 or above 4294967295 is an error. |
| [`Bucket.All()`](ref:function/Bucket.All) | The open buckets, by number: bucket 0 first. |
| [`bucket.Id`](ref:property/Bucket.Id) | A bucket's number. |
| [`bucket:IsOpen()`](ref:method/Bucket:IsOpen) | Whether it holds anything or has settings. Bucket 0 always is. |
| [`bucket:GetPlayers()`](ref:method/Bucket:GetPlayers) | The players in it, by id. |

Wherever a bucket is asked for, its number works too, and `tostring(bucket)` gives `Bucket 3`.

```lua
Command.Register('buckets', function()
    for _, bucket in ipairs(Bucket.All()) do
        print(bucket, #bucket:GetPlayers(), 'players', bucket:GetTime())
    end
end)
```

## Moving players and entities

[`player:SetBucket(bucket)`](ref:method/Player:SetBucket) moves a player, and
[`entity:SetBucket(bucket)`](ref:method/Entity:SetBucket) a vehicle, ped or object.
[`player:GetBucket()`](ref:method/Player:GetBucket) and [`entity:GetBucket()`](ref:method/Entity:GetBucket)
say where they are. Each setter takes a `Bucket` or its number and returns `true`, or `false` and
[`'gone'`](ref:reason/gone).

When a player is moved:

- They get out of the seat they had: the vehicle stays in the old bucket. To take it along, move it
  too and seat them again.
- What their game simulated goes to other games of the old bucket; a burn ends.
- Their game drops the old bucket's players and entities, the cars they drove in from traffic with
  them, and is sent the new bucket's time, weather and population at once. The new bucket's
  players and entities come into view as anything in range does.

When an entity is moved, whoever sits in it gets out, and a game of the new bucket near it takes
its simulation up.

```lua
Command.Register('go', function(player, args)
    if not player then return end
    local vehicle = player:GetVehicle()
    local bucket = Bucket.Get(args[1])
    player:SetBucket(bucket)
    if vehicle then
        vehicle:SetBucket(bucket)
        player:PutInVehicle(vehicle)
    end
end, { params = { { name = 'bucket', type = 'integer' } } })
```

An entity a player's game brings in (a car they drive off in, their streets' population) is in that
player's bucket. One a resource creates is in bucket 0 until the resource moves it.

## A bucket's settings

| Method | What it does |
| --- | --- |
| [`bucket:SetPopulationEnabled(enabled)`](ref:method/Bucket:SetPopulationEnabled) | Whether its players' streets have the game's own traffic and pedestrians. On in every bucket until a resource turns it off; off, the bucket's street cars and pedestrians leave the world at once, its players' games make no more, and each removes what its own streets had already made. Only the game's own street population goes: never a player, a car a player drives, or anything a resource or the server made. This holds whether the owner shares the streets or not. |
| [`bucket:SetEntityLockdown(mode)`](ref:method/Bucket:SetEntityLockdown) | What its players' games may bring into the world. `'inactive'` (the default): cars they drive off in, and their streets' population. `'relaxed'`: their streets' population, but no car of their own. `'strict'`: neither; only what resources make. |
| [`bucket:GetWeather()`](ref:method/Bucket:GetWeather) | Its weather's hash; nil while the game chooses its own weather. For bucket 0, the server's. |
| [`bucket:SetWeather(weather, seconds)`](ref:method/Bucket:SetWeather) | Sets its weather, by name (`'CLEAR'`) or hash. Its players' games change to it at once, or over `seconds` (0 to 600; below). **Not bucket 0.** |
| [`bucket:GetTime()`](ref:method/Bucket:GetTime) | Its time of day: the hour (0 to 23) and the minute (0 to 59). For bucket 0, the server's. |
| [`bucket:SetTime(hour, minute)`](ref:method/Bucket:SetTime) | Sets its time of day; its clock goes on from there unless it is frozen. **Not bucket 0.** |
| [`bucket:SetTimeFrozen(frozen)`](ref:method/Bucket:SetTimeFrozen) | Stops its clock where it is (`true`), or starts it again (`false`). **Not bucket 0.** |
| [`bucket:SetGameSystem(name, enabled?)`](ref:method/Bucket:SetGameSystem) | Turns a game system or kind of place (`phone`, `atms`, ...) on or off in every game of the bucket; a player's own rule wins over it. See [Game systems per player and bucket](game-systems.md). |
| [`bucket:SetGameSystem(name, enabled?)`](ref:method/Bucket:SetGameSystem) | Turns a game system or kind of place (`phone`, `atms`, ...) on or off in every game of the bucket; a player's own rule wins over it. See [Game systems per player and bucket](game-systems.md). |
| [`bucket:Close()`](ref:method/Bucket:Close) | Closes it now (below); returns whether it was open. **Not bucket 0.** |

The setters return `true`. Bucket 0's time and weather are the server's: calling a method marked
"not bucket 0" on bucket 0 is a mistake in the script, and raises.

```lua
local nextMatch = 100

Command.Register('match', function(player)
    if not player then return end
    local bucket = Bucket.Get(nextMatch)
    nextMatch = nextMatch + 1
    bucket:SetPopulationEnabled(false)
    bucket:SetEntityLockdown('strict')
    bucket:SetTime(22, 0)
    bucket:SetTimeFrozen(true)
    player:SetBucket(bucket)
end)
```

```lua
Command.Register('sunny', function(player)
    if not player then return end
    local bucket = player:GetBucket()
    if bucket.Id == 0 then return end
    bucket:SetWeather('CLEAR')
    print(bucket, 'has weather', bucket:GetWeather())
end)
```

### Changing the weather over a while

`bucket:SetWeather(weather, seconds)` lets the weather come in over `seconds` instead of at once:
the players' games show both weathers, the new one more and more, until only it is left. Rain
starts as a few clouds and a drizzle; a storm clears slowly. Left out, `seconds` is the server's
[`weather_change_seconds`](ref:setting/weather_change_seconds) (0, at once, unless the owner set
it), so an owner can make every resource's changes gradual without changing the resources.

- The bucket's weather is the new one at once: `bucket:GetWeather()` gives it while the change
  is still under way.
- A player who joins the bucket, or reconnects, during the change sees it from where it has got to.
- Another change while one is under way starts from the weather that shows most at that moment
  (the old one in the first half, the new one after).
- A change to or from the game's own weather (`GetWeather` nil) is always at once.

```lua
-- Rain that comes in over two minutes, and clears over five ten minutes later.
Command.Register('storm', function(player)
    if not player then return end
    local bucket = player:GetBucket()
    if bucket.Id == 0 then return end
    bucket:SetWeather('RAIN', 120)
    Timer.After(10 * 60 * 1000, function()
        bucket:SetWeather('CLEAR', 300)
    end)
end)
```

## Closing

A bucket other than 0 closes:

- when a resource calls [`bucket:Close()`](ref:method/Bucket:Close);
- on its own, when no player has been in it for
  [`routing_bucket_idle_seconds`](ref:setting/routing_bucket_idle_seconds): 300 s unless the
  owner sets it, and `0` means only resources close buckets.

A resource stopping closes none. Closing moves its players to bucket 0 at once (they leave the
vehicles they sit in), takes its vehicles, peds and objects out of the world
([`Entity.OnRemoved`](ref:hook/Entity.OnRemoved) with the reason `'bucket-closed'`), and forgets its
population, lockdown, time, weather and game systems: if it opens again, it starts anew. Then
[`Bucket.OnClosed`](ref:hook/Bucket.OnClosed) is heard; by then its players are in bucket 0 and its
entities are gone. The `Bucket` object stays the same.

```lua
Bucket.OnClosed(function(bucket)
    print(bucket, 'closed')
end)
```

**An empty bucket's entities are deleted when it closes.** A resource that keeps entities in a
bucket nobody is in, for later, must keep a player in it, ask the server's owner for
`set routing_bucket_idle_seconds 0`, or keep them in bucket 0. A script reads the setting with
[`Server.GetSetting`](ref:function/Server.GetSetting):

```lua
local idle = Server.GetSetting('routing_bucket_idle_seconds', 300)
print('An empty bucket closes after', idle, 'seconds')
```

## What is separate, and what is not

| | In each bucket |
| --- | --- |
| Players | A game is sent only the players of its bucket |
| Voice | Players hear only those near them in their bucket; a [voice channel](voice.md#channels) reaches every bucket |
| Vehicles, peds, objects, pickups | Seen, simulated, sat in and taken only by the bucket's players |
| Street population | Each bucket's own pedestrians and traffic, on unless turned off |
| Time and weather | Each bucket's own (bucket 0's are the server's); the server sends each game its bucket's |
| Game systems | The owner's, with the bucket's own rules laid over them, and each player's over those |
| Hits, explosions, fire, projectiles | Reach only the bucket they happen in |
| Peds' targets | A ped fights or follows only someone of its bucket |

What would cross buckets is refused with the reason [`'bucket'`](ref:reason/bucket):
[`player:PutInVehicle`](ref:method/Player:PutInVehicle) and
[`ped:PutInVehicle`](ref:method/Ped:PutInVehicle) into a vehicle of another bucket, and a ped's
orders toward someone of another bucket ([`ped:EnterVehicle`](ref:method/Ped:EnterVehicle),
[`ped:Follow`](ref:method/Ped:Follow), [`ped:FollowAtOffset`](ref:method/Ped:FollowAtOffset),
[`ped:Attack`](ref:method/Ped:Attack)).

A resource is in no bucket: its scripts see and change every bucket. [`Player.All()`](ref:function/Player.All)
lists the players of every bucket, and hooks are heard for what happens in any of them.
