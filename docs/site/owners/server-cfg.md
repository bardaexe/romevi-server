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
- `set` may be left out before one of the server's own settings: `sv_upnp on` is read as
  `set sv_upnp on`. Variables for your resources still need `set`.
- An unknown command stops the server with `unsupported directive; see server.cfg.example`.
- `unset <name>` on the console puts a setting back to its default.
- Save the file as UTF-8, with or without a byte order mark; lines may end the Windows way or
  the Linux way. A file Windows PowerShell wrote with `>` or `>>` (UTF-16) is read too. A file
  saved in an "ANSI" code page stops the server with the line that is not UTF-8: save it again
  as UTF-8 in your editor.

Below, "Console: live" means `set` on the console changes it at once. "Console: restart"
means change it in `server.cfg` and restart the server.

## Identity

| Command | What it does | Console |
| --- | --- | --- |
| [`sv_hostname "name"`](ref:command/sv_hostname) | The server's name on the console, in `status` and on your server's page in the portal (to you only), up to 64 characters | live |
| [`set license_key "romevi_sk_..."`](ref:setting/license_key) | The license key from the portal. Required, except on a development server | restart |
| [`set development_mode on`](ref:setting/development_mode) | A development server on this PC for testing: no license key, not listed, and bots may join. See [Testing with bots](testing-with-bots.md) | restart |
| [`add_blocked_name word`](ref:command/add_blocked_name) | A word player names may not contain, besides the built-in ones. One line per word | restart |

```cfg
sv_hostname "Leonida Freeroam (EU)"
set license_key "romevi_sk_..."
add_blocked_name admin
add_blocked_name moderator
```

`sv_hostname` does **not** change what players see: the portal shows it to you alone, beside
the running server. The name in the server list, the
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

How players get in when your router forwards no port. Both are read at start.

| Command | What it does | Console |
| --- | --- | --- |
| [`set sv_upnp on\|off`](ref:setting/sv_upnp) | Ask your router to forward the server's port (UPnP). `off` when not set | restart |
| [`set sv_stun "host:port ..."`](ref:setting/sv_stun) | The STUN servers that tell the server its address outside your router. Two public ones when not set | restart |

```cfg
endpoint_add_udp "0.0.0.0:46060"
set sv_upnp on
```

**Your home network.** Launchers on the same PC or the same home network find the server by
themselves: they ask on UDP ports 46070 to 46077 (the server answers on the first one free, so
several servers can run on one PC), and the server answers only questions from this network:
home addresses (`127.x`, `10.x`, `172.16-31.x`, `192.168.x`, link-local) and addresses on the
network of one of the server PC's own network adapters (a virtual network's included, see
below). The answer goes only to the PC that asked. It names the server's port and key; a
player's game still checks the key when it joins. Your system firewall must let UDP 46070 in for
players on other PCs of your network (the firewall's prompt on the server's first start covers
it when you allow the program).

**Virtual networks (Radmin VPN, Hamachi, ZeroTier, Tailscale).** A friend in the same virtual
network as your server's PC finds the server under **On this network** too, as if you were in
the same house: the virtual network's adapter is one of your PC's networks, so its addresses
(such as Radmin VPN's `26.x.x.x` or Hamachi's `25.x.x.x`) count as this network on both sides.
No port forwarding is needed. On the server's PC:

- Listen on every address, not only this PC: `endpoint_add_udp "0.0.0.0:46060"`.
- Let the system firewall take UDP 46060 (the game port) and UDP 46070 to 46077 (the
  launchers' questions) in on the virtual network's adapter too. Windows often files a VPN
  adapter under "Public networks": allow the server program there, or add rules for those
  ports.
- Keep the virtual network connected while players join. The launcher finds servers by a
  broadcast on each network; networks that carry no broadcasts (Tailscale, for one) do not show
  the server in the list.

**UPnP.** With `sv_upnp on` the server asks your router to forward its UDP port, for an hour at a
time, renewed while it runs and taken back when it stops. When another PC already has that port,
the next few are tried; the server list uses the port the router gave. The log says
`the router forwards UDP port 46060 at 203.0.113.7 to this server (UPnP)`, or why not
(`no router answered (UPnP may be off on it)`): then forward the port by hand. A forward that
was already there (made by hand) is used and left in place. UPnP is off unless you turn it on:
a server never opens your router by itself.

**No forwarded port at all (hole punching).** Most home routers let a datagram in only from an
address the PC inside sent to first. Every 20 seconds the server asks two STUN servers, one
after the other, where your router puts it outside (`stun.cloudflare.com` and
`stun.l.google.com` unless `sv_stun` names others); that also keeps your router's way open.
When both see the same port, your router keeps one port for every address, and the server tells
the portal: the server list then shows your server even though the portal cannot get in
itself. When a player joins it from the list, their launcher asks the portal to introduce them:
the portal tells your server where the player's game is, your server sends it a small datagram
from its own port so your router lets the player in, and the player's game connects. The log
says `outside at 203.0.113.7:46060: players from the server list get through the router`.

A router (or a mobile network) that shows another port to each address cannot be punched
through: the log says `the router shows this server at another port to each address`, and the
server is listed only when the portal reaches it directly, so forward the port or turn on UPnP.
Your server learns a player's address only when that player joins it.

`reach` on the console shows how the server is reached now, for example
`home network on UDP 46070 · UPnP off · outside 203.0.113.7:46060 (punchable)`.

## Relays

A relay you host on a machine with a public address takes players in for your server: the
server connects out to it, so no port is forwarded and nobody sees your home address. The whole
guide: [Hosting behind a relay](relay.md). All three are read at start.

| Command | What it does | Console |
| --- | --- | --- |
| [`set sv_relay "host:port ..."`](ref:setting/sv_relay) | Up to four relays' link addresses (each relay's `relay_link`), separated by spaces. Not set: no relay | restart |
| [`set sv_relay_secret "romevi_rs_..."`](ref:setting/sv_relay_secret) | The secret `romevi-relay init` printed, the same as relay.cfg's `relay_secret`. Needed with `sv_relay`; never shown anywhere | restart |
| [`set sv_relay_direct on\|off`](ref:setting/sv_relay_direct) | Also let players from the internet connect to the server's own port. `off` when not set: only this PC and your home network connect directly | restart |

```cfg
endpoint_add_udp "0.0.0.0:46060"
set sv_relay "203.0.113.5:46070"
set sv_relay_secret "romevi_rs_..."
```

Behind relays (with `sv_relay_direct off`) the server does not ask STUN servers where it is
outside, does not punch through the router and does not ask the router for a port (`sv_upnp on`
only gives a warning): the relays are the way in. A server behind a relay on another machine
must listen on every address (`0.0.0.0`), not `127.0.0.1`. A development server
(`development_mode on`) takes a relay on this PC only, since it lets in players without an
account. `relays` on the console lists each relay: linked or not and why, where players
connect, the round trip, the players through it and what it refused.

