---
title: Street events of the game
description: The game's own muggings, accidents and strangers on your server, their settings and the zones kept free of them. Not yet active.
audience: owners
order: 6
section: Configuration
---

# Street events of the game

The game has street events of its own: somebody is mugged at a cash machine, two cars crash, a
stranger asks for a ride, the police stop a driver. In the game's story they come up by themselves
while you walk and drive around.

**Not yet active.** On a ROME VI server no street event starts today, whatever the settings on this
page say. Your `server.cfg` can carry the settings already: they are read, checked and kept, and
will not need to change when the events come. `world_events` is off by default until then.

## How they will work

One player's game runs an event, and your server decides whether it may, keeps the people and cars
it makes, and shows them to everyone near. So all players see the same mugging, can step in, get
hurt, and drive off with the car. What the game shows only to the player whose game runs the event
stays with that player: its button prompts, its conversations, its scenes and its music.

The story's missions never start on a server, and nothing is written to a player's saved game.

## The switches

| Command | What it is about | Default | Console |
| --- | --- | --- | --- |
| [`set world_events on\|off`](ref:setting/world_events) | All street events | off | live |
| [`set world_events_crimes on\|off`](ref:setting/world_events_crimes) | Muggings, robberies of passers-by, carjackings, gang attacks | on | live |
| [`set world_events_encounters on\|off`](ref:setting/world_events_encounters) | Strangers, accidents and oddities | on | live |
| [`set world_events_police on\|off`](ref:setting/world_events_police) | Events with police in them, such as a sobriety test. They bring officers of their own, so they come with `police off` too | on | live |
| [`set world_events_ambient on\|off`](ref:setting/world_events_ambient) | What people on the streets do by themselves: run across the road, drive recklessly, be chased. The game does this today and the switch cannot stop it yet | on | live |

The four kinds count only while `world_events` is on. A resource can turn a kind on or off for one
player or one routing bucket: see [Game systems per player and bucket](../developers/game-systems.md).
It can also refuse single events, keep places of its own free of them and hear who took part: see
[Street events from a resource](../developers/world-events.md).

