---
title: Routing buckets
description: Worlds side by side on one server: putting players and entities in buckets, each bucket's streets, time and weather, and closing buckets.
audience: developers
order: 16
section: The shared world
---

# Routing buckets

A routing bucket is a world of its own on the same server. Players in different buckets do not
see, hear, hit or meet each other, even standing at the same place, and each bucket has its own
vehicles, peds, objects, street population, time and weather. Use them for matches, instances,
apartments, tutorials, or anything that must not meet the rest of the server.

Routing buckets are built on the server and in the game client, and **not tried in the game
yet**.

## Bucket 0 and the others

- **Bucket 0** is the default world. Every player starts there, every entity a resource creates
  is there, and it never closes. Its time and weather are the server's
  (`world_weather` in [server.cfg](../owners/server-cfg.md)).
- **Any other bucket** is a number from 1 to 4294967295. It opens as soon as a player or an
  entity is put in it, or a resource sets one of its settings. It starts with bucket 0's time
  and weather of that moment, and keeps its own from then on.
- A bucket closes when a resource deletes it
  ([`DeleteRoutingBucket`](ref:function/DeleteRoutingBucket)), or when no player has been in it
  for [`routing_bucket_idle_seconds`](ref:setting/routing_bucket_idle_seconds) (300 s unless the
  owner sets it; `0` means only resources close buckets). Closing sends its players to bucket
  0, takes its vehicles, peds and objects out of the world
  ([`romevi:entityRemoved`](ref:event/romevi:entityRemoved) with reason `bucket-closed`), and
  raises [`routingBucketClosed`](ref:event/routingBucketClosed).

## What is separate in each bucket

| | In a bucket |
| --- | --- |
| Players | A game is sent only the players of its bucket |
| Voice | Players hear only those near them in their bucket |
| Vehicles, peds, objects, pickups | Seen, simulated, sat in and taken only by the bucket's players |
| Street population | Each bucket's own pedestrians and traffic, on unless turned off |
| Time and weather | Each bucket's own (bucket 0's are the server's) |
| Hits, explosions, fire, projectiles | Reach only the bucket they happen in |
| Peds' targets | A ped fights or follows only someone of its bucket |

An entity a player's game brings in (a car they drive off in, their streets' population) is in
that player's bucket. One a resource creates is in bucket 0 until the resource moves it.

## Moving players and entities

```lua
-- A match of its own for the players named.
local nextMatch = 100

RegisterCommand('match', function(source, args)
    local bucket = nextMatch
    nextMatch = nextMatch + 1
    SetRoutingBucketPopulationEnabled(bucket, false)     -- empty streets
    SetRoutingBucketEntityLockdownMode(bucket, 'strict') -- only what this resource makes
    SetRoutingBucketTime(bucket, 22, 0)
    FreezeRoutingBucketTime(bucket, true)
    for _, id in ipairs({ source, table.unpack(args) }) do
        SetPlayerRoutingBucket(tonumber(id), bucket)
    end
end, true)

AddEventHandler('routingBucketClosed', function(bucket)
    print(('match %d is over'):format(bucket))
end)
```

When [`SetPlayerRoutingBucket`](ref:function/SetPlayerRoutingBucket) moves a player:

- They get out of the seat they had: the vehicle stays in the old bucket. To take it along,
  move it too ([`SetEntityRoutingBucket`](ref:function/SetEntityRoutingBucket)) and seat them
  again ([`SetPedIntoVehicle`](ref:function/SetPedIntoVehicle)).
- What their game simulated goes to other games of the old bucket; a burn ends.
- Their game drops the old bucket's players and entities, the cars they drove in from traffic
  with them, and is sent the new bucket's time, weather and population at once. The new
  bucket's players and entities come into view as anything in range does.

`SetEntityRoutingBucket` moves a vehicle, ped or object: whoever sits in it gets out, and a game
of the new bucket near it takes its simulation up. Given a player's id (a player's ped is the
player's id) it moves the player.

## A bucket's settings

| Function | What it does |
| --- | --- |
| [`SetRoutingBucketPopulationEnabled(bucket, on)`](ref:function/SetRoutingBucketPopulationEnabled) | Street pedestrians and traffic on (the default) or off. Off, the bucket's street entities leave at once |
| [`SetRoutingBucketEntityLockdownMode(bucket, mode)`](ref:function/SetRoutingBucketEntityLockdownMode) | `inactive` (the default): players bring cars and street population in. `relaxed`: street population only. `strict`: neither |
| [`SetRoutingBucketWeather(bucket, hash)`](ref:function/SetRoutingBucketWeather) | The bucket's weather, as `GetHashKey('CLEAR')` |
| [`SetRoutingBucketTime(bucket, hour, minute)`](ref:function/SetRoutingBucketTime) | The bucket's time of day; its clock runs 30 times real time |
| [`FreezeRoutingBucketTime(bucket, frozen)`](ref:function/FreezeRoutingBucketTime) | Stop the bucket's clock, or start it again |
| [`GetRoutingBucketWeather(bucket)`](ref:function/GetRoutingBucketWeather), [`GetRoutingBucketTime(bucket)`](ref:function/GetRoutingBucketTime) | Its weather hash; its hour and minute |
| [`DeleteRoutingBucket(bucket)`](ref:function/DeleteRoutingBucket) | Close it now; `false` when it was not open |
| [`GetRoutingBuckets()`](ref:function/GetRoutingBuckets) | The open buckets, 0 first |
| [`GetPlayersInRoutingBucket(bucket)`](ref:function/GetPlayersInRoutingBucket) | The players in one |
| [`GetPlayerRoutingBucket(player)`](ref:function/GetPlayerRoutingBucket), [`GetEntityRoutingBucket(entity)`](ref:function/GetEntityRoutingBucket) | Where a player or entity is |

Bucket 0's time and weather are the server's: setting or freezing them is an error, and so is
deleting bucket 0.

## Coming from FiveM

The six FiveM functions (`Set/GetPlayerRoutingBucket`, `Set/GetEntityRoutingBucket`,
`SetRoutingBucketPopulationEnabled`, `SetRoutingBucketEntityLockdownMode`) take the same
arguments and mean the same. What differs:

- **Buckets close.** On FiveM a bucket is only a number. Here a bucket nobody is in closes after
  `routing_bucket_idle_seconds`, and **its entities are deleted**. A resource that parks
  entities in an empty bucket for later must keep a player in it, ask the owner for
  `set routing_bucket_idle_seconds 0`, or keep them in bucket 0.
- **Time and weather are the server's, per bucket.** On FiveM each resource sets the clock and
  weather in every game (a weather sync resource). Here the server sends each game its bucket's:
  use `SetRoutingBucketTime`, `SetRoutingBucketWeather` and `FreezeRoutingBucketTime` instead.
- **Voice is per bucket** with no voice resource to tell.
- **Extra functions:** the time and weather calls above, `DeleteRoutingBucket`,
  `GetRoutingBuckets`, `GetPlayersInRoutingBucket`, and the `routingBucketClosed` event.
- A bucket is 0 to 4294967295: a negative number is an error.
- Moving a player takes them out of their seat; the vehicle does not come along unless moved.