## Players

| Command | What it does | Console |
| --- | --- | --- |
| [`sv_maxclients n`](ref:command/sv_maxclients) | Player slots, 1 to 2048. 8 when not set | live |
| [`set voice_radius m`](ref:setting/voice_radius) | How far proximity voice carries, 1 to 100 metres. Off when not set. Resources may give players other ranges and voice channels | live |
| [`set sv_connecting_max n`](ref:setting/sv_connecting_max) | The most players resources may hold while they connect (a check, a queue), 0 to 2048. 128 when not set; 0 turns holding off. One more is not held | live |
| [`set sv_connections_per_address n`](ref:setting/sv_connections_per_address) | The most connections open at once from one IP address, 1 to 4160. 0 when not set: then the default of 32 holds. Each player's PC holds two (the game's and the launcher's) | restart |
| [`set sv_shared_addresses "list"`](ref:setting/sv_shared_addresses) | The addresses or networks of a proxy or DDoS protection service that forwards players from its own addresses, up to 16, separated by spaces: each may hold every slot's connections. Not set: none | restart |

```cfg
sv_maxclients 32
set voice_radius 30
set sv_connecting_max 200
```

A player that a resource holds while they connect takes no slot of `sv_maxclients`: a queue
can hold more players than the server has slots. `status` counts them (`· 3 connecting`).

### Connections from one address

Every player's PC opens two connections to the server, the game's and the launcher's, and one
more for a moment while the game reconnects. By default the server takes at most 32 at once from
one address, and about two new ones a second (20 in ten seconds); it checks that an address is
real before a connection counts. An IPv6 address counts as its whole /64 network.
`sv_connections_per_address` sets another limit, lower or higher:

```cfg
# Two players' PCs behind one home router, with room to reconnect.
set sv_connections_per_address 6
```

```cfg
# An internet café or a dormitory with up to 40 players behind one address.
set sv_connections_per_address 120
```

Players who are signed in are counted per account, not per address: once a player's launcher
or game has shown a valid sign-in ticket, its connection no longer counts toward its address
(each account holds at most four that way: the game, the launcher, and one of each
reconnecting). So on a server with accounts, any number of signed-in players can share one
address with the default limit; the limit holds the connections that have not signed in yet.
Players without an account (a server with a join key) are always counted by their address.

