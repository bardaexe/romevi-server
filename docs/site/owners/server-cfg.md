---
title: server.cfg, command by command
description: Every server.cfg command, grouped by topic, with its range, default and an example.
audience: owners
order: 3
section: Configuration
---

# server.cfg, command by command

`server.cfg` is the only place a ROME VI server is configured, one command per line. There
are no environment variables, no other settings files and no command-line options: if a
server does something, a line in `server.cfg` (or a file it `exec`s) says so.

Every line is also a console command: `server.cfg` and the console share one list of
commands, by the same names (`sv_hostname`, `sv_maxclients`, `set`, `exec`, `ensure`, `add_ace`
and the rest). Most take effect at once. A few are read only at start: the license key, the
endpoint, the blocked names and the world's weather. The console refuses those with
`<name> is read from server.cfg when the server starts; change it there and restart`. The table
for each topic says which is which.

## How the file works

```cfg
# A comment starts with #.
sv_hostname "Leonida Freeroam"     # a command, then its value
set population_traffic 0.6         # `set <name> <value>` for a setting
exec permissions.cfg               # run another file in the same folder
ensure chat                        # start a resource
```

- Lines run from top to bottom. `ensure` lines start resources in that order, after their
  dependencies.
- A value with spaces goes in double quotes.
- A value out of its range **stops the server at start**, naming the line and what the
  setting takes, for example `hit_rewind_ms must be a whole number, 0 to 1000 milliseconds`.
  On the console the same mistake is refused and the old value stays.
- An unknown command stops the server with `unsupported directive; see server.cfg.example`.
- `unset <name>` on the console puts a setting back to its default.

Below, "Console: live" means `set` on the console changes it at once. "Console: restart"
means change it in `server.cfg` and restart the server.

## Identity

| Command | What it does | Console |
| --- | --- | --- |
| [`sv_hostname "name"`](ref:command/sv_hostname) | The server's name on the console and in `status`, up to 64 characters | live |
| [`set license_key "romevi_sk_..."`](ref:setting/license_key) | The license key from the portal. Required | restart |
| [`add_blocked_name word`](ref:command/add_blocked_name) | A word player names may not contain, besides the built-in ones. One line per word | restart |

```cfg
sv_hostname "Leonida Freeroam (EU)"
set license_key "romevi_sk_..."
add_blocked_name admin
add_blocked_name moderator
```

`sv_hostname` does **not** change what players see. The name in the server list, the
description, tags, country, logo and banner are set on the portal, on your server's page.
Older lines for them (`sv_description`, `sv_tags`, `sv_region`, `sv_icon`, `sv_banner`,
`sets`) are skipped with a note.

The license key is never printed in the log. Any variable whose name contains `key`,
`secret`, `token`, `password` or `connection_string` is hidden from the console too.

## Endpoints

| Command | What it does | Console |
| --- | --- | --- |
| [`endpoint_add_udp "ip:port"`](ref:command/endpoint_add_udp) | Where the server listens, on UDP. One only. `127.0.0.1:46060` when not set | restart |
| [`endpoint_add_tcp "ip:port"`](ref:command/endpoint_add_tcp) | The old name of `endpoint_add_udp`; read as the UDP address, with a warning | restart |

```cfg
endpoint_add_udp "0.0.0.0:46060"
```

