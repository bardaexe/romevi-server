---
title: The console
description: The server's console, its keys, and every built-in command.
audience: owners
order: 5
section: Running a server
---

# The console

The server's window is its console. The log prints above a `romevi ›` prompt, one line each:
the time, the topic, and what happened. You type commands at the prompt.

```text
12:04:31  resource  chat started
12:04:31  resource  error: shops did not start: server.lua line 42: attempt to index a nil value (local 'item')
12:05:02  script    chat · Kai said hello
romevi › status
```

The same commands work from the game's chat and from tools, once you allow it: see
[The console from elsewhere](rcon.md).

A line is the time, the topic, then the message. Errors start with `error:`, warnings with
`warning:`. A resource's own [`print`](ref:global/print) shows under the `script` topic as
`<resource> · <text>`. No line can move the cursor, clear the screen or change the window's
title: control characters in a message show as text, such as `\x1b`, and only the colours a
resource prints show, in a terminal that shows colours.

The log is kept in files too, one for each day, in the `logs` folder beside `server.toml`: the last 30 days, at
most 128 MiB. You can read and search it, and run commands, in the [server panel](panel.md).

## Players coming and going

Each step of a player has its line, under the topic `player`:

| Line | What happened |
| --- | --- |
| `Kai is connecting: their game is starting` | They pressed Join and answered what the launcher asked; it starts their game |
| `Kai's game has started, after 48 s` | The game runs and joins now |
| `Kai is connecting: the resources decide` | A resource (a queue, a whitelist) lets them in or refuses them |
| `Kai was not let in, after 0 s: the server is full` | The join was refused, and why. Said once a minute for each name |
| `Kai joined as player 4 (1/32 players, ...)` | They have a slot; the game is still loading |
| `Kai (player 4) is loading the server's files` | Their game fetches your resources' pages |
| `Kai (player 4) is in free roam, after 21 s` | They are in the server's world |
| `Kai spawned at ...` | A resource spawned them: others see them |
| `Kai (player 4) left: they quit the game` | They left on purpose, with the way when it is known (another server, single player, their launcher closed). The slot is free at once |
| `Kai (player 4)'s game crashed (exit code 0xC0000005)` | Their game crashed or was ended from outside. The slot is free at once |
| `... while still loading, after 40 s` | After a line above: they never got into the world |
| `lost the connection to Kai (player 4): the seat is kept for 60 s` | Their game went silent. Next comes `Kai (player 4) came back after 6 s` or `Kai (player 4) did not come back: the seat is free` |
| `lost the connection to Kai (player 4) and their launcher: the seat is free` | Both went silent, on a server that needs the launcher. When their connection is back, the game joins again as a new player |

How a player left is what their own game or launcher says: useful to know, never proof.

## Keys