Allow three for each player you expect behind one address who is not signed in. Players in one
household, a dormitory, an internet café, a campus or behind a mobile network's shared address
share one address. All players behind a proxy or a DDoS protection service that forwards their
packets from its own addresses share a few: list those with `sv_shared_addresses` instead
([Behind a proxy or DDoS protection](#behind-a-proxy-or-ddos-protection)). How fast an address
may open connections follows the limit: it may open all of them within ten seconds, so a full
café gets back in quickly after a restart.
The limit goes up to 4160, every connection the server takes (two for each of 2048 players, and
room for those joining).

What a high value gives up: one machine can then hold that many connections at once without
ever joining, and each costs the server memory and a thread. Raise it only as far as the
players behind one address need.

One connection more is refused before it costs the server anything, and that player's game says
the server is full. When the limit turns connections away, the log says so once a minute
(`refused 12 connection attempts over the limit per address`): raise it if those are your
players. This PC is never counted, and players who come through
[your own relays](relay.md) count by their own address. Read at start.

### Behind a proxy or DDoS protection

How players reach the server through a protection service decides what to set:

1. **The protection keeps players' addresses** (most hosting providers' filtering, which drops
   attacks in front of your machine and lets players' packets through as they are): nothing to
   set. Every player is counted by their own address.
2. **Your own relay on the protected machine** ([Hosting behind a relay](relay.md)): players
   keep their own addresses at your server, through the relay's sealed link. Nothing to set.
3. **A service that forwards players from its own addresses** (a UDP proxy): every player
   then looks like one of a few addresses. List those addresses with `sv_shared_addresses`:

```cfg
# The proxy's addresses: one address, an IPv4 network and an IPv6 network.
set sv_shared_addresses "203.0.113.7 198.51.100.0/24 2001:db8:5::/48"
```

Each address in the list may hold the connections of every slot (two for each slot of
`sv_maxclients` and 64 for those joining: 4160 at 2048 slots) and open them as fast (all of
them within ten seconds, so a full server refills in well under a minute after a restart). The
numbers follow `sv_maxclients` when you change it on the console. Inside a listed network each
address is still counted on its own (an IPv6 address as its /64 network), and every address
not in the list keeps the limit of `sv_connections_per_address`. Up to 16 entries; a network
may be no wider than an IPv4 /16 or an IPv6 /32, so a typo cannot lift the limit for the whole
internet: a wider one, or an entry that is not an address, stops the server at start with a
line that says why. Read at start.

What you give up: before players sign in, the server can no longer tell those behind the
service apart, so the service's own limits per player are what stands between one attacker and
the server's connections. Signed-in players are counted per account as everywhere (see
[Connections from one address](#connections-from-one-address)).

What more players cost the server is measured under [Population](#population).

## World

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set world_weather hash`](ref:setting/world_weather) | The weather at start, as the game's weather hash (a number). `0` or not set: the game's own weather | not set | restart |
| [`set resources_set_weather_time on\|off`](ref:setting/resources_set_weather_time) | Whether resources may set the main world's weather, time of day, clock speed and stop its clock | off | live |

With `resources_set_weather_time` off, every player's game in the main world follows the
server's clock and weather. The clock runs 30 times faster than real time and is saved in
`db/world.sqlite`; the weather is `world_weather`.

Turned on, resources may set the main world's weather (at once or over a while), its time of
day, how fast its clock runs, and stop it, as they can for every other routing bucket. The
server's clock and weather are where the first change starts from, and the main world follows
them until a resource changes something. Nothing a resource set is kept across a restart: after
one, the main world has the server's clock and weather again until a resource sets them. Turning
the setting off while the server runs gives the main world back to the server's clock and
weather at once. With it off, a resource that tries gets an error that names the setting.

```cfg
# A weather and time resource runs the main world's sky.
set resources_set_weather_time on
ensure weather
```

Every game also has the police turned off: there is no wanted level on a ROME VI server.

The valid weather hashes of GTA VI are not listed in these guides yet.

## Population

How many pedestrians and cars fill the streets, and how the shared streets are shared.

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set population_crowd n`](ref:setting/population_crowd) | Pedestrians, 0 to 1.5. 1 is the game's own density | 1 | live |
| [`set population_traffic n`](ref:setting/population_traffic) | Traffic, 0 to 1.5 | 1 | live |
| [`set street_cell_peds n`](ref:setting/street_cell_peds) | Shared pedestrians a 128 m square of the map may hold, 0 to 64 | 12 | live |
| [`set street_cell_vehicles n`](ref:setting/street_cell_vehicles) | Shared cars that drive a square may hold, 0 to 64 | 8 | live |
| [`set street_cell_parked n`](ref:setting/street_cell_parked) | Shared parked cars a square may hold, apart from the traffic, 0 to 64 | 16 | live |
| [`set street_player_peds n`](ref:setting/street_player_peds) | Shared pedestrians one player's game may simulate, 0 to 256 | 48 | live |
| [`set street_player_vehicles n`](ref:setting/street_player_vehicles) | Shared cars that drive one player's game may simulate, 0 to 256 | 32 | live |
| [`set street_player_parked n`](ref:setting/street_player_parked) | Shared parked cars one player's game may simulate, 0 to 256 | 64 | live |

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
car count with the car, not against the pedestrian limits. Parked cars have limits of their own,
so a car park does not crowd the traffic out of a square, nor the traffic a car park. Setting
**both** `street_cell_peds` and `street_cell_vehicles` to 0 turns sharing off, parked cars too:
each game's streets are its own again, whatever a resource does to a routing bucket. The server
holds at most 2048 street entities in all, half of the world's 4096, so resources keep room.

A player's game keeps its own pedestrians and cars in a square another game fills until that
game's copies have arrived (10 seconds at most), so a street does not empty while they come. A
car that moves with nobody in it, the game's traffic before it got its driver, is never shared,
and the game's own population takes it away (it is never removed by force). When a game
loses a pedestrian or car it simulates (the game removed it), another player's game near it takes
it over, never straight back to the game that lost it.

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

Servers above 128 players have not been measured yet. Every player's sync still takes that one
lock, so going by the figures at 128, the lock would be busy all of the time somewhere between
about 900 and 1600 players: `sv_maxclients` accepts up to 2048, but watch `status` as a server
grows past a few hundred.

## Map and places

What exists in every player's game: the map, each kind of place, the game's activities and its
street events. Each is a switch: `on` or `off` (also `1`/`0`, `true`/`false`, `yes`/`no`).

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set map_revealed on\|off`](ref:setting/map_revealed) | The whole map uncovered: no fog on the radar or the pause map. Off fogs the map again, places already visited included | on | live |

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

**Gas stations.** With `gas_stations off` there is no refuelling, no prompt and no payment at the
game's gas stations; the pumps stay where they are, as props. Until this kind of place opens on
servers, that is so with the switch on too: nothing at a pump fills a tank yet. See
[Fuel](#fuel) for what that means for your players' cars.

**The map works today.** With `map_revealed on` each game uncovers the whole map once the player
is in the world: it walks the map in the first seconds and lifts the fog wherever it is still
there, on the radar and the pause map alike. It does so once per session, and again when you turn
the setting on. Turned off, the map is fogged again within a few seconds, and that includes the
places the player has already visited: they are uncovered again by going there. The game's
"Explore Leonida" entry, which the game shows when it has nothing else on offer, is never on the
map: there is no switch for it. Each game checks the game's own code first and changes nothing
it does not recognise. Its log (`framework.log`) says what it did in `map:` lines, such as
`map: fog of war revealed (… regions opened, … points checked)`.

**Place icons.** The game's own story keeps whole kinds of places off the map until its missions
open them: cash machines, shops, property and a few more. In ROME VI the story never gets that
far, so each game lifts those holds once the player is in the world, and lifts them again if the
story holds them again. A kind whose switch is off is held by ROME VI itself as well, so its icons
leave the map whatever the story does, and come back when you turn the switch on:

- `atms off` holds cash machines, `real_estate off` holds property for sale.
- The game has one map category for all its shops, so shop icons leave the map only when every
  shop switch is off (`gun_shops`, `clothing_shops`, `barbers`, `tattoo_shops`, `pawn_shops`,
  `jewelry_stores`, `convenience_stores`, `liquor_stores`, `mod_shops`). One shop type off on its
  own keeps the shop icons.
- `activities off` (the default) holds the activities' locations and the basketball courts: their
  icons are gone, as the activities themselves cannot start on a server yet. Turn `activities on`
  to show them.
- The collectibles, the stunt jumps, the photo ops and the scooter rentals follow their own
  switches, in [Game systems](#game-systems) below.

The game's log says what was held and what was lifted in `places:` lines, such as
`places: holding atms (1C7A8485) (own): atms off`.

**The places themselves are not yet active.** Their switches are read and sent to every game
today, but no place opens yet. A kind of place opens in a later update, once everything bought
there goes through your server and every other player sees it: what a player wears, the weapons
they carry, how their car looks. Until then, apart from the icons above, every place works as it
does in the game today, whatever its switch says. `real_estate` stays off by default even then:
buying a home needs the server to keep who owns which house, which is a feature of its own.

## Other players' bodies

Each player's game reads how its player's body is posed (the arms, the legs, the spine, the
head: the bones the game's animation moves) and sends it to your server about twenty times a
second while another player is within 300 metres. The server passes
each pose on to the games near that player: the four nearest within 40 metres with every view,
the next ten within 60 metres every other view, the next twenty within 150 metres every third,
and no one farther. Each game shows it on that player's stand-in, a moment behind as it shows
where the player is, so a player who aims, waves, leans or sits looks the same to everyone.

Each pose also carries the clips its body plays (an emote, a dance, a phone call), and each game
plays them on the stand-ins at the same point.

A pose takes at most about a kilobyte. Your console's `status` counts them as `body_poses`.
With many players close together this is the largest part of what your server sends. Every
server shares the poses and their clips: there is no switch for either.

Sitting is shared in another way: a player who sits on a seat of the game's is sat
on that seat in every game, by the game's own scenario, instead of being
drawn sitting in the air above it. A game says where its player sits only when that changes, and
your server takes a seat only within two metres of where the player is, at most four new seats
in ten seconds a player.

A game shows a pose only on a stand-in whose body is built like the player's own (the same
model), and never during the moment a hit is shown on it: the flinch is the game's. Its log
(`framework.log`) says what it does in `body poses:` lines.

## Game systems

Parts of the game every player has, each a switch like the places'. Defaults keep the game as
players know it. The story's character switch wheel is always disabled: switching the story's
characters has no meaning on a server, so it has no switch. A resource can turn any of them (and any
kind of place) on or off for one player with `player:SetGameSystem`, or for one routing bucket
with `bucket:SetGameSystem`; what it sets wins over your switch there until the resource takes it
back or stops.

| Command | What off does | Default | Console |
| --- | --- | --- | --- |
| [`set phone on\|off`](ref:setting/phone) | The phone key is disabled: the phone cannot be taken out. One already in hand stays until the player puts it away | on | live |
| [`set phone_camera on\|off`](ref:setting/phone_camera) | The phone's camera key is disabled | on | live |
| [`set weapon_wheel on\|off`](ref:setting/weapon_wheel) | The key that opens the weapon wheel is disabled; the weapon in hand stays | on | live |
| [`set emote_wheel on\|off`](ref:setting/emote_wheel) | The key that opens the emote wheel is disabled | on | live |
| [`set stunt_jumps on\|off`](ref:setting/stunt_jumps) | Stunt jumps do not trigger, and their icons leave the map | on | live |
| [`set collectibles on\|off`](ref:setting/collectibles) | The collectibles' icons leave the map | on | live |
| [`set photo_ops on\|off`](ref:setting/photo_ops) | The photo ops' icons leave the map | on | live |
| [`set police_incidents on\|off`](ref:setting/police_incidents) | The game is told to start none of its own police incidents, investigations or police that appear on their own | on | live |
| [`set police on\|off`](ref:setting/police) | Off: no player is ever wanted. On: each player's game runs its own police (see below) | off | live |
| [`set robberies on\|off`](ref:setting/robberies) | The game's own robberies (cash machines, stores, armored cars). Not yet active | off | live |
| [`set money_hud on\|off`](ref:setting/money_hud) | The cash and the bank leave the HUD, for a server whose resources show money their own way. Always off with `money_enabled off` | on | live |
| [`set health_hud on\|off`](ref:setting/health_hud) | The health bar leaves the HUD, for a server whose resources show health their own way | on | live |
| [`set stamina on\|off`](ref:setting/stamina) | Stamina never runs out, and its bar leaves the HUD | on | live |
| [`set rentals on\|off`](ref:setting/rentals) | The game's scooter rentals stay held, like a kind of place whose switch is off: their icons leave the map | on | live |
| [`set trunk_loot on\|off`](ref:setting/trunk_loot) | The items the game stocks in cars' trunks are taken away, so players cannot pick up the game's goods outside your economy. The trunk still opens. A car emptied stays empty when you turn it on again | on | live |
| [`set body_loot on\|off`](ref:setting/body_loot) | Nobody can search a person who is dead or knocked out, player or not (see below). Not checked in the game yet | on | live |
| [`set weapon_drops on\|off`](ref:setting/weapon_drops) | Nobody leaves a weapon behind when they die or are knocked out (see below). Not checked in the game yet | on | live |
| [`set personal_vehicles on\|off`](ref:setting/personal_vehicles) | The game's own personal-vehicle system is held, as the cash machines are with `atms` off. Not checked in the game yet | on | live |
| [`set wasted_screen on\|off`](ref:setting/wasted_screen) | Off, with `death_system` on: no Wasted text and no red screen while a player is dead. The rest of the HUD is not drawn either until they live again. Not checked in the game yet | on | live |
| [`set combat_roll on\|off`](ref:setting/combat_roll) | A dodge roll the game itself does not have. On: Jump while aiming rolls the player the way they move (see below). Off by default | off | live |
| [`set reduced_vehicle_damage on\|off`](ref:setting/reduced_vehicle_damage) | The game's normal vehicle damage. On: the vehicle a player drives takes less damage and deforms less (see below). Off by default | off | live |
| [`set game_hud on\|off`](ref:setting/game_hud) | The game's own HUD leaves the screen whole, for a server whose resources draw their own | on | live |
| [`set minimap on\|off`](ref:setting/minimap) | The game's minimap leaves the screen whole | on | live |
| [`set death_system on\|off`](ref:setting/death_system) | On: a dead player sees the game's own death screen and comes back by themselves. Off: neither; a resource does everything | on | live |
| [`set death_respawn_ms <milliseconds>`](ref:setting/death_respawn_ms) | How long a player lies dead before they come back by themselves, 0 to 600000 | 8000 | live |
| [`set death_respawn_points "<x y z heading, ...>"`](ref:setting/death_respawn_points) | Where they come back: the nearest of these. Without any, near where they died | none | live |
| [`set death_filter on\|off`](ref:setting/death_filter) | Off, with `death_system` on: the death screen without its grey look | on | live |
| [`set minimap_auto_hide on\|off`](ref:setting/minimap_auto_hide) | On: whether the minimap hides when a player stands still is their own choice in the game's settings. Off: your server keeps it on for everyone | on | live |
| [`set story_door_locks on\|off`](ref:setting/story_door_locks) | On: the doors the game's story keeps locked stay locked. Off: every game opens them, except the doors a resource locks with the `Door` class | off | live |

The game no longer draws other players' names over their heads: a resource that wants names
draws its own. An older `set name_plates` line is skipped with a note in the log.

```cfg
# No phone and no weapon wheel; the stunt jumps' icons gone.
set phone off
set weapon_wheel off
set stunt_jumps off
```

What the game locks behind the story's progress is open to every player; each kind has its own
switch. Off: the game's own locks count again. [Unlocks](unlocks.md) says what that looks like
and what stays locked.

| Command | What it opens | Default | Console |
| --- | --- | --- | --- |
| [`set unlock_weapons on\|off`](ref:setting/unlock_weapons) | Every weapon, weapon kit and weapon variant | on | live |
| [`set unlock_weapon_attachments on\|off`](ref:setting/unlock_weapon_attachments) | Optics, muzzles, stocks, barrels, magazines, grips and the other parts fitted to a weapon | on | live |
| [`set unlock_weapon_skins on\|off`](ref:setting/unlock_weapon_skins) | A weapon's looks: decorations, patterns, tints and finishes | on | live |
| [`set unlock_vehicle_parts on\|off`](ref:setting/unlock_vehicle_parts) | Every vehicle part that is not a livery, a wheel or a paint: body kits, bumpers, exhausts, spoilers, engine and other upgrades, lights, interiors | on | live |
| [`set unlock_vehicle_liveries on\|off`](ref:setting/unlock_vehicle_liveries) | Every livery, in both of the layers a vehicle can wear | on | live |
| [`set unlock_vehicle_wheels on\|off`](ref:setting/unlock_vehicle_wheels) | Every rim, wheel and tyre | on | live |
| [`set unlock_vehicle_paints on\|off`](ref:setting/unlock_vehicle_paints) | Every respray, wheel colour and interior colour | on | live |
| [`set unlock_clothing on\|off`](ref:setting/unlock_clothing) | Every garment, shoe, hat, pair of glasses, piece of jewellery, accessory and costume | on | live |
| [`set unlock_hair on\|off`](ref:setting/unlock_hair) | Hair, facial hair and eyebrows, and their colours | on | live |
| [`set unlock_makeup on\|off`](ref:setting/unlock_makeup) | Make-up | on | live |
| [`set unlock_tattoos on\|off`](ref:setting/unlock_tattoos) | Every tattoo | on | live |
| [`set unlock_radio on\|off`](ref:setting/unlock_radio) | The radio station and the songs and shows the story adds later. Not checked in the game yet | on | live |

```cfg
# A server where players earn their weapon looks and liveries.
set unlock_weapon_skins off
set unlock_vehicle_liveries off
```

The game's own prompts for its player actions are switches too, each on by default; off switches
the prompt and its action off in every player's game. A prompt you never turn off is never
touched. **Not checked in the game yet:** which value of the game's switch means off is not known
for certain: if a prompt still shows while off, a later build fixes the switch.

| Command | The game's prompt for | Default | Console |
| --- | --- | --- | --- |
| [`set vehicle_call_prompt on\|off`](ref:setting/vehicle_call_prompt) | Calling, finding and towing a personal vehicle | on | live |
| [`set trunk_prompt on\|off`](ref:setting/trunk_prompt) | A trunk's loadout, its long guns and its storage | on | live |
| `rob_prompt`, `loot_prompt`, `pickup_prompt`, `seat_rest_prompt`, `order_food_prompt`, `tip_prompt`, `lift_prompt`, `hold_hands_prompt`, `restrain_prompt`, `talk_prompt`, `hail_prompt`, `pick_lock_prompt`, `clone_key_prompt`, `revive_prompt`, `surrender_prompt`, `hand_over_weapon_prompt`, `photo_studio_prompt`, `security_system_prompt` | Robbing, looting, picking up, resting on a seat, ordering food, tipping, lifting, holding hands, restraining, talking, hailing, picking a lock, cloning a key, reviving, surrendering, handing a weapon over, the photo studio, a security system | on | live |

```cfg
# No personal vehicles of the game's own: the system, the call and the trunk.
set personal_vehicles off
set vehicle_call_prompt off
set trunk_prompt off
```

The phone's stock apps have switches of their own; off hides an app (a resource can still show,
take or hide one for one player with `player.Phone:SetApp`):

| Command | What off does | Default | Console |
| --- | --- | --- | --- |
| [`set phone_contacts on\|off`](ref:setting/phone_contacts) | The stock Contacts app's tile is hidden. On, its tile opens nothing, or the contacts a resource gives the player: the stock Contacts app can end the game in free roam, so it is never shown as the game has it | on | live |
| `set phone_app_messages on\|off`, and `phone_app_vehicles`, `phone_app_taxi`, `phone_app_camera`, `phone_app_payments`, `phone_app_fitness`, `phone_app_gallery`, `phone_app_photos`, [`phone_app_news`](ref:setting/phone_app_news), `phone_app_weather`, `phone_app_realestate`, `phone_app_video`, `phone_app_settings` | That stock app's tile is hidden | on | live |

```cfg
# No story news and no real estate on the phone.
set phone_app_news off
set phone_app_realestate off
```

A change on the console reaches every game within a few seconds. Each game writes what it did to
its log (`framework.log`) in `systems:` lines, such as
`systems: keys disabled: phone, character_wheel; keys left to the game: phone_camera, weapon_wheel, emote_wheel`,
`systems: stamina unlimited, its bar hidden; focus off on a server, its bar hidden` or
`systems: hud: cash hidden (money_hud off)`.

**Focus is always off.** Focus, the ability that slows the world around a player, never works
on a server: in a shared world no player may slow time for the others. There is no switch for
it, and a resource cannot give it to a player. Its bar never shows.

**The HUD.** `money_hud`, `health_hud` and `stamina` off take their part off the game's own HUD in each
player's game, within a second of the change and again whenever the game makes its HUD
anew. Turned on again, the game shows them as it always does. The cash and bank on the pause
map's pages stay. A game that cannot find a part of its HUD where it expects it leaves it alone
and says so in its log (`systems: hud: bank not reached yet: ...`).

**The game's screens.** `game_hud` and `minimap` off take the game's own HUD or its minimap off
each player's screen whole, within a second, and again if the game makes them anew. On again
(or when the player leaves your server), they come back as they were. `minimap_auto_hide` is
about the game hiding the minimap when the player stands still. That is each player's own choice
in the game's settings; off, your server keeps the minimap on for everyone but those who turned
it off there.

**Deaths and doors.** With `death_system on` (the default) a dead player sees the game's own death
screen and comes back by themselves after `death_respawn_ms`, with full health; weapons and money
stay. They come back at the nearest of your `death_respawn_points`, or without any where they last
stood safely on foot, 25 to 300 metres from where they died. `death_filter off` and
`wasted_screen off` take single parts off that screen; which of the game's screen effects make up
the grey look is still being confirmed, so a player may see part of it for a moment. A resource
that spawns the player first always wins, and a game mode with deaths of its own turns the system
off for its players by itself. `death_system off` leaves everything to your resources: **without
one that spawns players, the dead stay dead.** The automatic respawn is not checked in the game
yet. `story_door_locks` off (the default) opens the doors the game's story keeps locked,
within a few seconds of a join; a door a resource locks with the `Door` class stays as your
server says. About one locked door in ten is held shut by the game in another way and may stay
shut. Turning it on again gives the opened doors their locks back. Each game logs what it
did (`systems: screens: hud taken off (game_hud off)`, `systems: doors: N of the story's
doors locked, N asked to open now; N kept locked for the server, of N doors`).

**Police.** With `police off` (the default) no player is ever wanted: your resources decide what a
crime costs, if anything. `police on` gives each player's game the game's own wanted level and
chases back. A car your resources make for a player is a player's own car to that police, never
a stolen one: driving it is no crime. That police is not shared: other players do not see the officers chasing someone,
and your server does not know anyone's wanted level, so a resource cannot read or change it. Use
it for a server where that is good enough; for police that every player sees, build it in a
resource. `police_incidents` is a separate switch: it is about the game's own police life on the
streets, not about a player's wanted level. Each game is told on its own, so with the streets
shared, what one game's police do is not shared with the others either way.

**The combat roll.** `combat_roll on` gives every player a dodge roll the game itself does not
have: pressing Jump while aiming rolls them about three metres along the way they move (or face,
when they stand), in about a second, their weapon still pointed where they aimed. The roll stops
early at walls, glass, cars and people, at a step higher than 0.45 m, a drop deeper than 0.7 m and
wherever the ground is not known, and a hit ends it. There is no grapple during a roll. It needs
`body_poses` on (the default): the tumble is the player's own body pose, so the other players see
it with the rest of their pose. Each game first learns which bones its character's body moves,
so for a moment after a player joins or changes their look, Jump stays a jump. Each game writes
`combat roll:` lines to its log (`framework.log`): when a roll started, why it ended or why it
could not start.

```cfg
# A server for shooting: everyone may roll.
set combat_roll on
```

**Vehicle damage.** The game has a gameplay setting of its own that reduces the damage to the
player's vehicle. On your server you decide it, for everyone: with `reduced_vehicle_damage off`
(the default) every vehicle takes the game's normal damage, and with it on, every vehicle a player
drives takes less. A player's own choice has no effect while they are on your server, and its row
is not in the game's Settings screen there. Nothing of the player's settings is changed: off your
server their own choice counts again. Not checked in the game yet.

```cfg
# Cars that last longer, for everyone.
set reduced_vehicle_damage on
```

**Never on a server: the kill shot and crash cameras.** The game's camera settings let a player
choose how often a kill shot or a vehicle crash takes over the camera, in slow motion. On a server
neither ever plays, whatever the player chose, and the two rows are not in the game's Settings
screen: they would take a player out of a world that goes on without them. There is no switch for
this. In the story both are the player's own choice again. Not checked in the game yet.

**Not yet active.** `robberies` is read and sent to every game, and a resource can set it for
one player, but it changes nothing in the game yet: the game's robberies cannot run on a server
yet. Your server.cfg can carry it already; it will not need to change when it becomes active.

**Bodies and their weapons.** `body_loot off` stops the searching of people who are dead or
knocked out: the game treats each of them as already searched, so it offers no search, and no
money and no item comes from them. `weapon_drops off` stops their weapons from falling, the one
in their hand and a holstered one; a weapon is not shot out of a living person's hand either.
Both hold for players and for everyone in the game's streets, the story and your resources, and
you can turn either off alone.

- Turning `weapon_drops` off does not clear the ground: a weapon that already lies there stays
  until the game clears it away, and can be picked up. Turning `body_loot` off closes the bodies
  that lie there within a moment; turning it on opens them again.
- What a resource gives, places or drops on purpose is not touched, and neither is robbing a
  person who is up (`rob_prompt`) or a car's trunk (`trunk_loot`).
- `loot_prompt off` hides the game's loot prompt everywhere. For bodies alone use `body_loot`.
- With a player's own rule from a resource (`player:SetGameSystem`), the rule is for what that
  player's game shows: with `weapon_drops` off for one player, the others still see weapons fall.
  A weapon the game drops by itself lies in one game only, and players do not share it.
- The game has no report of a searched body, so there is none for your server to refuse. A player
  with a changed game could still claim money their game says it found: `money_from_game off`
  refuses all money the game hands out by itself.

```cfg
# Nothing to gain from a body.
set body_loot off
set weapon_drops off
```

**Always off on a server.** Some parts of the game never run on a ROME VI server and have no
switch: the story's missions and what starts them, the tutorials, random encounters written as
missions, and saving the story's progress. The shops' counters, the robberies, the activities,
buying property and refuelling are programs of the game's own that a server does not run yet;
their switches are ready for when they can.

## Fights

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set hit_rewind_ms n`](ref:setting/hit_rewind_ms) | How far back the server looks when it judges a shot, 0 to 1000 ms | 200 | live |

The server is the referee. When a player shoots, the server judges the hit against where the
target was when the shooter saw it, looking back at most this far. A higher value is fairer to
players on slow connections, and gives a target less time to get behind cover. Your resources
set the rest of the rules (damage, teams); see the developer guide's
[Fights and damage](../developers/fights.md).

```cfg
set hit_rewind_ms 250
```

### What the server checks of fights

The players' games report their shots, blasts and health, and the server checks them. Each check
takes the same three words:

- `off`: not checked.
- `log`: nothing changes for your players, and the server's log says what did not pass. This is the
  default.
- `refuse`: what does not pass does not count. The player's own game is never changed.

Play with `log` for a while. When ordinary play on your server gives no such lines, set `refuse`.
How the checks work is not described here, and a player is not told about them.

| Command | What it is for | Default | Console |
| --- | --- | --- | --- |
| [`set shot_check off\|log\|refuse`](ref:setting/shot_check) | Hits | log | live |
| [`set blast_claim_check off\|log\|refuse`](ref:setting/blast_claim_check) | Explosions and fires | log | live |
| [`set player_health_check off\|log\|refuse`](ref:setting/player_health_check) | Players' health | log | live |
| [`set blast_claim_reach n`](ref:setting/blast_claim_reach) | Part of the check of explosions and fires, in metres | 150 | live |
| [`set blast_claims_per_minute n`](ref:setting/blast_claims_per_minute) | Explosions and fires one game may report in a minute; 0 for no limit | 120 | live |
| [`set player_max_health n`](ref:setting/player_max_health) | The most a player's maximum health may be. Raise it when your resources raise health | 200 | live |
| [`set health_regen_from_game n`](ref:setting/health_regen_from_game) | How fast health may come back by itself, a second | 5 | live |
| [`set weapons_from_game on\|log\|off`](ref:setting/weapons_from_game) | Whether hits count with weapons your resources did not give (`player:GiveWeapon`) | on | live |

## Visibility and cover

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set visibility on\|off`](ref:setting/visibility) | Whether walls hide players and entities from each game: what a player cannot see is not sent to their game | on | live |
| [`set visibility_lookahead_ms n`](ref:setting/visibility_lookahead_ms) | How far ahead the server looks for someone coming round a corner, 0 to 2000 ms | 750 | live |
| [`set visibility_margin n`](ref:setting/visibility_margin) | How far round a player's eyes and round a target the server tries, 0 to 10 m (doubled in a vehicle) | 3 | live |
| [`set visibility_hold_ms n`](ref:setting/visibility_hold_ms) | How long someone stays shown after they were last in sight, 0 to 10000 ms | 1500 | live |
| [`set visibility_near n`](ref:setting/visibility_near) | Always shown within this, 0 to 50 m | 10 | live |
| [`set visibility_rays n`](ref:setting/visibility_rays) | The most sight checks one view may cost, 50 to 5000; past it, the rest are shown | 600 | live |
| [`set hit_cover off\|log\|refuse`](ref:setting/hit_cover) | What a hit through a wall gets: `log` takes it and logs it, `refuse` refuses it | log | live |
| [`occluder <name> <x> <y> <z> <sizeX> <sizeY> <sizeZ> [heading]`](ref:command/occluder) | A box that blocks sight, in every bucket; the same name replaces it | | live |
| [`occluder_remove <name>`](ref:command/occluder_remove) | Takes a box away | | live |
| [`set occlusion_map file`](ref:setting/occlusion_map) | Your own baked occlusion map, beside `server.cfg` unless the path says otherwise | `occlusion.rvo` | restart |
| [`set occlusion_published on\|off`](ref:setting/occlusion_published) | Without a map of your own, take the one ROME VI publishes on the portal | on | restart |
| [`set visibility_cache_mb n`](ref:setting/visibility_cache_mb) | Room for the occlusion map's shared cache of sight checks, 0 to 1024 MB | 64 | restart |

What blocks sight are the occlusion map (the game world's hills, walls and roofs: the one
ROME VI publishes, or your own) and boxes: yours (`occluder` lines) and your resources'
(`Occluder`). Put a
box where a wall stands (a building, the sides of an arena), and players behind it are not sent
to the games that cannot see them, so a cheat that draws players through walls has nothing to
draw. On doubt the server shows: near players, players a resource marked, and everything the
server could not check in time are always sent. The [Visibility](visibility.md) page says how
it works and how to check it.

`hit_cover` is `log` until the game's thin walls are checked: a hit no ray could make is taken,
logged on the `player` topic and counted in `visibility`. `refuse` is where it is going. An
explosion never hurts a player a box shields from it, with `log` or `refuse`.

```cfg
occluder warehouse -1010.0 -2690.0 25.0 40.0 30.0 15.0
occluder arena_wall_north -990.0 -2650.0 25.0 100.0 1.0 12.0 0
set hit_cover log
```

## Anti-cheat

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set anticheat_mode record\|live`](ref:setting/anticheat_mode) | Only record what the anti-cheat says, or raise flags | record | live |
| [`set anticheat_category_<category> record\|live`](ref:setting/anticheat_category_movement) | The same for one category while the mode is `live`: `movement`, `combat`, `entity`, `economy`, `protocol`, `integrity`, `environment`, `resource` | live | live |
| [`set anticheat_on_suspect none\|kick`](ref:setting/anticheat_on_suspect) | What the server does when a flag becomes `suspect` | none | live |
| [`set anticheat_on_confirmed ban\|kick\|none`](ref:setting/anticheat_on_confirmed) | What it does when a flag is `confirmed` | ban | live |
| [`set anticheat_ban_days n`](ref:setting/anticheat_ban_days) | How long that ban lasts, 0 (for ever) to 3650 days | 0 | live |
| [`set anticheat_trust_strong names`](ref:setting/anticheat_trust_strong) | Resources whose reports may make a player `suspect` | none | live |
| [`set anticheat_trust_proof names`](ref:setting/anticheat_trust_proof) | Resources whose reports may make a player `confirmed` | none | live |

The [Anti-cheat](anti-cheat.md) page says what flags are and what to do with them. No setting turns
the anti-cheat off.

```cfg
set anticheat_mode record
```

## Vehicles and entities

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set vehicle_fuel_use n`](ref:setting/vehicle_fuel_use) | How much fuel vehicles use, 0 to 10. 1 is the game's own amount, 0 none (see [Fuel](#fuel)) | 1 | live |
| [`set vehicle_abandon_seconds n`](ref:setting/vehicle_abandon_seconds) | How long a vehicle nobody is near stays, 0 (for ever) to 604800 s | 600 | live |
| [`set map_object_reset_seconds n`](ref:setting/map_object_reset_seconds) | How long a display case or another object of the map that players broke or looted stays so before it is whole again, 0 (until a resource puts it back or the server restarts) to 604800 s | 1800 | live |
| [`set ped_dead_remove_seconds n`](ref:setting/ped_dead_remove_seconds) | How long a dead ped or a street wreck stays, 0 (for ever) to 604800 s | 60 | live |
| [`set routing_bucket_idle_seconds n`](ref:setting/routing_bucket_idle_seconds) | How long a routing bucket nobody is in stays open, 0 (until a resource closes it) to 604800 s | 300 | live |
| [`set weather_change_seconds n`](ref:setting/weather_change_seconds) | How long a routing bucket's weather (the main world's too, when resources set it) takes to change when a resource sets it without saying how long, 0 (at once) to 600 s. Meanwhile the players see both weathers, the new one more and more | 0 | live |
| [`set resource_entity_limit n`](ref:setting/resource_entity_limit) | Vehicles, peds and objects one resource may have at once, 0 to 4096 | 1024 | live |
| [`set resource_ped_limit n`](ref:setting/resource_ped_limit) | Peds one resource may have at once, 0 to 4096 | 128 | live |
| [`set interaction_limit n`](ref:setting/interaction_limit) | Interactions (prompts of the game's own that resources put in the world) the server holds at once, 0 to 65536 | 2048 | live |
| [`set interaction_resource_limit n`](ref:setting/interaction_resource_limit) | Interactions one resource may have at once, 0 to 65536 | 256 | live |
| [`set pause_page_limit n`](ref:setting/pause_page_limit) | Pages that resources put in the game's pause menu, all together, 0 to 4096 | 64 | live |
| [`set pause_page_resource_limit n`](ref:setting/pause_page_resource_limit) | Pages of the pause menu one resource may have at once, 0 to 4096 | 16 | live |

```cfg
set vehicle_abandon_seconds 900
set resource_entity_limit 512
```

### What the server checks of the shared world

These take the same words as [the checks of fights](#what-the-server-checks-of-fights), and start
at `log` too.

| Command | What it is for | Default | Console |
| --- | --- | --- | --- |
| [`set entity_report_check off\|log\|refuse`](ref:setting/entity_report_check) | Vehicles, peds and objects as the games that simulate them report them | log | live |
| [`set silent_travel_check off\|log\|refuse`](ref:setting/silent_travel_check) | Players' movement after their game was silent | log | live |
| [`set vehicle_repair_from_game on\|log\|off`](ref:setting/vehicle_repair_from_game) | Whether a game may repair a shared vehicle by itself; `off`: only your resources do | log | live |
| [`set unknown_model_check off\|log\|refuse`](ref:setting/unknown_model_check) | Vehicles and pedestrians of a model the server does not know | log | live |
| [`set known_model_players n`](ref:setting/known_model_players) | How many portal accounts make a model known, 0 (every model is) to 16 | 3 | live |
| [`set packet_budget_check off\|log\|refuse`](ref:setting/packet_budget_check) | How much a game sends | log | live |

The server gets to know the models of the game's own streets as people play, and remembers them. A
resource lets a model in, or keeps it out, with
[`Vehicle.SetProposalAllowed`](ref:function/Vehicle.SetProposalAllowed).

### Fuel

The game has fuel of its own: an engine that runs, electric or not, slowly empties its vehicle's
tank. `vehicle_fuel_use` says how fast, for every vehicle on your server: `1` is the game's own
amount, `0.5` half of it, `2` twice, up to `10`. At `0` a tank never drops: engines use nothing,
and a tank that was shot does not run empty either (it still drips, and can still burn).

The game's gas stations do not fill a tank on a server yet, whatever `gas_stations` says. So
either let a resource refuel cars (the developer guide shows how, in
[Vehicles](../developers/vehicles.md#fuel)), or set the use to `0`:

```cfg
# Nobody runs dry.
set vehicle_fuel_use 0
```

A change reaches every game within a few seconds. Off your server the game uses fuel as it always
does. Not checked in the game yet.

### The server's radio station

A server can have its own radio station: a stream on the web that cars tuned to it play
instead of the game's radio, for everyone in them and around them. Resources put a car on it
([`vehicle:SetRadioStation('server')`](ref:method/Vehicle:SetRadioStation)).

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set radio_station_url "https://..."`](ref:setting/radio_station_url) | The station's stream. Unset or not an `https://` address on a host name: no station on the air | unset | live |
| [`set radio_station_name "name"`](ref:setting/radio_station_name) | The station's name, up to 64 characters | unset | live |