## How many and how often

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set world_event_limit n`](ref:setting/world_event_limit) | Events at once in one routing bucket, 0 to 64 | 8 | live |
| [`set world_event_spacing n`](ref:setting/world_event_spacing) | Metres between two running events, 50 to 1000 | 200 | live |
| [`set world_event_cooldown n`](ref:setting/world_event_cooldown) | Seconds before the same player's game may run another, 0 to 3600 | 180 | live |
| [`set world_event_entities n`](ref:setting/world_event_entities) | Shared people, cars and things one event may hold, 1 to 64 | 24 | live |
| [`set world_event_reward_limit n`](ref:setting/world_event_reward_limit) | Cash one player may gain from one event, 0 to 2147483647. 0: events pay nothing | 10000 | live |

The game itself chooses when it offers an event. These settings can only make events rarer; none
can make the game offer more.

```cfg
# Few events, far apart, that pay little.
set world_event_limit 3
set world_event_spacing 500
set world_event_reward_limit 500
```

## Places without events

`add_world_event_free_zone` keeps a sphere of the map free of them: a spawn, a market, an arena.

```cfg
# A name, x, y, z and a radius in metres (1 to 10000).
add_world_event_free_zone spawn 250.0 -1200.0 8.0 150
```

A second line with the same name replaces the first. On the console the same command counts until
the server restarts, and `remove_world_event_free_zone spawn` takes the zone back. A server keeps
up to 256 zones.

## Seeing what runs

`status` on the console has a line for them while they are on: each event that runs in each routing
bucket with the player whose game runs it, how many starts were refused and why (the limit, the
spacing, the cooldown, a free zone, ...), and how many games cannot run events because their game
build is not known. Such a game still shows the events other games run.

An event ends when its script does. It also ends when its player leaves the server or the routing
bucket, goes more than 400 metres away for a minute, when you turn its kind or `world_events` off,
or when a free zone is laid over it. Events need the shared streets: with `street_cell_peds` and
`street_cell_vehicles` both 0, no game may run one.

## What the other players see

The people, cars and things an event makes are in the shared world like any others: every player
near sees them in the same place, with the same health, and can hurt them, be hurt by them and
take their cars. While the event runs, its player's game moves them, whoever is nearer. An event
holds as many as `world_event_entities` says, and all events together at most 512.

When the event ends, its people and cars stay where they are and join the street population: they
walk or drive on, and go once nobody is near. Its things are removed. The same happens when the
player whose game runs it leaves: nothing disappears in front of the others.

What the event hands to its player beyond cash, such as a weapon or an item, stays in that player's
game.

## Which events there are

These are the game's own names for them. Each is tried on a server first, and comes on once it ran
to its end with nothing odd for the other players.

| Kind | To be tried first |
| --- | --- |
| Crimes | `atmmugging`, `blockingvehiclegang`, `carjackingadvancedai`, `carjackingcat`, `carjackingfightback`, `carthieffail`, `criminalfail`, `dogthief`, `drivebyplayer`, `drunkthiefbeergrab`, `emergentrobbery`, `flashrobbery`, `gangcarfollow`, `ganginitiation`, `hopoutattack_kingfishers`, `hopoutattack_san4san`, `mistakenvalet`, `muggingmobilityscooter`, `nighttimeunloading`, `playervehiclecarjacking`, `vanloadrobbery`, `vehiclehitsquad` |
| Encounters | `bangsonwindow`, `beachinfluencer`, `boatdisaster`, `carcrash`, `dumpsterped`, `emergentmeleeexpert`, `emergentmeleeexpertsparring`, `emergentslapoff`, `feralpethouse`, `freewaychallenge`, `freewaychase`, `gasfillup`, `gasfillupconfrontation`, `hauntedfreewaybackseathaunting`, `hauntedfreewaycarfire`, `hauntedfreewaytrunkhaunting`, `highwayheistaccident`, `iecarcrashtrappedinfire`, `killerkarenconfrontation`, `overpassidiots`, `passedouthungover`, `pilotcar`, `quickquestionmoneyforadvice`, `quickquestionpartygirl`, `runawaycow`, `stalkedhiker`, `towerinfluencer`, `trunkopenpython`, `vehicleinfluencer` |
| Police | `duisobrietytestdragqueen`, `duisobrietytestrichgirl`, `escapetime`, `swatraidgarage` |

Others wait for work of their own:

| Why | Events |
| --- | --- |
| They change the clock, the weather or the speed of time, which the server keeps | `policechopperhunt`, `roguedeputyplayerkidnapping`, `ufoabductionabandonedcar`, `ufoabductionescapeufo`, `ufoabductionretrievealien`, `voiceinfield`, `weedcannon` |
| They take over the camera for long, which only one player would see | `backseatholdup`, `bridgejumpers`, `copscatter`, `coppatdown`, `couchloader`, `drivebyai`, `hauntedfreeway`, `nakedjohn`, `nieauthored`, `separatedcouple`, `smashandgrab`, `stalledwatercraft`, `stuckvehicle`, `swatraid`, `touristphoto` |
| They need the story's second character | `bustedcheater`, `cashiercooperates`, `drivethrumeltdown`, `emergentgunowner`, `freeroamrobbery`, `gangescape`, `hopoutambush`, `nodrunkpassengers`, `pianist` |
| They use the missions' own screen | `freewayprotests`, `huntingaccident`, `seniorvigilante` |
| They happen inside a shop, and shops are not open yet | `cashierquits`, `cashierselfie`, `conveniencestoregator`, `conveniencestorerobbery_aggressive`, `conveniencestorerobbery_banana`, `conveniencestorerobbery_strungout`, `nervousclerk` |
| They are long and in many stages | `alleyambush`, `duitractor`, `emergentmobilityscooterrace`, `gangexecution`, `yardsale` |

Robberies the player leads (`atmrobbery`, `armoredcarrobbery`) belong to the setting `robberies`,
and the gym, golf, races and other minigames to `activities`: see
[server.cfg](server-cfg.md). Both are not yet active either.