- **Tab** opens completions with a description of each: commands first, then whatever the
  command takes next (players by id and name, resources, categories, settings, levels,
  topics, a resource command's `--options`). Tab again moves through them.
- The **grey hint** after the cursor shows what a command takes. **→** accepts the rest of a
  command's name.
- **↑** and **Ctrl+R** go back through earlier commands. They are kept in
  `db/console_history.txt`.
- A known command shows green as you type it, an unknown one red.
- **Ctrl+C** twice, **Ctrl+Break**, **Ctrl+D**, `quit` or closing the window stops the server
  cleanly. A closed window has about 5 seconds, `quit` as long as the saves need.

## Commands

| Command | What it does |
| --- | --- |
| `help [command]` | Every command, or one command's arguments and options |
| `status` | Name, UDP address, how it is reached, server key, open connections, players, resources, voice, whether anti-cheat detection runs, uptime, what synchronisation costs, the bytes sent and received by kind (see below), and the routing buckets open besides 0 |
| `players` | Who is on: their ids, names, admins, reconnecting players, routing buckets other than 0 and portal account ids |
| `kick <player> [reason]`, `ban <player> [length] [reason]`, `unban <account>` | [Moderation](moderation.md) |
| `admins`, `admin add\|remove <account>` | List admins, or add and remove one until the server restarts |
| `flightrecord [player]` | Ask a player's game (or every game) to write its flight recorder: see [Testing with bots](testing-with-bots.md#the-flight-recorder) |
| [`money <player> [cash\|bank set\|add\|remove <amount>]`](ref:command/money) | A player's cash and bank, or change one (see below) |
| [`skin_clear <player>\|all`](ref:command/skin_clear) | Remove the skin this server keeps for a player's account, or every one: [Players' characters](characters.md#removing-kept-skins) |
| `add_ace`, `remove_ace`, `add_principal`, `remove_principal` | [Permissions](permissions.md), until the server stops |
| `list_aces`, `list_principals`, `test_ace <principal> <object>` | What the permissions are, and whether one is allowed |
| `sv_hostname [name]`, `sv_maxclients [slots]` | Show or change the server's name and its player slots |
| `set [name] [value]`, `unset <name>` | List, show or set a setting or a variable; put one back to its default |
| [`backup`](ref:command/backup), `backup now\|list\|check\|remove\|restore\|cancel` | Make, list, check, remove or restore backups ([Databases and backups](databases-and-backups.md#on-the-console)) |
| [`database`](ref:command/database) | Where the resources' tables are, the connections, what waits, the last error |
| `verbosity [level] [topic]` | How much the log shows |
| [`exec <file.toml>`](ref:command/exec) | Read a file of the server's folder and apply what counts at once |
| [`visibility`](ref:command/visibility), `visibility why <viewer> <target>` | What hides what: the boxes, the pairs shown and hidden, the sight checks, the cover counts; or why one player is shown another ([Visibility and cover](visibility.md)) |
| [`occluder ...`](ref:command/occluder), [`occluder_remove <name>`](ref:command/occluder_remove) | Put up or take away a box that blocks sight |
| [`add_world_event_free_zone ...`](ref:command/add_world_event_free_zone), [`remove_world_event_free_zone <name>`](ref:command/remove_world_event_free_zone) | Keep a part of the map free of the game's [street events](world-events.md), or take that back. Not yet active |
| [`anticheat`](ref:command/anticheat), `anticheat flags [player]`, `anticheat clear <player> [category]`, `anticheat exempt <player> <what> [seconds]` | How the anti-cheat stands; who has a flag; clear one; tell it what a player may do ([Anti-cheat](anti-cheat.md)) |
| `reach` | How players reach the server now: the home network's port, UPnP, the address outside and whether players can punch through the router, or the relay in front ([Reach](server-toml.md#reach)) |
| `relays` | The relays in front of the server (`relays` in `server.toml`): each one linked or not and why, where players connect, the round trip, the players through it and what it refused, and what the server dropped ([Hosting behind a relay](relay.md)) |
| `clear`, `quit` | Clear the screen; stop the server |
| [`restart_server`](ref:command/restart_server) | Stop the server cleanly and start it again at once; players get no notice and reconnect by themselves |

The console has a name of its own for each setting of `server.toml`: `set visibility_rays 800` is
`rays` under `[visibility]`. [server.toml, table by table](server-toml.md) and each setting's reference
page show both. Earlier builds had console commands of their own for three settings; they are gone:

| Earlier builds | Now |
| --- | --- |
| `hostname <name>` | `sv_hostname <name>` |
| `maxclients <n>` | `sv_maxclients <n>` |
| `voice_radius <m>` | `set voice_radius <m>` |

`set hostname ...` and `set maxclients ...` now only make variables for resources, and change
nothing about the server: use `sv_hostname` and `sv_maxclients`.

## Resource commands

Each takes a resource's name or a `[category]`. See [Resources](resources.md).

| Command | What it does |
| --- | --- |
| [`ensure <resource>`](ref:command/ensure) | Start a resource (or a `[category]`), or restart it when it runs |
| [`start <resource>`](ref:command/start) | Start a resource, or every resource in a `[category]`, from its files; refused if it already runs |
| [`stop <resource>`](ref:command/stop) | Stop a resource, or every resource in a `[category]` |
| [`restart <resource>`](ref:command/restart) | Stop a resource (or a `[category]`) and start it again from its files |
| [`refresh`](ref:command/refresh) | Restart every resource from its files |
| [`resources`](ref:command/resources) (`res`) | Every resource, running or not, why one failed, and each running one's script time |
| [`profiler`](ref:command/profiler), `profiler start [resource] [seconds]`, `profiler stop` | What each running resource costs; record which of its functions run, into a file |

### Which resource costs what

`resources` shows beside each running resource how long its scripts ran per second of real time
over the last two seconds or more, as `scripts 1.2 ms/s`: its events, timers, threads and
commands together. The server runs every resource's scripts on one thread, so these figures add
up to how busy that thread is. A resource at hundreds of ms/s slows every other one down. A
resource shows no figure in its first two seconds.

`profiler` shows more of each: its share of every turn of that thread, memory, events, bytes to and
from players' games, database calls, timers and waiting threads. `profiler start` finds out which
function of a resource is the slow one. See [The profiler](../developers/profiler.md).

Resources add their own commands with [`Command.Register`](ref:function/Command.Register).
They show in `help` with the arguments and `--options` their resource describes, and
complete with Tab like the built-in ones. A resource's own variables are read by its
scripts with [`Server.GetSetting`](ref:function/Server.GetSetting).

## What `status` says about traffic

After the line about synchronisation, `status` adds what the server has sent and received since
it started, in all and on average a second, then by kind. A kind that carried nothing yet is
left out.

```text
romevi › status
  ...
  syncs       48210 answered · 41 µs each, 9 µs under the world's lock · 31 B in, 412 B out each · 19.8 a second per player
  threads     transport 9 % · scripts 6 % · requests 1 % of a core
  lanes       2 of 7 at work: 33 % · 31 %
  sent        21.3 MB, 9.8 kB/s on average · players 17.1 MB · entities 2.9 MB · pushes 1.1 MB · session 120.4 kB · files 96.0 kB
  received    1.6 MB, 740 B/s on average · players 1.5 MB · pushes 3.1 kB · session 61.2 kB · files 2.0 kB
  held back   18342 poses of players standing still, shown as they were a moment before
```

| Kind | What it carries |
| --- | --- |
| `players` | Sent: each view's header and the other players in it (where they are, how they move, their vehicle and weapon). Received: each game's own state, 40 times a second unless [`network.sync_rate`](ref:setting/sync_rate) says otherwise |
| `entities` | The shared vehicles, peds and objects in the views |
| `body_poses` | Players' body poses: received, each game's own; sent, the others' passed on ([Other players' bodies](server-toml.md#other-players-bodies)) |
| `pushes` | The server's orders to games, resources' events and the pages' messages |
| `session` | Joining, taking a seat back after a lost connection, and the games' requests with their answers |
| `files` | Resources' pages and files as games download them |
| `voice` | Proximity voice |
| `launcher` | The launchers' leases (servers that require the launcher) |
| `lookups` | Looks at the server: its public facts for the server list, tools reading the roster, account sign-in |

**Held back** counts how often a view showed a player who stands still as they were a moment
before, instead of a pose that differs from it by a few millimetres or a fraction of a degree.
Such a player is sent at most four times a second; the first real move (a step, a turn, drawing
a weapon, getting in or out of a vehicle) goes at once. Nothing about this is a setting: hits,
the movement checks and resources always use the newest pose; only what other games are sent
is thinned.

## Is the server keeping up?

Three lines of `status` say it, all for the last second:

- **`a second per player`** at the end of `syncs`: how many of each player's updates the server
  answered. It is between 20, where nothing moves near the players or many play, and
  [`network.sync_rate`](ref:setting/sync_rate) (40). While it stays at 20 or more the server keeps
  up; when it falls below with many players on, everyone's movement gets coarser.
- **`threads`**: how busy the server's main threads are, each in percent of one processor core.
- **`lanes`**: the threads that serve the players: how many are at work of those the server may
  use, and how busy each is. The server puts one more to work long before the others are busy, so
  that nobody waits when the machine has something else to do for a moment, and lets it rest again
  when there is less to do.

| Thread | Its work |
| --- | --- |
| `transport` | Reading every packet from the network and handing it to its player's lane |
| `scripts` | Every resource's scripts. `resources` says which one takes how much |
| `requests` | Joining, pages' messages and the games' other requests, on many threads together |

One thread can use one core and no more, so a line near 100 % is what holds the server back, even
when the machine has other cores free. `scripts` near 100 % is a resource's doing: find it with
`resources`. When **every** lane is at work and near 100 %, the machine has too few cores for the players
standing together (or `server.threads` is set too low).

`views left out` after the lanes counts how often a lane found several updates of one player
waiting and answered only the newest. A few are normal after a pause of the machine. When the
number keeps growing, the server is behind.

## How much the log shows

The levels are `error`, `warn`, `info` (the default), `debug` and `trace`. At `debug` and
`trace` the log also shows hooks, commands and every event resources handle.

```text
romevi › verbosity debug              # everything at debug
romevi › verbosity debug resource     # only the resource topic at debug
romevi › verbosity default resource   # put that topic back
```

The topics are `server`, `portal`, `update`, `player`, `admin`, `resource`, `mods`, `script`, `hook`,
`event`, `command`, `setting`, `reach`, `money` and `rcon`. `verbosity` under `[server]` in `server.toml` sets the level at start.

## Money

The server keeps every player's cash and bank balance itself, per portal account, in
`db/world.sqlite`: the same after a restart and on every visit. `money` reads and changes them
for a player who is on the server, by their id (`players` lists the ids):

```text
romevi › money 3
✓ Kai · #3: cash $1,500 · bank $20,000
romevi › money 3 cash add 500
✓ Kai · #3: cash $2,000 (was $1,500)
romevi › money 3 bank remove 50000
✗ Kai · #3 has only $20,000 bank; nothing was taken
```

- `set`, `add` and `remove` change one balance, `cash` or `bank`, by whole dollars.
- A balance holds 0 to 2,147,483,647. A change past that is **refused**, and nothing changes;
  the server never cuts a balance down to fit. Taking more than a player has takes nothing.
- Every change is written at once and shows in the log under the `money` topic, with who made
  it.
- A player may run `/money` too when an ACE allows them `command.money`; admins may, as
  `group.admin` is allowed every command. See [Permissions](permissions.md).
- With `set money_enabled off` the server keeps no money, and `money` only answers
  `Money is off on this server (set money_enabled on).`

What new players start with, and whether money the game hands out counts, are `server.toml`
settings: see [server.toml](server-toml.md#money).

## Settings on the console

`set` with no arguments lists every setting and variable. `set population_crowd` shows one;
`set population_crowd 0.5` changes it. A value out of range is refused with what the setting
takes, and the old value stays. A change lasts until the server restarts: write it in `server.toml` to
keep it.

The license key, the world weather, the relays and a few others are read at start only. The console
refuses them, for example with
`world_weather is read when the server starts; change weather under [world] in server.toml and restart`.
A variable whose name contains `key`, `secret`, `token`, `password` or `connection_string`, and every
variable of `secrets.toml`, is never shown. The log hides the value too when you or a resource set one, and
such a line is not kept in `db/console_history.txt`.

`exec server.toml` applies a file you changed without a restart: its settings, its permissions, its
variables and its boxes, and it starts the resources of its list that do not run. What is read at
start only is named and left as it is. A file with a mistake in it changes nothing.

## Tools beside the server

The program has a few commands of its own, run from a terminal in the server's folder
**while the server is stopped** (only one process may open the account database):

| Command | What it does |
| --- | --- |
| `romevi-server init [--directory <folder>]` | Writes `server.toml`, `permissions.toml` and `secrets.toml` if they are missing |
| `romevi-server check [--config <file.toml>]` | Reads the files as a start does, [`mods.toml`](mods.md) too, and says what is wrong with them, or that they are good. With MySQL, MariaDB or PostgreSQL it also connects to the database. Starts nothing; also works while the server runs |
| `romevi-server backup now\|list\|check\|remove\|restore` | [Backups](databases-and-backups.md#on-the-console) while the server is stopped |
| `romevi-server database move` | Copies the resources' tables from SQLite to the database `server.toml` names: [Move your tables](databases-and-backups.md#move-your-tables) |
| `romevi-server server-key` | Prints the server key: what the portal lists and players' games check (see [Install](install.md#the-server-key)) |
| `romevi-server auth-key` | Prints the server's sign-in public key |
| `romevi-server profiles` | Lists the player profiles in the account database, while the server is stopped (on a running server, `players` shows each player's account id) |
| `romevi-server inspect --server <ip:port>` | Lists who is on a running server, without taking a slot. For a server on another PC, add `--server-key <key>` (its `server-key`); it is checked like a game checks it |
| `romevi-server occlusion-map <file> [--version <n>]` | Checks an occlusion map the way the server checks one at start and says what it covers; with `--version`, prints the description the portal publishes with it. See [Visibility](visibility.md#baking-your-own-map) |
| `romevi-server bot [options]` | Headless players that join a development server on this PC and stand, walk, replay a path or sit in a vehicle; runs beside the server. See [Testing with bots](testing-with-bots.md) |