The server listens on one UDP port, and that port carries everything: players' games, their
launchers, voice, and the portal's check that the server can be reached. Nothing listens on
TCP. Open the UDP port in your firewalls and router ([Install](install.md#4-open-your-port)).

`0.0.0.0` listens on every address of the machine. `127.0.0.1` listens on your own PC only,
which is the safe default of the example file. A second `endpoint_add_udp` line stops the
server with `one endpoint_add_udp line at most (the server listens on one address)`.

A `server.cfg` from before still starts: with no `endpoint_add_udp` line, the address of
`endpoint_add_tcp` is the UDP one, and the log says
`server.cfg: endpoint_add_tcp is now endpoint_add_udp: listening on UDP 0.0.0.0:46060; rename the line, and make sure UDP port 46060 is open`.
With both lines, `endpoint_add_udp` wins; a different `endpoint_add_tcp` address is ignored,
with a warning. Rename the line to `endpoint_add_udp` and the warning goes.

## Reach

Who can reach the server, and how players get in when your router forwards no port. All three
are read at start.

| Command | What it does | Console |
| --- | --- | --- |
| [`set sv_reach home\|friends\|everyone`](ref:setting/sv_reach) | `home`: this PC and your home network only. `friends`: also players with an invite code. `everyone`: also the public server list. `everyone` when not set | restart |
| [`set sv_upnp on\|off`](ref:setting/sv_upnp) | Ask your router to forward the server's port (UPnP). `off` when not set | restart |
| [`set sv_stun "host:port ..."`](ref:setting/sv_stun) | The STUN servers that tell the server its address outside your router. Two public ones when not set | restart |

```cfg
endpoint_add_udp "0.0.0.0:46060"
set sv_reach friends
set sv_upnp on
```

**Your home network.** Launchers on the same PC or the same home network find the server by
themselves, whatever `sv_reach` says: they ask on UDP ports 46070 to 46077 (the server answers
on the first one free, so several servers can run on one PC), and the server answers only
questions from home addresses (`127.x`, `10.x`, `172.16-31.x`, `192.168.x`, link-local). The
answer names the server's port and key; a player's game still checks the key when it joins.
Your system firewall must let UDP 46070 in for players on other PCs of your network (the
firewall's prompt on the server's first start covers it when you allow the program).

**UPnP.** With `sv_upnp on` the server asks your router to forward its UDP port, for an hour at a
time, renewed while it runs and taken back when it stops. When another PC already has that port,
the next few are tried; the server list and invite codes use the port the router gave. The log
says `the router forwards UDP port 46060 at 203.0.113.7 to this server (UPnP)`, or why not
(`no router answered (UPnP may be off on it)`): then forward the port by hand, or use invite
codes. A forward that was already there (made by hand) is used and left in place. UPnP is off
unless you turn it on: a server never opens your router by itself.

**Invite codes.** With `sv_reach friends` or `everyone`, type `invite` on the console: the
portal makes a code such as `K7QM-3XRD-9WTC` that works for 24 hours (`invite 2` for two hours,
up to `invite 168` for a week). A friend types it in the launcher (**Servers › Join with a
code**) and gets in even when no port is forwarded: the portal tells your server where the
friend's game is, your server sends it a small datagram from its own port so your router lets
the friend in, and the friend's game connects. This is called hole punching. It works with most
home routers; a router (or a mobile network) that changes the port for every address it talks
to stops it, and then the friend sees "Could not reach the server": forward the port, or turn
on UPnP. `uninvite` ends every code of the server at once.

Codes are long and random, the portal keeps only a fingerprint of each, and it limits how often
anyone may try one. Your server learns a friend's address only when that friend joins.

To find where your router puts the server, the server asks a STUN server every 20 seconds
(`stun.cloudflare.com` and `stun.l.google.com` unless `sv_stun` names others); that also keeps
your router's way open. A friend's game asks the same servers once when it joins.

`reach` on the console shows how the server is reached now, for example
`friends · home network on UDP 46070 · UPnP off · outside 203.0.113.7:46060`.

## Players

| Command | What it does | Console |
| --- | --- | --- |
| [`sv_maxclients n`](ref:command/sv_maxclients) | Player slots, 2 to 128. 8 when not set. Your portal plan may allow fewer | live |
| [`set voice_radius m`](ref:setting/voice_radius) | How far proximity voice carries, 1 to 100 metres. Off when not set | live |

```cfg
sv_maxclients 32
set voice_radius 30
```

What more players cost the server is measured under [Population](#population).

## World

| Command | What it does | Console |
| --- | --- | --- |
| [`set world_weather hash`](ref:setting/world_weather) | The weather at start, as the game's weather hash (a number). `0` or not set: the game's own weather | restart |

Every player's game follows the server's clock and weather. The clock runs 30 times faster
than real time and is saved in `db/world.sqlite`. Every game also has the police turned off:
there is no wanted level on a ROME VI server.

The valid weather hashes of GTA VI are not listed in these guides yet.

## Population

How many pedestrians and cars fill the streets, and how the shared streets are shared.

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set population_crowd n`](ref:setting/population_crowd) | Pedestrians, 0 to 1.5. 1 is the game's own density | 1 | live |
| [`set population_traffic n`](ref:setting/population_traffic) | Traffic, 0 to 1.5 | 1 | live |
| [`set street_cell_peds n`](ref:setting/street_cell_peds) | Shared pedestrians a 128 m square of the map may hold, 0 to 64 | 12 | live |
| [`set street_cell_vehicles n`](ref:setting/street_cell_vehicles) | Shared cars a square may hold, 0 to 64 | 8 | live |
| [`set street_player_peds n`](ref:setting/street_player_peds) | Shared pedestrians one player's game may simulate, 0 to 256 | 48 | live |
| [`set street_player_vehicles n`](ref:setting/street_player_vehicles) | Shared cars one player's game may simulate, 0 to 256 | 32 | live |

```cfg
# Quieter streets: half the pedestrians, 60% of the traffic.
set population_crowd 0.5
set population_traffic 0.6
```

On your server these replace each player's own density setting. A change reaches every game
within a few seconds.

**Shared streets.** Every player sees the same pedestrians and traffic. The players' own
games make them, at your densities, and the server shares them, so two players standing
together see one crowd, not two. Moving cars, parked cars and everyone sitting in a car are
shared. The cell limits are scaled by `population_crowd` and `population_traffic`. People in a
car count with the car, not against the pedestrian limits. Setting **both** cell limits to 0
turns sharing off: each game's streets are its own again, whatever a resource does to a routing
bucket. The server holds at most 2048 street entities in all, half of the world's 4096, so
resources keep room.

A routing bucket a resource turned the population off in has empty streets either way: its
players' games make no pedestrians or traffic and remove what their own streets had made, and
nothing a resource or the server made.

The shared streets have **not been tried in the game yet**. Each player's game reads its own
pedestrians and cars from memory and checks what it reads; its log (`framework.log`, in the
game build's folder under `framework\home\`) writes a `census:` line once a minute that shows whether the reading is
right.

What it costs, measured on loopback with simulated players (one desktop CPU core counted; the
work is spread over the CPU's cores):

| Players | Spread | Of one core | Sent to each player |
| --- | --- | --- | --- |
| 8 | groups of 4, far apart | 2.7 % | 16.3 KB/s |
| 32 | groups of 4 | 12.8 % | 17.5 KB/s |
| 64 | groups of 4 | 22.8 % | 17.1 KB/s |
| 128 | groups of 4 | 39.0 % | 14.4 KB/s |
| 128 | all within 100 m | 41.9 % | 21.9 KB/s |
| 32 | all within 100 m, car parks and full cars | 16.2 % | 19.9 KB/s |
| 128 | all within 100 m, car parks and full cars | 72.8 % | 22.0 KB/s |

What one player receives levels off near 22 KB/s however many are near. The console's
`status` shows what synchronisation costs on your own server, and how much of it holds the
world's lock (one sync at a time holds it: at 128 players it was held 8 to 14 % of the time).

## Map and places

What exists in every player's game: the map, each kind of place, the game's activities and its
street events. Each is a switch: `on` or `off` (also `1`/`0`, `true`/`false`, `yes`/`no`).

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set map_revealed on\|off`](ref:setting/map_revealed) | The whole map uncovered: no fog on the radar or the pause map. Off fogs the map again, places already visited included | on | live |
| [`set map_idle_entry on\|off`](ref:setting/map_idle_entry) | Keeps the game's own "Explore Leonida" entry on the map. Off removes it | off | live |

**Places.** One switch per kind of place. A place that is on is open: it has its blip and its
door, counter or menu works. A place that is off keeps its building, but it has no blip and
nothing happens there; a resource can still build its own shop in it.

| Command | Places | Default | Console |
| --- | --- | --- | --- |
| [`set gun_shops on\|off`](ref:setting/gun_shops) | Gun shops | on | live |
| [`set clothing_shops on\|off`](ref:setting/clothing_shops) | Clothing stores | on | live |
| [`set barbers on\|off`](ref:setting/barbers) | Barbers | on | live |
| [`set tattoo_shops on\|off`](ref:setting/tattoo_shops) | Tattoo parlours | on | live |
| [`set pawn_shops on\|off`](ref:setting/pawn_shops) | Pawn shops | on | live |
| [`set jewelry_stores on\|off`](ref:setting/jewelry_stores) | Jewellers | on | live |
| [`set convenience_stores on\|off`](ref:setting/convenience_stores) | Convenience stores | on | live |
| [`set liquor_stores on\|off`](ref:setting/liquor_stores) | Liquor stores | on | live |
| [`set restaurants on\|off`](ref:setting/restaurants) | Restaurants and food trucks | on | live |
| [`set bars on\|off`](ref:setting/bars) | Bars | on | live |
| [`set mod_shops on\|off`](ref:setting/mod_shops) | Car and bike mod shops | on | live |
| [`set pay_and_spray on\|off`](ref:setting/pay_and_spray) | Pay 'n' Spray (respray and repair) | on | live |
| [`set car_washes on\|off`](ref:setting/car_washes) | Car washes | on | live |
| [`set gas_stations on\|off`](ref:setting/gas_stations) | Gas stations | on | live |
| [`set clubs on\|off`](ref:setting/clubs) | Nightclubs and strip clubs, as places to go | on | live |
| [`set banks on\|off`](ref:setting/banks) | Bank branches | on | live |
| [`set atms on\|off`](ref:setting/atms) | Cash machines | on | live |
| [`set safehouses on\|off`](ref:setting/safehouses) | Safehouses | on | live |
| [`set garages on\|off`](ref:setting/garages) | Garages | on | live |
| [`set real_estate on\|off`](ref:setting/real_estate) | Property for sale | off | live |
| [`set activities on\|off`](ref:setting/activities) | The game's activities: gym, golf, races, shooting range and the like | off | live |
| [`set world_events on\|off`](ref:setting/world_events) | The game's random street events | off | live |

```cfg
# The whole map, no gun shops, no cash machines.
set map_revealed on
set gun_shops off
set atms off
```

A change on the console reaches every game within a few seconds.

**The map works today.** With `map_revealed on` each game uncovers the whole map once the player
is in the world: it walks the map in the first seconds and lifts the fog wherever it is still
there, on the radar and the pause map alike. It does so once per session, and again when you turn
the setting on. Turned off, the map is fogged again within a few seconds, and that includes the
places the player has already visited: they are uncovered again by going there. With
`map_idle_entry off` the game's "Explore Leonida" entry, which the game shows when it has nothing
else on offer, is not on the map. Each game checks the game's own code first and changes nothing
it does not recognise. Its log (`framework.log`) says what it did in `map:` lines, such as
`map: fog of war revealed (… regions opened, … points checked)`.

**Place icons.** The game's own story keeps whole kinds of places off the map until its missions
open them: cash machines, shops, property and a few more. In ROME VI the story never gets that
far, so each game lifts those holds once the player is in the world, and lifts them again if the
story holds them again. A kind whose switch is off is left held: `atms off` keeps cash machines
held, `real_estate off` keeps property held, and the shops stay held only when every shop switch
is off. The game's log says what was held and what was lifted in `places:` lines.

**The places themselves are not yet active.** Their switches are read and sent to every game
today, but no place opens yet. A kind of place opens in a later update, once everything bought
there goes through your server and every other player sees it: what a player wears, the weapons
they carry, how their car looks. Until then, apart from the icons above, every place works as it
does in the game today, whatever its switch says. `real_estate` stays off by default even then:
buying a home needs the server to keep who owns which house, which is a feature of its own.

## Fights

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set hit_rewind_ms n`](ref:setting/hit_rewind_ms) | How far back the server looks when it judges a shot, 0 to 1000 ms | 200 | live |

The server is the referee. When a player shoots, the server judges the hit against where the
target was when the shooter saw it, looking back at most this far. A higher value is fairer to
players on slow connections, and gives a target less time to get behind cover. Your resources
set the rest of the rules (damage, teams, safe zones); see the developer guide's
[Fights and damage](../developers/fights.md).

```cfg
set hit_rewind_ms 250
```

## Vehicles and entities

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set vehicle_abandon_seconds n`](ref:setting/vehicle_abandon_seconds) | How long a vehicle nobody is near stays, 0 (for ever) to 604800 s | 600 | live |
| [`set ped_dead_remove_seconds n`](ref:setting/ped_dead_remove_seconds) | How long a dead ped or a street wreck stays, 0 (for ever) to 604800 s | 60 | live |
| [`set routing_bucket_idle_seconds n`](ref:setting/routing_bucket_idle_seconds) | How long a routing bucket nobody is in stays open, 0 (until a resource closes it) to 604800 s | 300 | live |
| [`set resource_entity_limit n`](ref:setting/resource_entity_limit) | Vehicles, peds and objects one resource may have at once, 0 to 4096 | 1024 | live |
| [`set resource_ped_limit n`](ref:setting/resource_ped_limit) | Peds one resource may have at once, 0 to 4096 | 128 | live |
| [`set interaction_limit n`](ref:setting/interaction_limit) | Interactions (prompts of the game's own that resources put in the world) the server holds at once, 0 to 65536 | 2048 | live |
| [`set interaction_resource_limit n`](ref:setting/interaction_resource_limit) | Interactions one resource may have at once, 0 to 65536 | 256 | live |

```cfg
set vehicle_abandon_seconds 900
set resource_entity_limit 512
```

A vehicle is abandoned when nobody sits in it and no player is within 300 m. The server holds
at most 4096 entities in all, and keeps no vehicle across a restart: saving cars is a
resource's job.

Resources can put players and entities in **routing buckets**: worlds side by side, each with
its own players, vehicles, streets, time and weather (see the developer guide's
[Routing buckets](../developers/routing-buckets.md)). Bucket 0, where everyone starts, never
closes. Another bucket that no player has been in for `routing_bucket_idle_seconds` closes, and
its vehicles, peds and objects leave the world; with `0`, a bucket stays until a resource
deletes it.

## Telemetry

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set telemetry on\|off`](ref:setting/telemetry) | Players' gameplay telemetry to the ROME VI portal | on | live |

```cfg
set telemetry off
```

With telemetry on, each player's game records what the player does and sends it straight to
the portal, never through your server. You cannot read it, redirect it or add to it. With it
off, nothing is recorded for your server.

Each player decides too: a player can turn it off in their launcher (**Settings › Privacy ›
Send gameplay telemetry**), and then nothing of theirs is recorded on any server. Telemetry
happens only when your server **and** the player allow it. A player who turned it off joins
like anyone else; there is no setting to require telemetry. See the player's view in
[Privacy and telemetry](../players/privacy.md).

## Money

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set money_start_cash n`](ref:setting/money_start_cash) | The cash of a portal account your server sees for the first time, 0 to 2147483647 dollars | 0 | live |
| [`set money_start_bank n`](ref:setting/money_start_bank) | Its bank balance, 0 to 2147483647 dollars | 0 | live |
| [`set money_from_game on\|off`](ref:setting/money_from_game) | Whether money the game itself hands out (loot, a pawn shop's pay, a robbery) counts | on | live |

```cfg
set money_start_cash 500
set money_start_bank 5000
```

Your server keeps every player's cash and bank balance itself, per portal account, in
`db/world.sqlite`: the same on every visit and after a restart. Each balance is a whole number
from 0 to 2,147,483,647; a change past that is refused, never cut down to fit. Keep the `db`
folder when moving the server.

- The start amounts are given **once**, the first time an account joins. Changing them later
  does not touch accounts your server already keeps.
- Your resources read and change the money, and may refuse what a player's game does with it.
  The console's [`money`](ref:command/money) command shows and changes a player's balances; see
  [The console](console.md#money).
- With `money_from_game off`, money the game hands out is refused and the player keeps the
  balance your server has; money the game takes and moves between cash and bank still counts.
  Players' games do not report money of their own yet, so for now this setting changes nothing.

## Logging

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set verbosity level`](ref:setting/verbosity) | How much the log shows: `error`, `warn`, `info`, `debug` or `trace` | `info` | live, as `verbosity` |

```cfg
set verbosity debug
```

On the console, `verbosity debug resource` raises one topic only, and `verbosity default
resource` puts it back. The topics are `server`, `portal`, `player`, `admin`, `resource`,
`script`, `hook`, `event`, `command`, `setting` and `money`. See [The console](console.md).

## Resources and permissions

| Command | What it does | Console |
| --- | --- | --- |
| [`ensure name`](ref:command/ensure) | Start a resource, or a whole `[category]`; one that runs restarts | live |
| [`start name`](ref:command/start) | The same at start; on the console it refuses a resource that already runs | live |
| [`exec file.cfg`](ref:command/exec) | Run another file in server.cfg's folder, line by line | live |
| [`add_ace`](ref:command/add_ace), [`remove_ace`](ref:command/remove_ace), [`add_principal`](ref:command/add_principal), [`remove_principal`](ref:command/remove_principal) | Permissions | live, until the server stops |

`server.cfg` is the only start list: a server with no `ensure` lines starts with no
resources. See [Resources](resources.md) and [Permissions](permissions.md).

## Variables for your resources

Any other `set` line is a **variable** your resources read with
[`Server.GetSetting`](ref:function/Server.GetSetting):

```cfg
set chat_max_length 200
set shop_currency "dollars"
```

A name is up to 64 letters, digits, `_`, `-`, `.` or `:`; a value up to 1024 characters on
one line; at most 256 variables. Values are never written to the log. The shared world's
settings above (such as `population_crowd`) can be read the same way. Which variables a
resource reads is up to its author.

## Lines that are gone

These once did something and now stop the server with
`<name> is no longer a server.cfg setting; see server.cfg.example`: `portal_url`,
`public_game_port`, `resources_path`, `require_launcher`, `accounts_database`,
`script_database`, `world_database`, `game_mode`, `story_host_profiles`.

`set world_population` is ignored with a warning: the old shared population left with
protocol 12. Remove the line.

`set master_directory`, `set launcher_files` and `set game_files` are ignored with a warning
(`server.cfg: master_directory was removed (the portal runs the server list and the downloads
now); remove the line`). They made a server a central host, with a server list for others and
the launcher's and the game's downloads; the portal does all of that now. Remove the lines.

`set directory_endpoint` is ignored with the same warning. It advertised the server to another
server list besides the portal's; the portal is the only server list now. Remove the line.

Earlier builds of the program also took options such as `--listen`, `--capacity` or
`--name`. They are gone: each is a `server.cfg` command above.

## A complete example

```cfg
# Identity
sv_hostname "Leonida Freeroam (EU)"
set license_key "romevi_sk_..."

# Endpoint
endpoint_add_udp "0.0.0.0:46060"

# Players
sv_maxclients 32
set voice_radius 30

# World and population
set population_crowd 0.8
set population_traffic 0.8

# Map and places
set map_revealed on
set real_estate off

# Fights and entities
set hit_rewind_ms 200
set vehicle_abandon_seconds 600

# Money
set money_start_cash 500
set money_start_bank 0

# Logging
set verbosity info

# Permissions, then resources
exec permissions.cfg
ensure [core]
ensure [gameplay]
```