```cfg
set radio_station_url "https://radio.example.com/live.ogg"
set radio_station_name "Night Drive"
```

The stream is a site on the web, so each player is asked once, for your server, whether it may be
played, with the same prompt as for your pages' sites. Until a player allows it, the station is
silent for them; their answer is kept on their PC, and they can take it back in the launcher.

Each player's game fetches the stream itself, so it must be reachable from the internet and in
a format the game's pages play: an Ogg or MP3 stream over HTTPS is the safe choice. A change on the console
reaches every game within a few seconds. Only stream what you have the right to stream.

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

There is no setting for telemetry: it is part of every server, and neither you nor your players can
turn it off. This is what happens while someone plays on your server.

**What is recorded**, by each player's own game:

- their position and heading, ten times a second;
- what they do: shooting, aiming, melee, reloading, changing weapons, jumping, climbing, falling,
  getting in and out of vehicles, pickups, doors, and explosions and fires they cause;
- each shot's path, what it hit, the damage given and taken, and deaths;
- what your server ordered their game to do about these: damage, respawns, positions, seats,
  weapons.

Each record has the time, your server, the game's version and the ROME VI accounts of the players
it involves. Chat, voice, your resources' code and data, and your console are not recorded.

**Where it goes.** Straight from the player's game to ROME VI, never through your server. You cannot
read it, redirect it or add to it. It is kept for 90 days, for anti-cheat work.

