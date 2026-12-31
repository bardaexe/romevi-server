---
title: server.toml, table by table
description: Every table and key of server.toml, grouped by topic, with its range, default and an example.
audience: owners
order: 3
section: Configuration
---

# server.toml, table by table

A ROME VI server is configured in files beside its program, and nowhere else. There are no
environment variables and no command-line options.

| File | What it holds |
| --- | --- |
| `server.toml` | Everything but secrets. Nothing in it is private: show it to whoever helps you |
| `permissions.toml` | Who may do what, on its own so it is easy to find. The starter `server.toml` includes it. See [Permissions](permissions.md) |
| `secrets.toml` | The license key, the secret of your relays, the RCON password, your database's password and your resources' passwords. Never share it |

`romevi-server init` writes all three, with every setting in them. Most settings can also be changed
on the console while the server runs, under the console's own names. A few are read only at start:
the license key, the address, the blocked names and the world's weather among them. The tables
below say which is which.

**Your server still has a `server.cfg`?** This version does not read it, and does not start until these
files exist, also when it updated by itself. Run `romevi-server init` in the server's folder, move your
settings over, put the license key in `secrets.toml`, run `romevi-server check`, then start the server.
[Updating](updating.md#the-configuration-is-toml-now) goes through it step by step.

## How the files work

They are written in [TOML](https://toml.io): a `[table]` line, then the `key = value` lines that
belong to it, up to the next `[table]` line.

```toml
include = ["permissions.toml"]     # other files to read, above the first table

[server]                           # a table
name = "Leonida Freeroam"          # text, in quotes

[world]
population_traffic = 0.6           # a number
map_revealed = true                # a switch: true or false, without quotes

[combat]
shot_check = "log"                 # one word of a few, in quotes

[resources]
start = ["chat", "[core]"]         # a list
```

This page writes a key with its table in front: `world.population_traffic` is the key
`population_traffic` under `[world]`. It is one table for the whole file, so write `[world]` once,
with all its keys below it. Lines that start with `#` are comments.

**Check before you start.** `romevi-server check` reads the files as the server does and says what
is wrong with them, or that they are good. It starts nothing.

**Mistakes stop the start.** A table or key the server does not know, a value of the wrong kind, a
number out of its range: the server does not start, and says every mistake of every file at once,
with the file, the line and the column.

```text
2 problems in the configuration:
  server.toml:12:1: [visibility] has no key lookahed_ms; did you mean lookahead_ms?
  server.toml:20:9: places.banks takes true or false, not text
```

**Your editor can help.** The first line of each file, `#:schema https://docs.romevi.net/schema/server.json`,
tells an editor with TOML support what the file may hold: it completes keys, explains them and
marks mistakes as you type. In Visual Studio Code, install the Even Better TOML extension. Keep the
line.

**Text files.** Save the files as UTF-8, with or without a byte order mark; lines may end the
Windows way or the Linux way. A file Windows PowerShell wrote with `>` or `>>` (UTF-16) is read
too. A file saved in an "ANSI" code page stops the server with the line that is not UTF-8: save it
again as UTF-8 in your editor. A file may be up to 64 KiB.

### More than one file

`include` lists other `.toml` files of the server's folder, read before the file's own keys. It is
written above the first `[table]` line.

```toml
include = ["permissions.toml", "city.toml"]

[world]
population_crowd = 0.5
```

- What a file says wins over what the files it includes say, and a later file of the list wins over
  an earlier one. The log says which file replaced which keys.
- Three things add up instead: the resources to start (in the order the files are read, each name
  once), blocked names, and permissions.
- An included file may include others, at most 8 deep, and each file is read once.
- `secrets.toml` is read by itself, last, and is never listed. It holds only
  [`license_key`](ref:setting/license_key) under `[server]`,
  [`relay_secret`](ref:setting/sv_relay_secret) under `[network]`,
  [`password`](ref:setting/rcon_password) under `[rcon]`,
  [`password`](ref:setting/database_password) under `[database]`, and `[variables]`; any other
  file refuses the first four. On Linux, let only the server's user read it:
  `chmod 600 secrets.toml`.

### While the server runs

`set <name> <value>` on the [console](console.md) changes a setting until the server restarts; the
file keeps it. The console has a name of its own for each setting, the one your resources read too:
the last column below gives it. There a switch is `on` or `off`, and words need no quotes.
`unset <name>` puts a setting back to its default, and a setting that is read at start only is
refused, with where to change it.

[`exec permissions.toml`](ref:command/exec) reads a file again and applies what counts at once:
settings, permissions, variables, boxes, and resources of its list that do not run yet.

In the tables, "restart" in the last column means: change it in the file and restart the server.

## Identity

| Key | What it does | Console |
| --- | --- | --- |
| [`server.name = "name"`](ref:setting/sv_hostname) | The server's name on the console, in `status` and on your server's page in the portal (to you only), up to 64 characters | `sv_hostname` |
| [`server.license_key = "romevi_sk_..."`](ref:setting/license_key) | The license key from the portal, in `secrets.toml`. Required, except on a development server | restart |
| [`server.development = true`](ref:setting/development_mode) | A development server on this PC for testing: no license key, not listed, and bots may join. See [Testing with bots](testing-with-bots.md) | restart |
| [`players.blocked_names = ["word", "..."]`](ref:setting/players.blocked_names) | Words player names may not contain, besides the built-in ones | restart |

```toml
[server]
name = "Leonida Freeroam (EU)"

[players]
blocked_names = [
    "admin",
    "moderator",
]
```

```toml
# secrets.toml
[server]
license_key = "romevi_sk_..."
```

`server.name` does **not** change what players see: the portal shows it to you alone, beside
the running server. The name in the server list, the
description, tags, country, logo and banner are set on the portal, on your server's page.

The license key is never printed in the log. Any variable whose name contains `key`,
`secret`, `token`, `password` or `connection_string` is hidden from the console too, and so is
every variable of `secrets.toml`.

## Address

| Key | What it does | Console |
| --- | --- | --- |
| [`network.listen = "ip:port"`](ref:setting/network.listen) | Where the server listens, on UDP. `"127.0.0.1:46060"` when not set | restart |

```toml
[network]
listen = "0.0.0.0:46060"
```

The server listens on one UDP port, and that port carries everything: players' games, their
launchers, voice, and the portal's check that the server can be reached. Nothing listens on
TCP. Open the UDP port in your firewalls and router ([Install](install.md#4-open-your-port)).

`0.0.0.0` listens on every address of the machine. `127.0.0.1` listens on your own PC only,
which is the safe default of the starter file.

## Reach

How players get in when your router forwards no port. Both are read at start.

| Key | What it does | Console |
| --- | --- | --- |
| [`network.upnp = true\|false`](ref:setting/sv_upnp) | Ask your router to forward the server's port (UPnP). `false` when not set | restart |
| [`network.stun = ["host:port", "..."]`](ref:setting/sv_stun) | The STUN servers that tell the server its address outside your router. Two public ones when not set | restart |

The server list the server reports to has [a section of its own](#the-server-list).

```toml
[network]
listen = "0.0.0.0:46060"
upnp = true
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

- Listen on every address, not only this PC: `network.listen = "0.0.0.0:46060"`.
- Let the system firewall take UDP 46060 (the game port) and UDP 46070 to 46077 (the
  launchers' questions) in on the virtual network's adapter too. Windows often files a VPN
  adapter under "Public networks": allow the server program there, or add rules for those
  ports.
- Keep the virtual network connected while players join. The launcher finds servers by a
  broadcast on each network; networks that carry no broadcasts (Tailscale, for one) do not show
  the server in the list. Friends then join with
  [Direct connect](../players/joining.md#direct-connect), at your PC's address in that network.

**UPnP.** With `network.upnp = true` the server asks your router to forward its UDP port, for an hour at a
time, renewed while it runs and taken back when it stops. When another PC already has that port,
the next few are tried; the server list uses the port the router gave. The log says
`the router forwards UDP port 46060 at 203.0.113.7 to this server (UPnP)`, or why not
(`no router answered (UPnP may be off on it)`): then forward the port by hand. A forward that
was already there (made by hand) is used and left in place. UPnP is off unless you turn it on:
a server never opens your router by itself.

**When no port can be opened.** Some internet providers share one public address among several
customers (often called carrier-grade NAT; the router's own address outside then lies between
`100.64.0.0` and `100.127.255.255`). A port forwarded in such a router, by hand or by UPnP, is not
open to the internet. With `network.upnp = true` the log says so when the router tells its
address outside: `that does not open the port to the internet: your internet provider shares one
public address among several customers`. The same shows when another router stands before yours;
then the port has to be forwarded on that one too. What works behind a shared address: players
from the server list, as long as `reach` says `(punchable)`, [your own relay](relay.md), or a
virtual network with your friends. Some providers give you an address of your own if you ask.

**No forwarded port at all (hole punching).** Most home routers let a datagram in only from an
address the PC inside sent to first. Every 20 seconds the server asks two STUN servers, one
after the other, where your router puts it outside (`stun.cloudflare.com` and
`stun.l.google.com` unless `network.stun` names others); that also keeps your router's way open.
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

## How often players are sent

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`network.sync_rate = 40`](ref:setting/sync_rate) | How many times a second each game sends its player's state and is sent what is near them, 20 to 60 | `40` | `set sync_rate` |

A higher rate shows the others sooner and takes more of everyone's connection, yours most of all.
Where nothing moves near a player, or a crowd is around them, they are sent 20 views a second
whatever the rate is. From 128 players on, every game is asked for 20 until fewer than 112 are on.
A game older than this setting always sends 20. If your upload is small, set `20`.

## The server list

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`network.server_list = "address"`](ref:setting/sv_server_list) | The server list this server reports to | `"https://portal.romevi.net"` | restart |

As it is, the portal's list shows your server. Name another address and the server reports there, and the
portal's list leaves it out. Leave it empty (`server_list = ""`) and no list shows it. Players can join by
address either way ([Direct connect](../players/joining.md#direct-connect)). Everything else stays with the
portal: the license, sign-in, bans and players' data.

```toml
[network]
server_list = "https://list.example.com/servers"
```

The address begins with `https://`. `http://` is taken for this PC and for private addresses
(`http://192.168.1.5:8080/servers`), to try a list out.

**What the list gets.** An HTTP `POST` with this JSON at the server's start, every `next_seconds` after, and when
a relay in front changes:

```json
{
  "format": 1,
  "state": "running",
  "run": "5f0c1a7be2d94c3f8a6b0d1e2f3a4b5c",
  "number": 12,
  "next_seconds": 30,
  "id": "0b9f6c1e-3a52-4d7c-9e0f-5a1b2c3d4e5f",
  "name": "Night Shift",
  "address": "203.0.113.7",
  "port": 46060,
  "relayed": false,
  "key": "3b1f... (64 hex digits)",
  "protocol": "42",
  "build": 15,
  "mode": "free-roam",
  "players": 18,
  "max_players": 64,
  "password": false,
  "sign_in": true,
  "launcher": true,
  "guard": "none"
}
```

| Field | What it is |
| --- | --- |
| `format` | The form of this report: 1 |
| `state` | `"running"`, or `"closed"` when the server stops. A closed report has only `format`, `state`, `run` and `number` |
| `run`, `number` | One run of the server, and the report's number in it from 1. A report with a lower number than the last one of its run came late: drop it |
| `next_seconds` | When the next report comes. Drop a server that has been silent for three times as long: a crashed one says nothing |
| `id` | The server's id on the portal; `null` until it is known |
| `name`, `mode` | The server's name and kind |
| `address`, `port` | Where games connect (UDP). `address` is `null` when the server does not know it: take the address the report came from, unless `relayed` is true |
| `relayed` | The server is behind its owner's [relay](relay.md). Never show the address the report came from: the owner hides it. With `address` `null` no relay is up |
| `key` | The server key, which a game checks when it joins |
| `protocol`, `build` | The protocol the server speaks, and its build (`null` for one built by hand) |
| `players`, `max_players` | Who is on, and the slots |
| `password` | A join key is needed |
| `sign_in`, `launcher` | Players sign in; the launcher stays open while they play |
| `guard` | What the server asks of the anti-cheat: `"none"`, `"standard"` or `"strict"` |

The report has no license key, no token, and no name, account or address of a player. The list hears the address the
report comes from, as every website does; behind a relay that is your server's own.

**What the list answers** counts only as a status: 200 to 299 means taken. A redirect is not followed. A list
that is down, slow or answers something else never disturbs the server; the log says once that it stopped
taking the reports and once that it takes them again.

A list to start from, in Python, without anything to install:

```python
import json, time
from http.server import BaseHTTPRequestHandler, HTTPServer

servers = {}  # run -> (the last report, when it came)

class List(BaseHTTPRequestHandler):
    def do_POST(self):
        size = int(self.headers.get("content-length", 0))
        if size > 16384:
            return self.send_error(413)
        try:
            report = json.loads(self.rfile.read(size))
            run, number = str(report["run"]), int(report["number"])
        except (ValueError, KeyError, TypeError):
            return self.send_error(400)
        last = servers.get(run)
        if last is None or last[0]["number"] < number:
            if report.get("address") is None and not report.get("relayed"):
                report["address"] = self.client_address[0]
            servers[run] = (report, time.time())
        self.send_response(204)
        self.end_headers()

    def do_GET(self):
        now = time.time()
        shown = [
            report for report, came in servers.values()
            if report.get("state") == "running" and now - came < 3 * report.get("next_seconds", 30)
        ]
        body = json.dumps(shown).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.end_headers()
        self.wfile.write(body)

HTTPServer(("127.0.0.1", 8080), List).serve_forever()
```

Anyone can send such a report. A public list should reach each server at its address before it shows it, limit
how much one sender may post, and give each owner an address of their own (`?token=...`; the log never shows
what follows the `?`).

## Relays

A relay you host on a machine with a public address takes players in for your server: the
server connects out to it, so no port is forwarded and nobody sees your home address. The whole
guide: [Hosting behind a relay](relay.md). All three are read at start.

| Key | What it does | Console |
| --- | --- | --- |
| [`network.relays = ["host:port", "..."]`](ref:setting/sv_relay) | Up to four relays' link addresses (the port of each relay's `link`). Not set: no relay | restart |
| [`network.relay_secret = "romevi_rs_..."`](ref:setting/sv_relay_secret) | The secret `romevi-relay init` printed, the same as `secret` in the relay's `relay.toml`. It goes in `secrets.toml`. Needed with `network.relays`; never shown anywhere | restart |
| [`network.relay_direct = true\|false`](ref:setting/sv_relay_direct) | Also let players from the internet connect to the server's own port. `false` when not set: only this PC and your home network connect directly | restart |

```toml
[network]
listen = "0.0.0.0:46060"
relays = ["203.0.113.5:46070"]
```

```toml
# secrets.toml
[network]
relay_secret = "romevi_rs_..."
```

Behind relays (with `network.relay_direct = false`) the server does not ask STUN servers where it is
outside, does not punch through the router and does not ask the router for a port (`network.upnp = true`
only gives a warning): the relays are the way in. A server behind a relay on another machine
must listen on every address (`0.0.0.0`), not `127.0.0.1`. A development server
(`server.development = true`) takes a relay on this PC only, since it lets in players without an
account. `relays` on the console lists each relay: linked or not and why, where players
connect, the round trip, the players through it and what it refused.

## The console from elsewhere (RCON)

Tools, and players in the game's chat, can use the server's console with a password. Off until you set
one. The whole guide: [The console from elsewhere](rcon.md).

| Key | What it does | Console |
| --- | --- | --- |
| [`rcon.password = "..."`](ref:setting/rcon_password) | The password, in `secrets.toml`: at least 12 characters. Whoever has it may do everything the console may. Not set: nobody can sign in | restart |
| [`rcon.listen = "ip:port"`](ref:setting/rcon_listen) | The address and TCP port for tools. `"127.0.0.1:46061"` when not set: this PC only. `""`: no port | restart |
| [`rcon.players = true\|false`](ref:setting/rcon_players) | Whether players may sign in with it too, with `/rcon` in the chat. `true` when not set | `rcon_players` |

```toml
[rcon]
listen = "127.0.0.1:46061"
players = true
```

## Players

| Key | What it does | Console |
| --- | --- | --- |
| [`server.max_players = n`](ref:setting/sv_maxclients) | Player slots, 1 to 2048. 8 when not set | `sv_maxclients` |
| [`server.threads = n`](ref:setting/sv_threads) | The most threads that serve the players, 1 to 64. 0 when not set: the server chooses, and uses only as many as the players need. See [Processor cores](#processor-cores) | restart |
| [`voice.radius = m`](ref:setting/voice_radius) | How far proximity voice carries, 1 to 100 metres. Off when not set. Resources may give players other ranges and voice channels | `set voice_radius` |
| [`voice.talking_faces = true\|false`](ref:setting/talking_faces) | Players' mouths move while they talk, in every game that plays their voice. `false`: faces stay as the game has them. Not checked in the game yet | `set talking_faces` |
| [`players.connecting_max = n`](ref:setting/sv_connecting_max) | The most players resources may hold while they connect (a check, a queue), 0 to 2048. 128 when not set; 0 turns holding off. One more is not held | `set sv_connecting_max` |
| [`players.connections_per_address = n`](ref:setting/sv_connections_per_address) | The most connections open at once from one IP address, 1 to 4160. 0 when not set: then the default of 32 holds. Each player's PC holds two (the game's and the launcher's) | restart |
| [`players.shared_addresses = [...]`](ref:setting/sv_shared_addresses) | The addresses or networks of a proxy or DDoS protection service that forwards players from its own addresses, up to 16: each may hold every slot's connections. Not set: none | restart |

```toml
[server]
max_players = 32

[players]
connecting_max = 200

[voice]
radius = 30
```

A player that a resource holds while they connect takes no slot of `server.max_players`: a queue
can hold more players than the server has slots. `status` counts them (`· 3 connecting`).

### Connections from one address

Every player's PC opens two connections to the server, the game's and the launcher's, and one
more for a moment while the game reconnects. By default the server takes at most 32 at once from
one address, and about two new ones a second (20 in ten seconds); it checks that an address is
real before a connection counts. An IPv6 address counts as its whole /64 network.
`players.connections_per_address` sets another limit, lower or higher:

```toml
[players]
# An internet café or a dormitory with up to 40 players behind one address.
connections_per_address = 120
```

Players who are signed in are counted per account, not per address: once a player's launcher or
game has shown a valid sign-in ticket, its connection no longer counts toward its address (each
account holds at most four that way: the game, the launcher, and one of each reconnecting). So on
a server with accounts, any number of signed-in players can share one address with the default
limit, and it holds only the connections that have not signed in yet. How many new connections an
address may start in ten seconds still counts for everyone. Players without an account (a server
with a join key) are always counted by their address.

Allow three for each player without an account you expect behind one address: a household, a
dormitory, an internet café, a campus, or a mobile network that gives many phones one address.
How fast an address may
open connections follows the limit: it may open all of them within ten seconds, so a full café
gets back in quickly after a restart. The limit goes up to 4160, every connection the server
takes (two for each of 2048 players, and room for those joining). Raise it no further than the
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
   then looks like one of a few addresses. List those addresses in `players.shared_addresses`:

```toml
[players]
# The proxy's addresses: one address, an IPv4 network and an IPv6 network.
shared_addresses = ["203.0.113.7", "198.51.100.0/24", "2001:db8:5::/48"]
```

Each address in the list may hold the connections of every slot (two for each slot of
`server.max_players` and 64 for those joining: 4160 at 2048 slots) and open them as fast, so a
full server fills again soon after a restart. The numbers follow `server.max_players` when you
change it on the console. Inside a listed network each address is still counted on its own (an
IPv6 address as its /64 network), and every address not in the list keeps the limit of
`players.connections_per_address`. Up to 16 entries. A network may be no wider than an IPv4 /16
or an IPv6 /32: a wider one, or an entry that is not an address, stops the server at start with
a line that says why. Read at start.

List only addresses that the service keeps for itself, never a whole hosting provider's: the
server takes every connection from them as a player's, and leaves limits per player to the
service until players sign in. Signed-in players are counted per account as everywhere (see
[Connections from one address](#connections-from-one-address)).

What more players cost the server is measured under [Population](#population).

## World

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`world.weather = hash`](ref:setting/world_weather) | The weather at start, as the game's weather hash (a number). `0` or not set: the game's own weather | not set | restart |
| [`world.resources_set_weather_time = true\|false`](ref:setting/resources_set_weather_time) | Whether resources may set the main world's weather, time of day, clock speed and stop its clock | `false` | `set resources_set_weather_time` |

With `world.resources_set_weather_time` off, every player's game in the main world follows the
server's clock and weather. The clock runs 30 times faster than real time and is saved in
`db/world.sqlite`; the weather is `world.weather`.

Turned on, resources may set the main world's weather (at once or over a while), its time of
day, how fast its clock runs, and stop it, as they can for every other routing bucket. The
server's clock and weather are where the first change starts from, and the main world follows
them until a resource changes something. Nothing a resource set is kept across a restart: after
one, the main world has the server's clock and weather again until a resource sets them. Turning
the setting off while the server runs gives the main world back to the server's clock and
weather at once. With it off, a resource that tries gets an error that names the setting.

```toml
[world]
# A weather and time resource runs the main world's sky.
resources_set_weather_time = true

[resources]
start = ["weather"]
```

Every game also has the police turned off: there is no wanted level on a ROME VI server.

The valid weather hashes of GTA VI are not listed in these guides yet.

## Population

How many pedestrians and cars fill the streets, and how the shared streets are shared.

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`world.population_crowd = n`](ref:setting/population_crowd) | Pedestrians, 0 to 1.5. 1 is the game's own density | 1 | `set population_crowd` |
| [`world.population_traffic = n`](ref:setting/population_traffic) | Traffic, 0 to 1.5 | 1 | `set population_traffic` |
| [`streets.cell_peds = n`](ref:setting/street_cell_peds) | Shared pedestrians a 128 m square of the map may hold, 0 to 64 | 12 | `set street_cell_peds` |
| [`streets.cell_vehicles = n`](ref:setting/street_cell_vehicles) | Shared cars that drive a square may hold, 0 to 64 | 8 | `set street_cell_vehicles` |
| [`streets.cell_parked = n`](ref:setting/street_cell_parked) | Shared parked cars a square may hold, apart from the traffic, 0 to 64 | 16 | `set street_cell_parked` |
| [`streets.player_peds = n`](ref:setting/street_player_peds) | Shared pedestrians one player's game may simulate, 0 to 256 | 48 | `set street_player_peds` |
| [`streets.player_vehicles = n`](ref:setting/street_player_vehicles) | Shared cars that drive one player's game may simulate, 0 to 256 | 32 | `set street_player_vehicles` |
| [`streets.player_parked = n`](ref:setting/street_player_parked) | Shared parked cars one player's game may simulate, 0 to 256 | 64 | `set street_player_parked` |

```toml
[world]
# Quieter streets: half the pedestrians, 60% of the traffic.
population_crowd = 0.5
population_traffic = 0.6
```

On your server these replace each player's own density setting. A change reaches every game
within a few seconds.

**Shared streets.** Every player sees the same pedestrians and traffic. The players' own
games make them, at your densities, and the server shares them, so two players standing
together see one crowd, not two. Moving cars, parked cars and everyone sitting in a car are
shared. The cell limits are scaled by `world.population_crowd` and `world.population_traffic`. People in a
car count with the car, not against the pedestrian limits. Parked cars have limits of their own,
so a car park does not crowd the traffic out of a square, nor the traffic a car park. Setting
**both** `streets.cell_peds` and `streets.cell_vehicles` to 0 turns sharing off, parked cars too:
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

What it costs, measured on loopback with simulated players (counted in parts of one desktop CPU
core):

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

## Processor cores

The server spreads its work for the players over the machine's processor cores by itself: what
each player is shown of the others, and the encryption of everything they send and receive. With
few players one thread does all of it and the others sleep; as players come and stand together,
the server wakes one after another, and lets them sleep again when players leave. There is
nothing to set for that. It uses one core less than the machine has for this, so that scripts and
the console always have room; a container's processor limit counts as the machine's.

One thing stays on one thread: the resources' scripts, which never run at the same time as each
other. A resource that keeps that thread busy slows every resource down, however many cores there
are. `status` on the console shows how busy it is, and how many of the players' threads are at
work: see [Is the server keeping up?](console.md#is-the-server-keeping-up).

If other programs need the machine too, limit the server:

```toml
[server]
threads = 4
```

## Map and places

What exists in every player's game: the map, each kind of place, the game's activities and its
street events. Each is a switch: `true` or `false`.

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`world.map_revealed = true\|false`](ref:setting/map_revealed) | The whole map uncovered: no fog on the radar or the pause map. Off fogs the map again, places already visited included | `true` | `set map_revealed` |

**Places.** One switch per kind of place. A place that is on is open: it has its blip and its
door, counter or menu works. A place that is off keeps its building, but it has no blip and
nothing happens there; a resource can still build its own shop in it.

| Key | Places | Default | Console |
| --- | --- | --- | --- |
| [`places.gun_shops = true\|false`](ref:setting/gun_shops) | Gun shops | `true` | `set gun_shops` |
| [`places.clothing_shops = true\|false`](ref:setting/clothing_shops) | Clothing stores | `true` | `set clothing_shops` |
| [`places.barbers = true\|false`](ref:setting/barbers) | Barbers | `true` | `set barbers` |
| [`places.tattoo_shops = true\|false`](ref:setting/tattoo_shops) | Tattoo parlours | `true` | `set tattoo_shops` |
| [`places.pawn_shops = true\|false`](ref:setting/pawn_shops) | Pawn shops | `true` | `set pawn_shops` |
| [`places.jewelry_stores = true\|false`](ref:setting/jewelry_stores) | Jewellers | `true` | `set jewelry_stores` |
| [`places.convenience_stores = true\|false`](ref:setting/convenience_stores) | Convenience stores | `true` | `set convenience_stores` |
| [`places.liquor_stores = true\|false`](ref:setting/liquor_stores) | Liquor stores | `true` | `set liquor_stores` |
| [`places.restaurants = true\|false`](ref:setting/restaurants) | Restaurants and food trucks | `true` | `set restaurants` |
| [`places.bars = true\|false`](ref:setting/bars) | Bars | `true` | `set bars` |
| [`places.mod_shops = true\|false`](ref:setting/mod_shops) | Car and bike mod shops | `true` | `set mod_shops` |
| [`places.pay_and_spray = true\|false`](ref:setting/pay_and_spray) | Pay 'n' Spray (respray and repair) | `true` | `set pay_and_spray` |
| [`places.car_washes = true\|false`](ref:setting/car_washes) | Car washes | `true` | `set car_washes` |
| [`places.gas_stations = true\|false`](ref:setting/gas_stations) | Gas stations. On, players fill up there and pay `money.fuel_price` (see below) | `false` | `set gas_stations` |
| [`places.clubs = true\|false`](ref:setting/clubs) | Nightclubs and strip clubs, as places to go | `true` | `set clubs` |
| [`places.banks = true\|false`](ref:setting/banks) | Bank branches | `true` | `set banks` |
| [`places.atms = true\|false`](ref:setting/atms) | Cash machines, as places on the map. The game turns players away there for now: they "need a bank account" | `true` | `set atms` |
| [`places.safehouses = true\|false`](ref:setting/safehouses) | Safehouses | `true` | `set safehouses` |
| [`places.garages = true\|false`](ref:setting/garages) | Garages | `true` | `set garages` |
| [`places.real_estate = true\|false`](ref:setting/real_estate) | Property for sale | `false` | `set real_estate` |
| [`world.activities = true\|false`](ref:setting/activities) | The game's activities: gym, golf, races, shooting range and the like | `false` | `set activities` |
| [`world_events.enabled = true\|false`](ref:setting/world_events) | The game's own street events: muggings, accidents, strangers with a problem. Their kinds, limits and free zones are in [Street events of the game](world-events.md). Not yet active | `false` | `set world_events` |

```toml
[world]
# The whole map, no gun shops, no cash machines.
map_revealed = true

[places]
gun_shops = false
atms = false
```

A change on the console reaches every game within a few seconds.

**Gas stations.** With `places.gas_stations = false` there is no refuelling, no prompt and no payment at the
game's gas stations; the pumps stay where they are, as props. That is so until you turn it on. On, players
fill up there and pay your `money.fuel_price` with the money your server keeps ([Fuel](#fuel)). The game
does not offer its pumps on a server yet, so turning it on changes nothing so far.

**Repair at gas stations.** A gas station's menu also sells the game's own Repair. With
`game.vehicle_repair_service = true` (the default) and `places.gas_stations` on, a player buys it there as in
single player: the game's own price, from the game's own cash and bank, which your server keeps and saves
like every other change of a player's money. Your server decides whether the repair counts: the car stands
still at a gas station with the player in it or beside it, and a car is repaired there at most once in 10
seconds. A repair that counts is your server's own, so every player sees the car whole. Off, the row is not
offered and no repair there counts; the rest of the menu and the pumps stay. A change on the console reaches
every game within a few seconds. Not yet active: it works once the game offers its gas stations on a
server, as the fill-up does.

A few things to know:

- The price is the game's, not yours. The server books what the game takes as a spend of the player's
  money; a game can only lower its own player's money that way, never raise it.
- A resource that refuses that spend (`Player.OnMoneyChanging`) gets the money put back, but the car stays
  repaired. To have no repairs, turn `game.vehicle_repair_service` off, for everyone or for one player from
  a resource.
- With `money.enabled = false`, and for a player without a portal account, your server keeps no balance for
  them: what the repair costs is the game's own business.

**The map works today.** With `world.map_revealed = true` each game uncovers the whole map once the player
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

- `places.atms = false` holds cash machines, `places.real_estate = false` holds property for sale.
- The game has one map category for all its shops, so shop icons leave the map only when every
  shop switch is off (`places.gun_shops`, `places.clothing_shops`, `places.barbers`, `places.tattoo_shops`, `places.pawn_shops`,
  `places.jewelry_stores`, `places.convenience_stores`, `places.liquor_stores`, `places.mod_shops`). One shop type off on its
  own keeps the shop icons.
- `world.activities = false` (the default) holds the activities' locations and the basketball courts: their
  icons are gone, as the activities themselves cannot start on a server yet. Set `world.activities = true`
  to show them.
- The collectibles, the stunt jumps, the photo ops and the scooter rentals follow their own
  switches, in [Game systems](#game-systems) below.

The game's log says what was held and what was lifted in `places:` lines, such as
`places: holding atms (1C7A8485) (own): atms off`.

**The places themselves are not yet active.** Their switches are read and sent to every game
today, but no place opens yet. A kind of place opens in a later update, once everything bought
there goes through your server and every other player sees it: what a player wears, the weapons
they carry, how their car looks. Until then, apart from the icons above, every place works as it
does in the game today, whatever its switch says. `places.real_estate` stays off by default even then:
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
players know it. The story's character switch has no switch here: its key shows the characters your
resources give a player, and does nothing for a player with none. A resource can turn any of them (and any
kind of place) on or off for one player with `player:SetGameSystem`, or for one routing bucket
with `bucket:SetGameSystem`; what it sets wins over your switch there until the resource takes it
back or stops.

| Looking for | Go to |
| --- | --- |
| The phone, its apps, the weapon and emote wheels | [Phone and menus](#phone-and-menus) |
| The HUD, the minimap, the health bar, the money | [HUD and map](#hud-and-map) |
| Stamina, focus, talking faces | [Player](#player) |
| The death screen, respawning | [Death and respawn](#death-and-respawn) |
| Wanted levels, arrests, robberies | [Police and crime](#police-and-crime) |
| Personal vehicles, rentals, vehicle damage | [Vehicles](#vehicles) |
| The combat roll, dropped weapons | [Weapons and combat](#weapons-and-combat) |
| What players can pick up, search and take | [Loot and shops](#loot-and-shops) |
| Collectibles, photo ops, stunt jumps, locked doors | [World and activities](#world-and-activities) |
| The game's own button prompts | [Prompts](#prompts) |
| Weapons, clothes and parts the story locks | [Unlocks](#unlocks) |

Each table gives a key in one sentence; what needs more words is under
[More about the game systems](#more-about-the-game-systems). A star (*) marks what has not been checked in the game yet.

### Phone and menus

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`phone.enabled = true\|false`](ref:setting/phone) | `false`: the phone cannot be taken out | `true` | `set phone` |
| [`phone.camera = true\|false`](ref:setting/phone_camera) | `false`: the phone's camera key does nothing | `true` | `set phone_camera` |
| [`phone.contacts = true\|false`](ref:setting/phone_contacts) | `false`: the Contacts app is hidden. `true`: it opens the contacts a resource gives the player, or says that there are none | `true` | `set phone_contacts` |
| `phone.apps.messages = true\|false`, and `phone.apps.vehicles`, `phone.apps.taxi`, `phone.apps.camera`, `phone.apps.payments`, `phone.apps.fitness`, `phone.apps.gallery`, `phone.apps.photos`, [`phone.apps.news`](ref:setting/phone_app_news), `phone.apps.weather`, `phone.apps.realestate`, `phone.apps.video`, `phone.apps.settings` | `false`: that stock app's tile is hidden | `true` | `set phone_app_<name>` |
| [`game.weapon_wheel = true\|false`](ref:setting/weapon_wheel) | `false`: the weapon wheel does not open; the weapon in hand stays | `true` | `set weapon_wheel` |
| [`game.emote_wheel = true\|false`](ref:setting/emote_wheel) | `false`: the emote wheel does not open | `true` | `set emote_wheel` |

A phone already in hand stays until the player puts it away. A resource can show, take or hide an app
for one player with `player.Phone:SetApp`. The game's own Contacts app can end the game in free roam,
so it is never shown as the game has it.

```toml
[phone]
camera = false

[phone.apps]
# No story news and no real estate on the phone.
news = false
realestate = false
```

### HUD and map

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`hud.game = true\|false`](ref:setting/game_hud) | `false`: the game's whole HUD is off the screen | `true` | `set game_hud` |
| [`hud.minimap = true\|false`](ref:setting/minimap) | `false`: the minimap is off the screen | `true` | `set minimap` |
| [`hud.minimap_auto_hide = true\|false`](ref:setting/minimap_auto_hide) | `true`: the player's own game setting says whether the minimap hides while they stand still. `false`: it stays | `true` | `set minimap_auto_hide` |
| [`hud.health = true\|false`](ref:setting/health_hud) | `false`: the health bar is off the HUD | `true` | `set health_hud` |
| [`hud.vehicle_name = true\|false`](ref:setting/vehicle_name_hud) | `false`: the card with a car's make and name no longer shows over the minimap when a player gets into a car. Needs a game that supports it; others keep showing it | `true` | `set vehicle_name_hud` |
| [`hud.money = true\|false`](ref:setting/money_hud) | `false`: the cash and the bank are off the HUD. Always off with `money.enabled = false` | `true` | `set money_hud` |

The map's fog is [`world.map_revealed`](#map-and-places). The game no longer draws other players' names
over their heads: a resource that wants names draws its own.

### Player

**Stamina is the game's own.** There is no switch for it here. A resource can give one player or a
bucket stamina that never runs out (`SetGameSystem('stamina', false)`); its bar then leaves their
HUD.

**Focus is always off.** Focus, the ability that slows the world around a player, never works
on a server: in a shared world no player may slow time for the others. There is no switch for
it, and a resource cannot give it to a player. Its bar never shows.

Whether mouths move while players talk is [`voice.talking_faces`](ref:setting/talking_faces).

### Death and respawn

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`death.enabled = true\|false`](ref:setting/death_system) | `true`: a dead player sees the game's death screen and comes back by themselves. `false`: a resource does all of it | `true` | `set death_system` |
| [`death.respawn_ms = <milliseconds>`](ref:setting/death_respawn_ms) | How long a player lies dead before they come back, 0 to 600000 | `8000` | `set death_respawn_ms` |
| [`death.respawn_points = [[x, y, z, heading], ...]`](ref:setting/death_respawn_points) | Where they come back: the nearest of these. Without any, near where they died | none | `set death_respawn_points` |
| [`death.filter = true\|false`](ref:setting/death_filter) | `false`: the death screen without its grey look | `true` | `set death_filter` |
| [`death.wasted_screen = true\|false`](ref:setting/wasted_screen) | `false`: no Wasted text and no red screen * | `true` | `set wasted_screen` |

### Police and crime

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`game.police = true\|false`](ref:setting/police) | `false`: no player is ever wanted. `true`: each player's game runs its own police | `false` | `set police` |
| [`game.police_incidents = true\|false`](ref:setting/police_incidents) | `false`: the game starts no police incidents or investigations of its own | `true` | `set police_incidents` |
| [`game.arrest_release = true\|false`](ref:setting/arrest_release) | `true`: an arrested player is let go after 5 seconds. `false`: a resource lets them go | `true` | `set arrest_release` |
| [`game.robberies = true\|false`](ref:setting/robberies) | The game's own robberies: cash machines, stores, armored cars. Not yet active | `false` | `set robberies` |

### Vehicles

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`game.personal_vehicles = true\|false`](ref:setting/personal_vehicles) | `false`: the game's own personal vehicles are held back * | `true` | `set personal_vehicles` |
| [`game.rentals = true\|false`](ref:setting/rentals) | `false`: the game's scooter rentals are held back, and their icons are off the map | `true` | `set rentals` |
| [`game.reduced_vehicle_damage = true\|false`](ref:setting/reduced_vehicle_damage) | `true`: the vehicle a player drives takes less damage and deforms less * | `false` | `set reduced_vehicle_damage` |
| [`game.vehicle_repair_service = true\|false`](ref:setting/vehicle_repair_service) | The game's own Repair at its gas stations, paid with the game's own money. Off: the row is not offered and no repair there counts. Needs `places.gas_stations`. Not yet active | `true` | `set vehicle_repair_service` |

Vehicles your resources give players work whatever `game.personal_vehicles` says. Fuel and repairs
are under [Vehicles and entities](#vehicles-and-entities).

### Weapons and combat

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`game.combat_roll = true\|false`](ref:setting/combat_roll) | `true`: Jump while aiming rolls the player, a dodge the game itself does not have | `false` | `set combat_roll` |
| [`game.aim_assist = true\|false`](ref:setting/aim_assist) | `false`: the game helps nobody aim, and the rows for it are not in its Settings screen. `true`: help as the next two keys say | `false` | `set aim_assist` |
| [`game.aim_assist_preset = "player"`](ref:setting/aim_assist_preset) | Which of the game's presets everyone gets: `"assisted_full"`, `"assisted_free_aim"` or `"free_aim"`. `"player"`: each player's own choices | `"player"` | `set aim_assist_preset` |
| [`game.aim_assist_strength = 100`](ref:setting/aim_assist_strength) | How much of the stick's help near a target is left, 0 to 100 percent | `100` | `set aim_assist_strength` |
| [`game.weapon_drops = true\|false`](ref:setting/weapon_drops) | `false`: nobody leaves a weapon behind when they die or are knocked out * | `true` | `set weapon_drops` |

How hits are checked is under [Fights](#fights).

### Loot and shops

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`game.world_loot = true\|false`](ref:setting/world_loot) | `false`: the items the game lays out in its world are gone, and its shelves, registers and safes are empty * | `true` | `set world_loot` |
| [`game.gun_shop_loot = true\|false`](ref:setting/gun_shop_loot) | `false`: nothing to take in gun shops * | follows `game.world_loot` | `set gun_shop_loot` |
| [`game.jewelry_store_loot = true\|false`](ref:setting/jewelry_store_loot) | `false`: nothing to take in jewelry stores * | follows `game.world_loot` | `set jewelry_store_loot` |
| [`game.shop_loot = true\|false`](ref:setting/shop_loot) | `false`: nothing to take in every other shop * | follows `game.world_loot` | `set shop_loot` |
| [`game.register_loot = true\|false`](ref:setting/register_loot) | `false`: cash registers are empty * | follows `game.world_loot` | `set register_loot` |
| [`game.safe_loot = true\|false`](ref:setting/safe_loot) | `false`: safes, lockboxes and locked cash drawers are empty * | follows `game.world_loot` | `set safe_loot` |
| [`game.body_loot = true\|false`](ref:setting/body_loot) | `false`: nobody can search a person who is dead or knocked out * | `true` | `set body_loot` |
| [`game.trunk_loot = true\|false`](ref:setting/trunk_loot) | `false`: the goods the game stocks in cars' trunks are gone | `true` | `set trunk_loot` |

Which shops work at all is under [Map and places](#map-and-places).

### World and activities

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`game.collectibles = true\|false`](ref:setting/collectibles) | `false`: the collectibles' icons are off the map | `true` | `set collectibles` |
| [`game.photo_ops = true\|false`](ref:setting/photo_ops) | `false`: the photo ops' icons are off the map | `true` | `set photo_ops` |
| [`game.stunt_jumps = true\|false`](ref:setting/stunt_jumps) | `false`: stunt jumps do not trigger, and their icons are off the map | `true` | `set stunt_jumps` |

The game's activities and its street events are under [Map and places](#map-and-places).

**Doors.** The doors the game's story keeps locked are always open, within a few seconds of a join; a door a resource locks with the `Door` class
stays as your server says. About one locked door in ten is held shut by the game in another way
and may stay shut. Each game logs what it
did (`systems: doors: N of the story's
doors locked, N asked to open now; N kept locked for the server, of N doors`).

### Prompts

The game's own prompts for its player actions are switches too, each on by default; off switches
the prompt and its action off in every player's game. A prompt you never turn off is never
touched. **Not checked in the game yet:** which value of the game's switch means off is not known
for certain: if a prompt still shows while off, a later build fixes the switch.

| Key | The game's prompt for | Default | Console |
| --- | --- | --- | --- |
| [`prompts.vehicle_call = true\|false`](ref:setting/vehicle_call_prompt) | Calling, finding and towing a personal vehicle | `true` | `set vehicle_call_prompt` |
| [`prompts.trunk = true\|false`](ref:setting/trunk_prompt) | A trunk's loadout, its long guns and its storage | `true` | `set trunk_prompt` |
| `prompts.rob`, `prompts.loot`, `prompts.pickup`, `prompts.seat_rest`, `prompts.order_food`, `prompts.tip`, `prompts.lift`, `prompts.hold_hands`, `prompts.restrain`, `prompts.talk`, `prompts.hail`, `prompts.pick_lock`, `prompts.clone_key`, `prompts.revive`, `prompts.surrender`, `prompts.hand_over_weapon`, `prompts.photo_studio`, `prompts.security_system` | Robbing, looting, picking up, resting on a seat, ordering food, tipping, lifting, holding hands, restraining, talking, hailing, picking a lock, cloning a key, reviving, surrendering, handing a weapon over, the photo studio, a security system | `true` | `set <name>_prompt` |

```toml
[game]
# No personal vehicles of the game's own: the system, the call and the trunk.
personal_vehicles = false

[prompts]
vehicle_call = false
trunk = false
```

### Unlocks

What the game locks behind the story's progress is open to every player; each kind has its own
switch. Off: the game's own locks count again. [Unlocks](unlocks.md) says what that looks like
and what stays locked.

| Key | What it opens to everyone | Default | Console |
| --- | --- | --- | --- |
| [`unlocks.weapons = true\|false`](ref:setting/unlock_weapons) | Every weapon, weapon kit and weapon variant | `true` | `set unlock_weapons` |
| [`unlocks.weapon_attachments = true\|false`](ref:setting/unlock_weapon_attachments) | Optics, muzzles, stocks, barrels, magazines, grips and the other parts fitted to a weapon | `true` | `set unlock_weapon_attachments` |
| [`unlocks.weapon_skins = true\|false`](ref:setting/unlock_weapon_skins) | A weapon's looks: decorations, patterns, tints and finishes | `true` | `set unlock_weapon_skins` |
| [`unlocks.vehicle_parts = true\|false`](ref:setting/unlock_vehicle_parts) | Every vehicle part that is not a livery, a wheel or a paint: body kits, bumpers, exhausts, spoilers, engine and other upgrades, lights, interiors | `true` | `set unlock_vehicle_parts` |
| [`unlocks.vehicle_liveries = true\|false`](ref:setting/unlock_vehicle_liveries) | Every livery, in both of the layers a vehicle can wear | `true` | `set unlock_vehicle_liveries` |
| [`unlocks.vehicle_wheels = true\|false`](ref:setting/unlock_vehicle_wheels) | Every rim, wheel and tyre | `true` | `set unlock_vehicle_wheels` |
| [`unlocks.vehicle_paints = true\|false`](ref:setting/unlock_vehicle_paints) | Every respray, wheel colour and interior colour | `true` | `set unlock_vehicle_paints` |
| [`unlocks.clothing = true\|false`](ref:setting/unlock_clothing) | Every garment, shoe, hat, pair of glasses, piece of jewellery, accessory and costume | `true` | `set unlock_clothing` |
| [`unlocks.hair = true\|false`](ref:setting/unlock_hair) | Hair, facial hair and eyebrows, and their colours | `true` | `set unlock_hair` |
| [`unlocks.makeup = true\|false`](ref:setting/unlock_makeup) | Make-up | `true` | `set unlock_makeup` |
| [`unlocks.tattoos = true\|false`](ref:setting/unlock_tattoos) | Every tattoo | `true` | `set unlock_tattoos` |
| [`unlocks.radio = true\|false`](ref:setting/unlock_radio) | The radio station and the songs and shows the story adds later. Not checked in the game yet | `true` | `set unlock_radio` |

```toml
[unlocks]
# A server where players earn their weapon looks and liveries.
weapon_skins = false
vehicle_liveries = false
```

### More about the game systems

**Changes and the log.** A change on the console reaches every game within a few seconds. Each game writes what it did to
its log (`framework.log`) in `systems:` lines, such as
`systems: keys disabled: phone, character_wheel; keys left to the game: phone_camera, weapon_wheel, emote_wheel`,
`systems: stamina unlimited, its bar hidden; focus off on a server, its bar hidden` or
`systems: hud: cash hidden (money_hud off)`.

**The HUD.** `hud.money` and `hud.health` off take their part off the game's own HUD in each
player's game, within a second of the change and again whenever the game makes its HUD
anew. Turned on again, the game shows them as it always does. The cash and bank on the pause
map's pages stay. A game that cannot find a part of its HUD where it expects it leaves it alone
and says so in its log (`systems: hud: bank not reached yet: ...`).

**The game's screens.** `hud.game` and `hud.minimap` off take the game's own HUD or its minimap off
each player's screen whole, within a second, and again if the game makes them anew. On again
(or when the player leaves your server), they come back as they were. `hud.minimap_auto_hide` is
about the game hiding the minimap when the player stands still. That is each player's own choice
in the game's settings; off, your server keeps the minimap on for everyone but those who turned
it off there.

**Death.** With `death.enabled = true` (the default) a dead player sees the game's own death
screen and comes back by themselves after `death.respawn_ms`, with full health; weapons and money
stay. They come back at the nearest of your `death.respawn_points`, or without any where they last
walked on foot, 25 to 300 metres from where they died. A player who walked nowhere near, or who dies
again within 10 seconds of coming back, comes back at the last spawn a resource gave them. `death.filter = false` and
`death.wasted_screen = false` take single parts off that screen; which of the game's screen effects make up
the grey look is still being confirmed, so a player may see part of it for a moment. A resource
that spawns the player first always wins, and a game mode with deaths of its own turns the system
off for its players by itself. `death.enabled = false` leaves everything to your resources: **without
one that spawns players, the dead stay dead.**

**Police.** With `game.police = false` (the default) no player is ever wanted: your resources decide what a
crime costs, if anything. `game.police = true` gives each player's game the game's own wanted level and
chases back. A car your resources make for a player is a player's own car to that police, never
a stolen one: driving it is no crime. An arrested player is let go after 5 seconds, without stars
(`game.arrest_release`). That police is not shared: other players do not see the officers chasing someone,
and your server does not know anyone's wanted level, so a resource cannot read or change it. Use
it for a server where that is good enough; for police that every player sees, build it in a
resource. `game.police_incidents` is a separate switch: it is about the game's own police life on the
streets, not about a player's wanted level. Each game is told on its own, so with the streets
shared, what one game's police do is not shared with the others either way.

**Robberies.** `game.robberies` is read and sent to every game, and a resource can set it for
one player, but it changes nothing in the game yet: the game's robberies cannot run on a server
yet. Your `server.toml` can carry it already; it will not need to change when it becomes active.

**The combat roll.** `game.combat_roll = true` gives every player a dodge roll the game itself does not
have: pressing Jump while aiming rolls them about three metres along the way they move (or face,
when they stand), in about a second, their weapon still pointed where they aimed. The roll stops
early at walls, glass, cars and people, at a step higher than 0.45 m, a drop deeper than 0.7 m and
wherever the ground is not known, and a hit ends it. There is no grapple during a roll. It needs
`body_poses` on (the default): the tumble is the player's own body pose, so the other players see
it with the rest of their pose. Each game first learns which bones its character's body moves,
so for a moment after a player joins or changes their look, Jump stays a jump. Each game writes
`combat roll:` lines to its log (`framework.log`): when a roll started, why it ended or why it
could not start.

```toml
[game]
# A server for shooting: everyone may roll.
combat_roll = true
```

**Aim help.** The game helps players aim: it locks onto a target, slows the stick near one and bends
shots that pass close onto it. On your server nobody has any of that unless you turn it on with
`game.aim_assist = true`. The game's own Free Aim would not be enough for that: it still slows the
stick and bends shots. With it on, `game.aim_assist_preset` says which help there is:

- `"player"` (the default): each player's own choices, as in single player.
- `"assisted_full"`: aiming locks onto a target, follows it for a while, and the stick switches targets.
- `"assisted_free_aim"`: aiming goes to a target near the reticle and lets go after a moment.
- `"free_aim"`: no lock. The stick still slows near a target, and shots that pass close are bent.

`game.aim_assist_strength` is how much of the stick's help is left, in percent: the same for everyone
with one of the game's presets, and a part of what each player chose with `"player"`. It does not
change how long a lock holds or how shots are bent. Part of the slower stick is all or nothing: in our
measurement 50 slowed the aim across a person as much as 100 did, and only 0 took that away. All three keys can be changed while people play.

```toml
[game]
# Everyone goes to a target when they start to aim, at half strength.
aim_assist = true
aim_assist_preset = "assisted_free_aim"
aim_assist_strength = 50
```

While you decide it (off, or one of the game's three presets), its rows are not in the game's Settings
screen. Nothing of the players' settings is changed: off your server their own count again.

Each player's game carries this out, and the server cannot see whether it did: a game that was changed
can ignore it, and a player whose ROME VI is from before this setting keeps their own help. What does
not depend on their game stays: the server [checks every hit](#fights) itself, whatever helped the aim.

**Vehicle damage.** The game has a gameplay setting of its own that reduces the damage to the
player's vehicle. On your server you decide it, for everyone: with `game.reduced_vehicle_damage = false`
(the default) every vehicle takes the game's normal damage, and with it on, every vehicle a player
drives takes less. A player's own choice has no effect while they are on your server, and its row
is not in the game's Settings screen there. Nothing of the player's settings is changed: off your
server their own choice counts again. Not checked in the game yet.

```toml
[game]
# Cars that last longer, for everyone.
reduced_vehicle_damage = true
```

**Never on a server: the kill shot and crash cameras.** The game's camera settings let a player
choose how often a kill shot or a vehicle crash takes over the camera, in slow motion. On a server
neither ever plays, whatever the player chose, and the two rows are not in the game's Settings
screen: they would take a player out of a world that goes on without them. There is no switch for
this. In the story both are the player's own choice again. Not checked in the game yet.

**Bodies and their weapons.** `game.body_loot = false` stops the searching of people who are dead or
knocked out: the game treats each of them as already searched, so it offers no search, and no
money and no item comes from them. `game.weapon_drops = false` stops their weapons from falling, the one
in their hand and a holstered one; a weapon is not shot out of a living person's hand either.
Both hold for players and for everyone in the game's streets, the story and your resources, and
you can turn either off alone.

- Turning `game.weapon_drops` off does not clear the ground: a weapon that already lies there stays
  until the game clears it away, and can be picked up. Turning `game.body_loot` off closes the bodies
  that lie there within a moment; turning it on opens them again.
- What a resource gives, places or drops on purpose is not touched, and neither is robbing a
  person who is up (`prompts.rob`) or a car's trunk (`game.trunk_loot`).
- `prompts.loot = false` hides the game's loot prompt everywhere. For bodies alone use `game.body_loot`.
- With a player's own rule from a resource (`player:SetGameSystem`), the rule is for what that
  player's game shows: with `game.weapon_drops` off for one player, the others still see weapons fall.
  A weapon the game drops by itself lies in one game only, and players do not share it.
- The game has no report of a searched body, so there is none for your server to refuse. A player
  with a changed game could still claim money their game says it found: `money.from_game = "off"`
  refuses all money the game hands out by itself.

```toml
[game]
# Nothing to gain from a body.
body_loot = false
weapon_drops = false
```

**What the game lays out in its world.** Around the map the game leaves things for a player to
take: guns, knives and grenades, ammunition, bags of drugs, jewellery and watches, gold and gems,
cash, medicine, body armour, parachutes, trading cards and other collectibles, cannabis plants, wallets and bags to search, and
what is in its cash registers and safes. Each gives a player something your server never handed out. With
`game.world_loot = false` they are gone.

- Each player's game hides these items as the area around the player loads, before the player can
  reach them. It takes effect within a second or so, for players already in the world and for
  whoever joins later. Turned on again, everything is back.
- A safe or a cash register stays where it stands, since it is part of the room and a resource may
  build a robbery around it. It is empty, as after a robbery.
- **Food, drink, cigarettes, phones, notes and books stay**, and can still be used or taken. So does
  everything your resources create or place (objects, pickups, interactions).
- Weapons people leave behind have their own switch (`game.weapon_drops`), and so do bodies
  (`game.body_loot`), car trunks (`game.trunk_loot`) and the collectibles' icons on the map
  (`game.collectibles`).
- The shops show their wares with the same items, so the guns on a gun shop's wall and the pieces in a
  jeweler's cases go too, unless you say otherwise (next section). The cases, racks and counters
  stay.
- Boxes of ammunition, gun cases and kitchen knives that are only decoration stay: nobody can take
  them.
- The server is not told of an item a player takes in their own game, so a player with a changed
  game could still take one. Money found that way passes your server: `money.from_game = "off"`
  refuses all money the game hands out by itself, and with `combat.weapons_from_game = "off"` hits
  with a weapon your resources did not give count for nothing.

```toml
[game]
# Players own only what the server gives them.
world_loot = false
trunk_loot = false
body_loot = false
weapon_drops = false
```

A resource can turn it on or off for one player or one bucket
([`player:SetGameSystem('world_loot', false)`](ref:method/Player:SetGameSystem)).

**Stores, cash registers and safes.** Five settings decide for one kind of place each:

| Setting | What it covers |
|---|---|
| `game.gun_shop_loot` | Guns, ammunition and everything else to take in gun shops |
| `game.jewelry_store_loot` | Jewellery, watches and gems in jewelry stores |
| `game.shop_loot` | The same in every other shop: pawn shops, clothing, shoe, electronics, hardware, convenience, liquor and drug stores, gas stations, delis, malls and tattoo parlors |
| `game.register_loot` | The cash in cash registers, whichever shop they stand in |
| `game.safe_loot` | Safes, lockboxes and locked cash drawers, wherever they stand |

- **Left out, each follows `game.world_loot`.** With `game.world_loot = false` and nothing else set,
  the stores, registers and safes are empty too.
- **Set, it decides for its own place alone**, whatever `game.world_loot` says.
- A safe or a register in a jewelry store goes by its own setting, not by the store's.
- They say only what a player can take without paying. Whether a store works and shows its icon is
  `places.gun_shops`, `places.jewelry_stores` and the like. The game's own robbery missions
  (`game.robberies`) are something else again, and do not run yet.
- On the console, `set jewelry_store_loot on` sets one, `set jewelry_store_loot` shows it, and
  `unset jewelry_store_loot` has it follow `world_loot` again.

Jewelers to rob, and nothing lying around anywhere else:

```toml
[game]
world_loot = false
jewelry_store_loot = true
# Their cash registers and safes too:
# register_loot = true
# safe_loot = true
```

A resource can open one robbery for a while: put its players in a bucket, or name them one by one,
with [`player:SetGameSystem('jewelry_store_loot', true)`](ref:method/Player:SetGameSystem), and take
the rule back with `nil`. It opens every jewelry store to those players, not one alone.

**Always off on a server.** Some parts of the game never run on a ROME VI server and have no
switch: the story's missions and what starts them, the tutorials, random encounters written as
missions, and saving the story's progress. The shops' counters, the robberies, the activities,
buying property and refuelling are programs of the game's own that a server does not run yet;
their switches are ready for when they can.

## Fights

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`combat.hit_rewind_ms = n`](ref:setting/hit_rewind_ms) | How far back the server looks when it judges a shot, 0 to 1000 ms | 200 | `set hit_rewind_ms` |

The server is the referee. When a player shoots, the server judges the hit against where the
target was when the shooter saw it, looking back at most this far. A higher value is fairer to
players on slow connections, and gives a target less time to get behind cover. Your resources
set the rest of the rules (damage, teams); see the developer guide's
[Fights and damage](../developers/fights.md).

```toml
[combat]
hit_rewind_ms = 250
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

| Key | What it is for | Default | Console |
| --- | --- | --- | --- |
| [`combat.shot_check = "off"\|"log"\|"refuse"`](ref:setting/shot_check) | Hits | `"log"` | `set shot_check` |
| [`combat.blast_claim_check = "off"\|"log"\|"refuse"`](ref:setting/blast_claim_check) | Explosions and fires | `"log"` | `set blast_claim_check` |
| [`combat.player_health_check = "off"\|"log"\|"refuse"`](ref:setting/player_health_check) | Players' health | `"log"` | `set player_health_check` |
| [`combat.blast_claim_reach = n`](ref:setting/blast_claim_reach) | Part of the check of explosions and fires, in metres | 150 | `set blast_claim_reach` |
| [`combat.blast_claims_per_minute = n`](ref:setting/blast_claims_per_minute) | Explosions and fires one game may report in a minute; 0 for no limit | 120 | `set blast_claims_per_minute` |
| [`combat.player_max_health = n`](ref:setting/player_max_health) | The most a player's maximum health may be. Raise it when your resources raise health | 200 | `set player_max_health` |
| [`combat.health_regen_from_game = n`](ref:setting/health_regen_from_game) | How fast health may come back by itself, a second | 5 | `set health_regen_from_game` |
| [`combat.weapons_from_game = "on"\|"log"\|"off"`](ref:setting/weapons_from_game) | Whether hits count with weapons your resources did not give (`player:GiveWeapon`) | `"on"` | `set weapons_from_game` |

## Visibility and cover

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`visibility.enabled = true\|false`](ref:setting/visibility) | Whether walls hide players and entities from each game: what a player cannot see is not sent to their game | `true` | `set visibility` |
| [`visibility.lookahead_ms = n`](ref:setting/visibility_lookahead_ms) | How far ahead the server looks for someone coming round a corner, 0 to 2000 ms | 750 | `set visibility_lookahead_ms` |
| [`visibility.margin = n`](ref:setting/visibility_margin) | How far round a player's eyes and round a target the server tries, 0 to 10 m (doubled in a vehicle) | 3 | `set visibility_margin` |
| [`visibility.hold_ms = n`](ref:setting/visibility_hold_ms) | How long someone stays shown after they were last in sight, 0 to 10000 ms | 1500 | `set visibility_hold_ms` |
| [`visibility.near = n`](ref:setting/visibility_near) | Always shown within this, 0 to 50 m | 10 | `set visibility_near` |
| [`visibility.rays = n`](ref:setting/visibility_rays) | The most sight checks one view may cost, 50 to 5000; past it, the rest are shown | 600 | `set visibility_rays` |
| [`visibility.hit_cover = "off"\|"log"\|"refuse"`](ref:setting/hit_cover) | What a hit through a wall gets: `log` takes it and logs it, `refuse` refuses it | `"log"` | `set hit_cover` |
| [`[visibility.occluders.<name>]`](ref:setting/visibility.occluders) | A box that blocks sight, in every bucket: a table with its `center`, its `size` (full sides, metres) and its `heading` | | [`occluder`](ref:command/occluder), [`occluder_remove`](ref:command/occluder_remove) |
| [`visibility.occlusion_map = "file"`](ref:setting/occlusion_map) | Your own baked occlusion map, beside `server.toml` unless the path says otherwise | `"occlusion.rvo"` | restart |
| [`visibility.occlusion_published = true\|false`](ref:setting/occlusion_published) | Without a map of your own, take the one ROME VI publishes on the portal | `true` | restart |
| [`visibility.cache_mb = n`](ref:setting/visibility_cache_mb) | Room for the occlusion map's shared cache of sight checks, 0 to 1024 MB | 64 | restart |

What blocks sight are the occlusion map (the game world's hills, walls and roofs: the one
ROME VI publishes, or your own) and boxes: yours (`[visibility.occluders.<name>]`) and your resources'
(`Occluder`). Put a
box where a wall stands (a building, the sides of an arena), and players behind it are not sent
to the games that cannot see them, so a cheat that draws players through walls has nothing to
draw. On doubt the server shows: near players, players a resource marked, and everything the
server could not check in time are always sent. The [Visibility](visibility.md) page says how
it works and how to check it.

`visibility.hit_cover` is `log` until the game's thin walls are checked: a hit no ray could make is taken,
logged on the `player` topic and counted in `visibility.enabled`. `refuse` is where it is going. An
explosion never hurts a player a box shields from it, with `log` or `refuse`.

```toml
[visibility]
hit_cover = "log"

[visibility.occluders.arena_wall_north]
center = [-990, -2650, 25]
size = [100, 1, 12]
heading = 0

[visibility.occluders.warehouse]
center = [-1010, -2690, 25]
size = [40, 30, 15]
```

## Anti-cheat

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`anticheat.mode = "record"\|"live"`](ref:setting/anticheat_mode) | Only record what the anti-cheat says, or raise flags | `"record"` | `set anticheat_mode` |
| [`anticheat.categories.movement = "anticheat_category_<category> record\|live"`](ref:setting/anticheat_category_movement) | The same for one category while the mode is `live`: `movement`, `combat`, `entity`, `economy`, `protocol`, `integrity`, `environment`, `resource` | `"live"` | `set anticheat_category_movement` |
| [`anticheat.on_suspect = "none"\|"kick"`](ref:setting/anticheat_on_suspect) | What the server does when a flag becomes `suspect` | `"none"` | `set anticheat_on_suspect` |
| [`anticheat.on_confirmed = "none"\|"kick"\|"ban"`](ref:setting/anticheat_on_confirmed) | What it does when a flag is `confirmed` | `"none"` | `set anticheat_on_confirmed` |
| [`anticheat.ban_days = n`](ref:setting/anticheat_ban_days) | How long that ban lasts, 0 (for ever) to 3650 days | 0 | `set anticheat_ban_days` |
| [`anticheat.trust_strong = ["names"]`](ref:setting/anticheat_trust_strong) | Resources whose reports may make a player `suspect` | none | `set anticheat_trust_strong` |
| [`anticheat.trust_proof = ["names"]`](ref:setting/anticheat_trust_proof) | Resources whose reports may make a player `confirmed` | none | `set anticheat_trust_proof` |

The [Anti-cheat](anti-cheat.md) page says what flags are and what to do with them. ROME VI's own
anti-cheat program is not part of this version: the settings are for what your resources report.

```toml
[anticheat]
mode = "record"
```

## Vehicles and entities

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`world.vehicle_fuel_use = n`](ref:setting/vehicle_fuel_use) | How much fuel vehicles use, 0 to 10. 1 is the game's own amount, 0 none (see [Fuel](#fuel)) | 1 | `set vehicle_fuel_use` |
| [`world.vehicle_abandon_seconds = n`](ref:setting/vehicle_abandon_seconds) | How long a vehicle nobody is near stays, 0 (for ever) to 604800 s | 600 | `set vehicle_abandon_seconds` |
| [`world.map_object_reset_seconds = n`](ref:setting/map_object_reset_seconds) | How long a display case or another object of the map that players broke or looted stays so before it is whole again, 0 (until a resource puts it back or the server restarts) to 604800 s | 1800 | `set map_object_reset_seconds` |
| [`world.ped_dead_remove_seconds = n`](ref:setting/ped_dead_remove_seconds) | How long a dead ped or a street wreck stays, 0 (for ever) to 604800 s | 60 | `set ped_dead_remove_seconds` |
| [`world.routing_bucket_idle_seconds = n`](ref:setting/routing_bucket_idle_seconds) | How long a routing bucket nobody is in stays open, 0 (until a resource closes it) to 604800 s | 300 | `set routing_bucket_idle_seconds` |
| [`world.weather_change_seconds = n`](ref:setting/weather_change_seconds) | How long a routing bucket's weather (the main world's too, when resources set it) takes to change when a resource sets it without saying how long, 0 (at once) to 600 s. Meanwhile the players see both weathers, the new one more and more | 0 | `set weather_change_seconds` |
| [`resources.entity_limit = n`](ref:setting/resource_entity_limit) | Vehicles, peds and objects one resource may have at once, 0 to 4096 | 1024 | `set resource_entity_limit` |
| [`resources.ped_limit = n`](ref:setting/resource_ped_limit) | Peds one resource may have at once, 0 to 4096 | 128 | `set resource_ped_limit` |
| [`resources.interaction_limit = n`](ref:setting/interaction_limit) | Interactions (prompts of the game's own that resources put in the world) the server holds at once, 0 to 65536 | 2048 | `set interaction_limit` |
| [`resources.interaction_resource_limit = n`](ref:setting/interaction_resource_limit) | Interactions one resource may have at once, 0 to 65536 | 256 | `set interaction_resource_limit` |
| [`resources.pause_page_limit = n`](ref:setting/pause_page_limit) | Pages that resources put in the game's pause menu, all together, 0 to 4096 | 64 | `set pause_page_limit` |
| [`resources.pause_page_resource_limit = n`](ref:setting/pause_page_resource_limit) | Pages of the pause menu one resource may have at once, 0 to 4096 | 16 | `set pause_page_resource_limit` |

```toml
[world]
vehicle_abandon_seconds = 900

[resources]
entity_limit = 512
```

### What the server checks of the shared world

These take the same words as [the checks of fights](#what-the-server-checks-of-fights), and start
at `log` too.

| Key | What it is for | Default | Console |
| --- | --- | --- | --- |
| [`world.entity_report_check = "off"\|"log"\|"refuse"`](ref:setting/entity_report_check) | Vehicles, peds and objects as the games that simulate them report them | `"log"` | `set entity_report_check` |
| [`world.silent_travel_check = "off"\|"log"\|"refuse"`](ref:setting/silent_travel_check) | Players' movement after their game was silent | `"log"` | `set silent_travel_check` |
| [`world.vehicle_repair_from_game = "on"\|"log"\|"off"`](ref:setting/vehicle_repair_from_game) | Whether a game may repair a shared vehicle by itself; `off`: only your resources do | `"log"` | `set vehicle_repair_from_game` |
| [`world.unknown_model_check = "off"\|"log"\|"refuse"`](ref:setting/unknown_model_check) | Vehicles and pedestrians of a model the server does not know | `"log"` | `set unknown_model_check` |
| [`world.known_model_players = n`](ref:setting/known_model_players) | How many portal accounts make a model known, 0 (every model is) to 16 | 3 | `set known_model_players` |
| [`world.packet_budget_check = "off"\|"log"\|"refuse"`](ref:setting/packet_budget_check) | How much a game sends | `"log"` | `set packet_budget_check` |

The server gets to know the models of the game's own streets as people play, and remembers them. A
resource lets a model in, or keeps it out, with
[`Vehicle.SetProposalAllowed`](ref:function/Vehicle.SetProposalAllowed).

### Fuel

The game has fuel of its own: an engine that runs, electric or not, slowly empties its vehicle's
tank. `world.vehicle_fuel_use` says how fast, for every vehicle on your server: `1` is the game's own
amount, `0.5` half of it, `2` twice, up to `10`. At `0` a tank never drops: engines use nothing,
and a tank that was shot does not run empty either (it still drips, and can still burn).

Your server holds what is in every tank: it is the same for the next player who drives the car, and no
player's game can fill one by itself. The game does not offer its gas stations' pumps on a server yet. So
either let a resource refuel cars (the developer guide shows how, in
[Vehicles](../developers/vehicles.md#fuel)), or set the use to `0`:

```toml
[world]
# Nobody runs dry.
vehicle_fuel_use = 0
```

A change reaches every game within a few seconds. Off your server the game uses fuel as it always
does. Not checked in the game yet.

Once the game offers its pumps, `places.gas_stations = true` lets players fill up there. Your server
decides whether the car stands at a gas station, how many litres went in, and the price: the litres times
`money.fuel_price`. It is paid in cash, then from the bank; whoever has too little gets no fuel. With
`money.enabled = false`, and for a player without a portal account, it costs nothing. A resource can
refuse a payment and hear each fill-up.

### The server's radio station

A server can have its own radio station: a stream on the web that cars tuned to it play
instead of the game's radio, for everyone in them and around them. Resources put a car on it
([`vehicle:SetRadioStation('server')`](ref:method/Vehicle:SetRadioStation)).

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`radio.station_url = "https://..."`](ref:setting/radio_station_url) | The station's stream. Unset or not an `https://` address on a host name: no station on the air | unset | `set radio_station_url` |
| [`radio.station_name = "name"`](ref:setting/radio_station_name) | The station's name, up to 64 characters | unset | `set radio_station_name` |

```toml
[radio]
station_url = "https://radio.example.com/live.ogg"
station_name = "Night Drive"
```

The stream is a site on the web, so each player's launcher asks them before they join whether it may be
played, with your station's name. For a player who does not allow it, the station is silent; their answer
is kept on their PC, and they can change it in the launcher. After you set another address, players hear it
from their next join on.

Each player's game fetches the stream itself, so it must be reachable from the internet and in
a format the game's pages play: an Ogg or MP3 stream over HTTPS is the safe choice. A change on the console
reaches every game within a few seconds. Only stream what you have the right to stream.

A vehicle is abandoned when nobody sits in it and no player is within 300 m. The server holds
at most 4096 entities in all, and keeps no vehicle across a restart: saving cars is a
resource's job.

Resources can put players and entities in **routing buckets**: worlds side by side, each with
its own players, vehicles, streets, time and weather (see the developer guide's
[Routing buckets](../developers/routing-buckets.md)). Bucket 0, where everyone starts, never
closes. Another bucket that no player has been in for `world.routing_bucket_idle_seconds` closes, and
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

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`money.start_cash = n`](ref:setting/money_start_cash) | The cash of a portal account your server sees for the first time, 0 to 2147483647 dollars | 0 | `set money_start_cash` |
| [`money.start_bank = n`](ref:setting/money_start_bank) | Its bank balance, 0 to 2147483647 dollars | 0 | `set money_start_bank` |
| [`money.fuel_price = n`](ref:setting/fuel_price) | What a litre of fuel costs at the game's gas stations, 0 to 1000 dollars; 0 is free (see [Fuel](#fuel)) | 1 | `set fuel_price` |
| [`money.from_game = "on"\|"log"\|"spend"\|"off"`](ref:setting/money_from_game) | Whether money the game itself hands out (loot, a pawn shop's pay, a robbery) counts | `"log"` | `set money_from_game` |
  balance your server has (their game is given it back); money the game takes and moves between

```toml
[money]
start_cash = 500
start_bank = 5000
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
- `money.from_game` says whether money the game hands out counts. With `on` it does unless a
  resource refuses it. With `log` it does too, and the server's log says when no resource agreed
  to it. With `spend` it counts only when a resource agrees. With `off` it never does. Refused, the
  player keeps the balance your server has and their game is given it back. Money the game takes
  and moves between cash and bank counts in every case.
- With `money.enabled = false`, your server keeps no money: nothing is given or changed, your
  resources' money methods answer `unsupported`, the console's `money` says money is off, and
  the cash and bank leave every player's HUD (`hud.money` is off whatever you set). The
  balances your server already keeps stay in `db/world.sqlite` and are back when you turn it on
  again. Use it when your resources keep money their own way, and turn `places.banks` and `places.atms` off
  with it: the game's own banks and cash machines would still run the game's own money.
  Set it in the file: when you turn it off while players are in, their HUD follows at once,
  and the rest of their game once they join again. Turned on, every game is told its player's
  balances at once.

## Updates

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`updates.channel = "name"`](ref:setting/sv_updatechannel) | The channel whose builds are installed: `release` or `dev` (Dev needs a license key whose owner has the developer role) | `"release"` | start only |
| [`updates.restart_when_empty = true\|false`](ref:setting/sv_autoupdate_restart) | Restart into a newer build as soon as nobody plays or joins; off, it waits for the next start | `true` | start only |

```toml
[updates]
channel = "release"
restart_when_empty = true
```

The server installs newer builds of its channel by itself; no setting turns that off. It looks for one
when it starts, and only then: a running server gets a newer build after its next restart. It downloads it, checks its signature and its files, has the new program read your
`.toml` files, and restarts into it once nobody is playing or joining. A build that does not start is
taken back by itself. Your `.toml` files, `resources` and `db` are never touched. In Docker, the image is
updated instead. See [Updating](updating.md#automatic-updates). The key `automatic` of build 14 and older
counts for nothing any more; a file that still has it is read as ever.

New server builds come out on Dev first and reach Release when the ROME VI team publishes them
there. `updates.channel = "dev"` follows the Dev builds, which are for developers: the server asks
for them with its license key, and the portal lists them only when the account that owns the
key has the developer role. Any other server set to `dev` says so once in its log and follows
`release`, so it still gets fixes. See [The Dev channel](updating.md#the-dev-channel).

## The portal's panel and planned restarts

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`portal_control.enabled = true\|false`](ref:setting/portal_control) | Control the server from [its panel on the portal](panel.md) | `true` | start only |
| [`portal_control.rights = ["...", "..."]`](ref:setting/portal_control_rights) | What the portal may be used for here, whoever asks: `view`, `players`, `resources`, `console`, `settings`, `power`, `backups`, `setup` | all of them | start only |
| [`portal_control.accounts = ["name", "..."]`](ref:setting/portal_control_accounts) | The only portal accounts besides yours whose orders count, by username; empty: everyone you added on the portal | `[]` | start only |
| [`portal_control.statistics = true\|false`](ref:setting/portal_control_statistics) | Send the portal the server's hourly sums for its panel | `true` | start only |
| [`restarts.at = ["HH:MM", "..."]`](ref:setting/restart_at) | Times of day at which the server restarts, by its machine's clock | `[]` | start only |
| [`restarts.warn_minutes = n`](ref:setting/restart_warn_minutes) | How many minutes before it players are first told, 0 to 60; 0: only in the last seconds | `15` | start only |

```toml
[portal_control]
rights = ["view", "players", "resources", "power"]

[restarts]
at = ["05:00"]
```

The panel can never change `[portal_control]`: only this file on the server's machine does. See
[The server panel](panel.md).

## Logging

| Key | What it does | Default | Console |
| --- | --- | --- | --- |
| [`server.verbosity = "level"`](ref:setting/verbosity) | How much the log shows: `error`, `warn`, `info`, `debug` or `trace` | `"info"` | live, as `server.verbosity` |

```toml
[server]
verbosity = "debug"
```

On the console, `verbosity debug resource` raises one topic only, and `verbosity default
resource` puts it back. The topics are `server`, `portal`, `update`, `player`, `admin`,
`resource`, `mods`, `script`, `hook`, `event`, `command`, `setting`, `reach`, `money` and `rcon`. See
[The console](console.md).

## Resources and permissions

| Key | What it does | Console |
| --- | --- | --- |
| [`resources.start = ["name", "..."]`](ref:setting/resources.start) | The resources to start, in this order, each after those it depends on; `"[category]"` is every resource of that folder | [`ensure`](ref:command/ensure), [`start`](ref:command/start) |
| [`include = ["file.toml"]`](ref:setting/include) | Other files to read ([More than one file](#more-than-one-file)) | [`exec`](ref:command/exec) |
| [`[permissions.<principal>]`](ref:setting/permissions) | Who belongs to a group, an account or a resource, and what it may do | [`add_ace`](ref:command/add_ace), [`remove_ace`](ref:command/remove_ace), [`add_principal`](ref:command/add_principal), [`remove_principal`](ref:command/remove_principal) |

`resources.start` is the only start list: with an empty one the server starts with no
resources. See [Resources](resources.md) and [Permissions](permissions.md).

## Database

Where your resources' tables are ([`Database`](ref:class/Database) in scripts). Everything but `type` and
`timeout_ms` is for MySQL, MariaDB and PostgreSQL alone.
[Databases and backups](databases-and-backups.md) goes through it step by step.

| Key | What it does | Console |
| --- | --- | --- |
| [`database.type = "sqlite"`](ref:setting/database_type) | `sqlite` (nothing to set up), `mysql`, `mariadb` or `postgres` | restart |
| [`database.host = "127.0.0.1"`](ref:setting/database_host) | The database's address, without the port | restart |
| [`database.port = 3306`](ref:setting/database_port) | Its port. Not set: 3306 for MySQL and MariaDB, 5432 for PostgreSQL | restart |
| [`database.name = "romevi"`](ref:setting/database_name) | The database's name | restart |
| [`database.user = "romevi"`](ref:setting/database_user) | The user the server signs in as | restart |
| [`database.password = "..."`](ref:setting/database_password) | That user's password, in `secrets.toml` | restart |
| [`database.connections = 4`](ref:setting/database_connections) | How many statements it works on at once for this server, 1 to 32 | restart |
| [`database.timeout_ms = 2000`](ref:setting/database_timeout_ms) | How long a statement may take, 100 to 60000 milliseconds | restart |
| [`database.tls = "auto"`](ref:setting/database_tls) | `auto` encrypts the connection unless the database is on this PC or in a private network; `on`; `off` | restart |
| [`database.ca_file = "file.pem"`](ref:setting/database_ca_file) | The certificate of the authority that signed the database's certificate, when it is your own | restart |

## Backups

| Key | What it does | Console |
| --- | --- | --- |
| [`backups.every_hours = 24`](ref:setting/backup_every_hours) | How often a [backup](databases-and-backups.md#backups) is made, up to every 720 hours; 0 makes none | `set backup_every_hours` |
| [`backups.keep = 7`](ref:setting/backup_keep) | How many of them are kept | `set backup_keep` |
| [`backups.folder = "backups"`](ref:setting/backup_folder) | Where they are, seen from the server's folder | restart |

## Variables for your resources

`[variables]` holds your resources' own settings, under any name; they read them with
[`Server.GetSetting`](ref:function/Server.GetSetting):

```toml
[variables]
chat_max_length = 200
shop_currency = "dollars"
```

A value is text, a number, `true` or `false`. A table inside groups them: `price` under
`[variables.garage]` is the variable `garage.price`. A password or an address with a password in it
goes in `secrets.toml`, under `[variables]` there. On the console, `set garage.price 500` changes one.

A name is up to 64 letters, digits, `_`, `-`, `.` or `:`, its table's name included; a text up to
1024 characters on one line; at most 256 variables. None may have the name of one of the server's
own settings. Values are never written to the log. The shared world's
settings above (such as `world.population_crowd`) can be read the same way. Which variables a
resource reads is up to its author.

## A complete example

```toml
#:schema https://docs.romevi.net/schema/server.json
include = ["permissions.toml"]

[server]
name = "Leonida Freeroam (EU)"
max_players = 32
verbosity = "info"

[network]
listen = "0.0.0.0:46060"

[voice]
radius = 30

[combat]
hit_rewind_ms = 200

[world]
population_crowd = 0.8
population_traffic = 0.8
vehicle_abandon_seconds = 600
map_revealed = true

[places]
real_estate = false

[game]
police = false

[phone]
enabled = true

[money]
start_cash = 500
start_bank = 0

[resources]
start = [
    "[core]",
    "[gameplay]",
]

[updates]
channel = "release"
```

```toml
# secrets.toml
[server]
license_key = "romevi_sk_..."
```
