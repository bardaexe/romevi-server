---
title: Routing buckets
description: Worlds side by side on one server with the Bucket class. Moving players and entities, each bucket's streets, time and weather, the main world's weather and time, and closing buckets.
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
  there, and it never closes. Its time and weather are the server's (its clock, and
  [`world_weather`](ref:setting/world_weather) in [server.toml](../owners/server-toml.md)) unless
  the owner lets resources set them: see [The main world's weather and time](#the-main-worlds-weather-and-time).
- **Any other bucket** is a number from 1 to 4294967295. It needs no creating: it opens as soon as
  a player or an entity is put in it, or one of its settings is set. It starts with bucket 0's
  time, weather, clock speed and stopped or running clock of that moment, and keeps its own from
  then on: its clock runs on at its speed until it is set, frozen or given another speed.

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
| [`bucket:GetWeather()`](ref:method/Bucket:GetWeather) | Its weather's hash; nil while the game chooses its own weather. For bucket 0, the server's unless a resource set it. |
| [`bucket:SetWeather(weather, seconds)`](ref:method/Bucket:SetWeather) | Sets its weather, by name (`'CLEAR'`) or hash. Its players' games change to it at once, or over `seconds` (0 to 600; below). **On bucket 0 only when the owner allows it.** |
| [`bucket:SetWeatherPlan(steps)`](ref:method/Bucket:SetWeatherPlan) | Gives it weathers one after another, each for some game hours on its own clock (below). `nil` or `{}` ends the plan. **On bucket 0 only when the owner allows it.** |
| [`bucket:GetWeatherForecast(hours?)`](ref:method/Bucket:GetWeatherForecast) | What comes in its weather: the weather now, then its plan, in game hours (below). |
| [`bucket:GetTime()`](ref:method/Bucket:GetTime) | Its time of day: the hour (0 to 23) and the minute (0 to 59). For bucket 0, the server's unless a resource set it. |
| [`bucket:SetTime(hour, minute)`](ref:method/Bucket:SetTime) | Sets its time of day; its clock goes on from there at its speed unless it is frozen. **On bucket 0 only when the owner allows it.** |
| [`bucket:IsTimeFrozen()`](ref:method/Bucket:IsTimeFrozen) | Whether its clock stands still. |
| [`bucket:SetTimeFrozen(frozen)`](ref:method/Bucket:SetTimeFrozen) | Stops its clock where it is (`true`), or starts it again (`false`). **On bucket 0 only when the owner allows it.** |
| [`bucket:GetTimeSpeed()`](ref:method/Bucket:GetTimeSpeed) | How many times faster than real time its clock runs: 30 until set. |
| [`bucket:SetTimeSpeed(speed)`](ref:method/Bucket:SetTimeSpeed) | How many times faster than real time its clock runs, above 0 and at most 1440: 1 is real time, 1440 a game day in a real minute. The time goes on from where it is; a frozen clock stays frozen. To stop the clock use `SetTimeFrozen`: speed 0 raises. **On bucket 0 only when the owner allows it.** |
| [`bucket:SetGameSystem(name, enabled?)`](ref:method/Bucket:SetGameSystem) | Turns a game system or kind of place (`phone`, `atms`, ...) on or off in every game of the bucket; a player's own rule wins over it. See [Game systems per player and bucket](game-systems.md). |
| [`bucket:Close()`](ref:method/Bucket:Close) | Closes it now (below); returns whether it was open. **Not bucket 0.** |

The setters return `true`. Calling one marked "on bucket 0 only when the owner allows it" on
bucket 0 without the owner's [`resources_set_weather_time`](ref:setting/resources_set_weather_time)
raises, with a message that names the setting; closing bucket 0 always raises.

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

**The names of this game's weathers are not known yet.** `SetWeather` hashes any name it is
given, so a name the game does not have is taken without an error and changes nothing; the names
on this page (`'CLEAR'`, `'CLOUDS'`, `'RAIN'`) are not proven either. Until the list is known,
pass the hashes a running game goes through. Read them in a player's game with
`MISC.GET_PREV_WEATHER_TYPE_HASH_NAME()`, `MISC.GET_NEXT_WEATHER_TYPE_HASH_NAME()` or
`MISC.GET_CURR_WEATHER_STATE(...)`, and give one to `SetWeather` as a number:

```lua
Command.Register('weatherhash', function(player)
    if not player then return end
    return tostring(player.Native.Await.Misc.GET_NEXT_WEATHER_TYPE_HASH_NAME())
end, { restricted = true })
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
- Asking again for the weather a change is already leading to (with `seconds` not 0) lets that
  change go on where it is, so a script that sets the same weather every minute does not start it
  over. With `seconds` 0 it ends at once.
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

### Weather plan

`bucket:SetWeatherPlan(steps)` gives a bucket its weather for hours or days ahead: a list of
`{ weather = name or hash, hours = game hours }`. The first step starts now, and each next one when
the one before has had its hours on the bucket's own clock. Each change comes in as
`bucket:SetWeather` with `seconds` left out does, over the server's `weather_change_seconds`.

- The plan follows the bucket's clock, not real time: a frozen clock holds it, a clock that runs
  faster (`SetTimeSpeed`) runs it faster, and setting the time (`SetTime`) skips none of it. At the
  server's own speed a game hour is two real minutes.
- The last step stays once its hours are over: the plan ends, and the weather is kept.
- `bucket:SetWeather` on the bucket ends its plan, and so does `SetWeatherPlan(nil)` or
  `SetWeatherPlan({})`, which keep the weather the bucket has. A bucket that closes forgets its
  plan; bucket 0 forgets its own when it goes back to the server's weather.
- A plan stays when the resource that set it stops; a server restart ends it.
- At most 48 steps and 168 game hours in all; a step lasts more than 0 hours. Anything else
  raises, as on bucket 0 without the owner's `resources_set_weather_time`.

`bucket:GetWeatherForecast(hours?)` says what comes: a list whose first entry is the weather now
(`startsIn` 0), then each step of the plan with `startsIn` (in how many game hours it starts) and
`hours` (how long it lasts). The first entry's `hours` is what is left of the step under way.
Without a plan the list has one entry without `hours`, as the weather stays; while the game
chooses its own weather it is empty. With `hours` given, the steps that start later are left out.

```lua
-- A game day in the player's bucket: clear in the morning, the weather given (as its hash) in
-- the afternoon, clear again at night. `/forecast` prints what comes in the next 12 hours.
Command.Register('day', function(player, args)
    if not player then return end
    local bucket = player:GetBucket()
    if bucket.Id == 0 then return end
    bucket:SetWeatherPlan({
        { weather = 'CLEAR', hours = 8 },
        { weather = args[1], hours = 8 },
        { weather = 'CLEAR', hours = 8 },
    })
end, { restricted = true, params = { { name = 'hash', type = 'integer' } } })

Command.Register('forecast', function(player)
    if not player then return end
    for _, entry in ipairs(player:GetBucket():GetWeatherForecast(12)) do
        local lasts = entry.hours and ('for %.1f h'):format(entry.hours) or 'from then on'
        print(('in %.1f h: weather %d %s'):format(entry.startsIn, entry.weather, lasts))
    end
end)
```

## The main world's weather and time

Bucket 0's weather and time are the server's: its clock, 30 times faster than real time, which
the server keeps across restarts, and the owner's `world_weather`. When the server's owner puts
[`resources_set_weather_time = true`](ref:setting/resources_set_weather_time) in `server.toml`,
resources set them on `Bucket.Get(0)` as they do on any bucket: its weather, time, clock speed
and a stopped clock.

- Turning the setting on changes nothing by itself. The first change a resource makes starts
  from the server's time and weather of that moment, with the change applied; from then on
  bucket 0 runs its own sky.
- Turning it off while the server runs gives bucket 0 back to the server's clock and weather at
  once (without a change over a while). Turned on again, it starts from the server's again.
- **Nothing is saved.** After a restart bucket 0 has the server's clock and weather until a
  resource sets them again. A resource that wants its sky back keeps it with
  [`Storage`](storage.md) and sets it when it starts. A resource stopping changes nothing.
- A bucket that opens copies bucket 0 as it is then: its time, weather, clock speed and stopped
  or running clock. A change of weather under way in bucket 0 is not copied: the new bucket holds
  the new weather.
- A player who joins, reconnects or comes back to bucket 0 is sent its weather and time of that
  moment, and a change of weather under way from where it has got to: every game shows the same
  sky, but for a player whose sky a resource holds ([below](#one-players-sky)).
- A script that calls a weather or clock native itself in one player's game is overridden there:
  the weather within a second (while the bucket has a weather of its own), the clock the next
  frame.

The valid weather names and hashes of this game are not listed in these guides yet: the names
below are placeholders. A resource that must run on any server asks the setting first:

```lua
local main = Bucket.Get(0)

local function allowed()
    return Server.GetSetting('resources_set_weather_time', false)
end

-- A weather cycle: the next weather every 20 minutes, each coming in over two.
local cycle = { 'CLEAR', 'CLOUDS', 'RAIN', 'CLEAR' }
local step = 1
Timer.Every(20 * 60 * 1000, function()
    if not allowed() then return end
    step = step % #cycle + 1
    main:SetWeather(cycle[step], 120)
end)

-- The real time of day: a clock that runs as a wall clock does.
Command.Register('realtime', function()
    if not allowed() then
        print('This server keeps the main world\'s weather and time')
        return
    end
    local now = os.date('*t')
    main:SetTime(now.hour, now.min)
    main:SetTimeSpeed(1)
end)

-- Noon, standing still.
Command.Register('noon', function()
    if not allowed() then return end
    main:SetTime(12, 0)
    main:SetTimeFrozen(true)
end)
```

## One player's sky

[`player:SetSkyHold(hold)`](ref:method/Player:SetSkyHold) gives one player a time of day and a
weather of their own, while everyone else in their bucket goes on seeing the bucket's. Their clock
stands still at `hour` and `minute` (0 if left out); `weather`, a name or a hash as
`bucket:SetWeather` takes it, comes in at once, and without it they see their bucket's weather.
`player:SetSkyHold(nil)` lets go, and their game shows the bucket's sky again at once.
[`player:GetSkyHold()`](ref:method/Player:GetSkyHold) reads this resource's hold back.

- It changes no bucket: `bucket:GetTime` and `bucket:GetWeather` read the bucket's, and so it
  needs no `resources_set_weather_time`, in bucket 0 too.
- Each resource has one hold per player, and the newest resource's shows. A resource that asks
  again changes its hold and keeps its place; when it lets go, the hold of the resource before
  shows. At most 16 resources hold one player's sky; one more is a Lua error.
- The hold is kept while the player reconnects and when they change buckets (they see the new
  bucket's weather when the hold names none). It goes when the resource stops or does not start,
  and when the player leaves.
- Wrong values raise with `bucket:SetTime`'s limits: the hour is 0 to 23, the minute 0 to 59.
- **The streets stay shared.** The traffic, the pedestrians and the traffic lights are the
  bucket's: the player sees the same cars as everyone near them. A scene with empty streets gives
  the player a bucket of their own and calls
  [`bucket:SetPopulationEnabled(false)`](ref:method/Bucket:SetPopulationEnabled) on it.

```lua
-- A photo spot: whoever stands in it sees a still sunset.
local SPOT = Vector3(100.0, -200.0, 30.0)
local RADIUS = 15.0
local held = {}

Timer.Every(1000, function()
    for _, player in ipairs(Player.All()) do
        local at = player:GetPosition()
        local inside = at ~= nil and at:Distance(SPOT) < RADIUS
        if inside and not held[player.Id] then
            player:SetSkyHold({ hour = 19, minute = 30, weather = 'CLEAR' })
        elseif not inside and held[player.Id] then
            player:SetSkyHold(nil)
        end
        held[player.Id] = inside or nil
    end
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
| Time and weather | Each bucket's own: its time, clock speed, stopped clock and weather (bucket 0's are the server's unless the owner lets resources set them); the server sends each game its bucket's, or the sky a resource holds for that player |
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