**What players are told.** The launcher shows them what is recorded before their first join, and they
accept it to play on servers. See [Privacy and telemetry](../players/privacy.md).

**It never affects play.** When a record cannot be sent, the game goes on as always.

Nothing is sent for a server in [development mode](testing-with-bots.md), or from the game of a
player in the launcher's Developer mode.

## Money

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set money_start_cash n`](ref:setting/money_start_cash) | The cash of a portal account your server sees for the first time, 0 to 2147483647 dollars | 0 | live |
| [`set money_start_bank n`](ref:setting/money_start_bank) | Its bank balance, 0 to 2147483647 dollars | 0 | live |
| [`set money_from_game on\|log\|spend\|off`](ref:setting/money_from_game) | Whether money the game itself hands out (loot, a pawn shop's pay, a robbery) counts | log | live |
  balance your server has (their game is given it back); money the game takes and moves between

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
- The players' games show the server's cash and bank as their own (a game's bank may have room
  for less), and report what they do with
  money by themselves (pickups, shops, robberies, cash machines).
- `money_from_game` says whether money the game hands out counts. With `on` it does unless a
  resource refuses it. With `log` it does too, and the server's log says when no resource agreed
  to it. With `spend` it counts only when a resource agrees. With `off` it never does. Refused, the
  player keeps the balance your server has and their game is given it back. Money the game takes
  and moves between cash and bank counts in every case.
- With `money_enabled off`, your server keeps no money: nothing is given or changed, your
  resources' money methods answer `unsupported`, the console's `money` says money is off, and
  the cash and bank leave every player's HUD (`money_hud` is off whatever you set). The
  balances your server already keeps stay in `db/world.sqlite` and are back when you turn it on
  again. Use it when your resources keep money their own way, and turn `banks` and `atms` off
  with it: the game's own banks and cash machines would still run the game's own money.
  Set it in `server.cfg`: when you turn it off while players are in, their HUD follows at once,
  and the rest of their game once they join again. Turned on, every game is told its player's
  balances at once.

## Updates

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set sv_autoupdate on\|off`](ref:setting/sv_autoupdate) | Install newer builds by itself; off, only name them in the log | off | start only |
| [`set sv_updatechannel name`](ref:setting/sv_updatechannel) | The channel whose builds count: `release` or `dev` (Dev needs a license key whose owner has the developer role) | `release` | start only |
| [`set sv_autoupdate_restart on\|off`](ref:setting/sv_autoupdate_restart) | Restart into an installed build as soon as no player is on | off | start only |

```cfg
set sv_autoupdate on
set sv_autoupdate_restart on
```

The server looks for a newer build of its channel at start and every six hours. With
`sv_autoupdate off` it only says so in its log. With it on, it downloads the build, checks it
and keeps it ready; the next start puts it in place, and with `sv_autoupdate_restart on` the
server restarts into it by itself once nobody is playing. Your `server.cfg`,
`permissions.cfg`, `resources` and `db` are never touched. In Docker, the image is updated
instead. See [Updating](updating.md#automatic-updates).

New server builds come out on Dev first and reach Release when the ROME VI team publishes them
there. `set sv_updatechannel dev` follows the Dev builds, which are for developers: the server asks
for them with its license key, and the portal lists them only when the account that owns the
key has the developer role. Any other server set to `dev` says so once in its log and follows
`release`, so it still gets fixes. See [The Dev channel](updating.md#the-dev-channel).

## Logging

| Command | What it does | Default | Console |
| --- | --- | --- | --- |
| [`set verbosity level`](ref:setting/verbosity) | How much the log shows: `error`, `warn`, `info`, `debug` or `trace` | `info` | live, as `verbosity` |

```cfg
set verbosity debug
```

On the console, `verbosity debug resource` raises one topic only, and `verbosity default
resource` puts it back. The topics are `server`, `portal`, `update`, `player`, `admin`,
`resource`, `script`, `hook`, `event`, `command`, `setting` and `money`. See
[The console](console.md).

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

These switches are gone, and what they did is now the same on every server. A line that still
sets one is skipped with a one-line note in the log, such as
`server.cfg: body_poses was removed (other players' bodies are always shown as their own games
drew them); remove the line`, and the server starts as before. Remove the lines.

| Line | What every server does now |
| --- | --- |
| `set map_idle_entry` | The game's own "Explore Leonida" entry is never on the map |
| `set body_poses` | Other players' bodies show as their own games drew them |
| `set body_pose_clips` | The clips each body plays go with its pose |
| `set character_wheel` | The story's character switch wheel is disabled |
| `set telemetry` | Players' games record what they do and send it to ROME VI ([Telemetry](#telemetry)) |
| `set name_plates` | The game draws no names over players' heads; a resource draws its own |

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

# Game systems
set phone on
set police off

# Fights and entities
set hit_rewind_ms 200
set vehicle_abandon_seconds 600

# Money
set money_start_cash 500
set money_start_bank 0

# Updates
set sv_autoupdate on
set sv_autoupdate_restart on

# Logging
set verbosity info

# Permissions, then resources
exec permissions.cfg
ensure [core]
ensure [gameplay]
```
