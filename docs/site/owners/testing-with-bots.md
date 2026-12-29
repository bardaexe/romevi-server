---
title: Testing with bots and the flight recorder
description: A development server on your own PC, headless players that join it and stand, walk, replay a recorded path or sit in a vehicle, and the flight recorder each game writes of how it showed the others.
audience: owners
order: 11
section: Running a server
---

# Testing with bots and the flight recorder

Most of what a shared world does only shows with a second player: how others move in your game,
how a car you drive looks to a passenger, whether a resource treats two players right. A **bot**
is that second player without a second person or a second game: a headless player that joins
your server over the same network protocol as a game, and stands, walks, replays a recorded path
or sits in a vehicle. In your own game it looks like any other player.

The **flight recorder** is the other half: each game keeps the last 90 seconds of where it put
the other players and the vehicles against where they should have been, and writes them to a
file you can open in a spreadsheet.

Bots join only a **development server**: a server on your own PC, for testing, that runs without
a license. A bot never uses a license key or anyone's account.

## A development server

Make a folder for it, apart from your real server, and run `romevi-server init` there to get its
`.toml` files. Then, in that `server.toml`:

```toml
[server]
development = true

[network]
listen = "127.0.0.1:46060"
```

and **no** license key: leave `license_key` in `secrets.toml` empty. Start the server as usual
(`romevi-server` in that folder). The log says so:

```text
development mode: no license, not listed on the portal, on this PC only; players without an account (bots) may join
```

What changes in development mode:

- **No license, no portal lease.** The server is not listed on the portal. Its slots are
  `max_players` (or the default).
- **This PC only.** It listens on `127.0.0.1`; any other `listen` address refuses to
  start, and so does `development = true` with a `license_key`.
- **Players without an account may join** (that is what a bot is). You join from the launcher as
  on any server, signed in with your account: choose the server by its address, `127.0.0.1:46060`.
  No launcher lease is asked for.
- **No owner from the portal.** Only the admins in `permissions.toml` (and those you add on the
  console) can run admin commands.

Everything else is your normal server: your resources, your `permissions.toml`, your world
database in `db/`. A spawn resource spawns bots as it spawns everyone; a bot answers the spawn as
a game does and starts where it was put.

## What a bot can and cannot do

A bot has a **temporary profile**: your resources see it as a player with one identifier,
`romevi:` and a number, new each time the bot joins. So everything that follows a spawn can be
tested without the game: [`Player.OnSpawned`](ref:hook/Player.OnSpawned), loading a character,
giving weapons, starting a job, commands, seats, other players near it.

| | A bot |
| --- | --- |
| Is spawned, moved, frozen, put in a seat, kicked by your resources | yes: it is where you put it |
| Health and armour | as a game reports them: 200 when it is spawned, then what the server says. `player:GetHealth()`, `SetHealth`, `SetArmour`, hits of other players and explosions all work on it |
| Death | it falls and lies where it died, in its seat if it sat in a vehicle, and does nothing until it is spawned again, by your resource or by the server's own respawn |
| A skin you give it | it says at once that it was made: `player:GetSkin()` has it |
| A weapon you give it | in its hand, with the rounds you gave; given without rounds, it has 30 |
| Shoots | with `--shoot <player id>`: real shots at that player, which the server judges as it judges any player's |
| Regains health by itself, falls, drowns, is hurt by the game's own world | no |
| `player:GetIdentifiers()` | `romevi:<number>`, another one at each join |
| [`player.Account`](ref:property/Player.Account) | `nil`: it has no portal account |
| The server's money, data kept with `persist`, attribute ranks | none, as for any player without an account |
| A ban | refused; kick it instead |
| Runs natives, in-game functions and pages | no: there is no game behind it |

The server itself writes nothing down about a bot. A resource that keeps players in its own
tables by identifier does: it makes a new player there at each join of a bot, so test with a
database you can throw away. Only a development server gives such profiles; a server with a
license lets in signed-in players only.

## Starting bots

Run the bot command from a second terminal while the development server runs:

```text
romevi-server bot --walk
```

| Option | What it does |
| --- | --- |
| `--server <ip:port>` | The development server, on this PC. Default `127.0.0.1:46060` |
| `--name <name>` | The bot's name, up to 20 letters, digits, `-` and `_`. Default `bot`. With `--count` above 1, each gets a number after it: `bot1`, `bot2`, ... |
| `--count <n>` | How many bots join, 1 to 2048. Default 1 |
| `--seconds <n>` | How long they stay. Without it, until you press Ctrl+C |
| `--at <x,y,z>` | Where a bot is until the server spawns it, in metres. Default `0,0,0`. On a server whose resources spawn every player, the spawn decides |
| `--walk` | Walk a loop of 10 m at walking pace, starting where the bot was put |
| `--path <file.csv>` | Replay a recorded path over and over (the format is below) |
| `--from-spawn` | With `--path`: play the path from where the bot was put, not where it was recorded |
| `--vehicle <id>` | Go to this shared vehicle and ask for a seat in it (the id is the vehicle's server id, as your resources see it) |
| `--seat <n>` | With `--vehicle`: the seat asked for, `-1` to drive, `0` and up for passengers. Default `0`. With `--count`, each further bot asks for the next seat |
| `--shoot <player>` | Shoot at this player (their player id), as long as the bot sees them, they are alive, and it has a weapon with rounds. Your resource gives the weapon |
| `--every <seconds>` | With `--shoot`: the time between two shots, 0.05 to 3600. Default 1 |
| `--tone` | Speak a beep on the bot's voice, half a second on and half off, so you can test hearing voice alone: stand near the bot and you hear it from where it stands. The server needs voice (`radius` under `[voice]`) |
| `--speech <file.wav>` | Speak a sound file on the bot's voice, over and over with a second's pause, so you can hear alone how speech sounds near, on a channel or through a voice effect. A mono 16-bit WAV file at 48,000 samples a second, up to 16 MiB. Not together with `--tone` |
| `--recordable` | With `--tone` or `--speech`: the bot says that its voice may be recorded, as the game of a player who allowed it does. Without it, the bot's voice is left out of the [recordings](../developers/recordings.md) your resources make of a player's game |

With none of `--walk`, `--path` or `--vehicle`, a bot stands where it was put. Each bot prints
what happens to it: when it joined and its player id, where it was spawned, the seat it got or
why it was refused, its health after each hit, the weapon it was given, and what its shots did.

When a bot stops, the server takes it for a lost connection: its slot is kept for a little over a
minute and then freed, and the log says `bot1 (player 1) did not come back: the seat is free`. Bots
started again within that time take new player ids and new slots.

```text
romevi-server bot --count 4 --walk --seconds 300
romevi-server bot --name rider --vehicle 1048577 --seat 0
romevi-server bot --path fight.csv --from-spawn
romevi-server bot --name shooter --shoot 1 --every 0.5
romevi-server bot --name speaker --walk --tone
romevi-server bot --name speaker --speech hello.wav
```

A bot moves as fast as a game may: a path or a vehicle far from it is reached quickly, in a
straight line (it is not a person walking there), and from then on it keeps the path's own pace.

**A seat.** A bot waits until it sees the vehicle (when the vehicle is in range of it, as for a
game), goes to it, and asks for the seat from 3 m away. A refused seat is asked for again every
5 seconds. Seated, it rides where the vehicle is; a resource can put it in another seat or take
it out, as any player.

**A fight.** A resource like this one gives everyone something to fight with:

```lua
Player.OnSpawned(function(player)
    player:GiveWeapon('WEAPONSPEC_PISTOL_SERVICE_DEFAULT', { ammo = 100 })
    player:SetArmour(50)
end)

Player.OnDied(function(player, death)
    print(player.Name, 'died')
end)
```

Start a bot to be shot at, read its player id in what it prints, and start a second one with
`--shoot` and that id. Each shot goes through everything a player's does:
[`Player.OnShot`](ref:hook/Player.OnShot), the server's checks,
[`Player.OnDamaged`](ref:hook/Player.OnDamaged), the armour first and then the health, and
[`Player.OnDied`](ref:hook/Player.OnDied) at the end. With your own player id it shoots at you.
When a bot holds its fire it says why (no weapon, no rounds, the player is out of its sight or
dead), and when the server refuses its hits it prints the code: 10 for an invincible player, 9 for
a teammate, 11 for a weapon out of its range, 13 for cover in between, and 14 for a weapon that is
not allowed, fires too fast or has no rounds.

Shoot at a bot yourself and your crosshair marks your hits and the kill; let a bot shoot at you and
your game shows that you are hit. To see someone die in a car, put a bot in one with
[`player:PutInVehicle`](ref:method/Player:PutInVehicle) in `Player.OnSpawned` and shoot at it there:
it stays dead in its seat until it is spawned.

A bot aims at the middle of the player and never misses, does not shoot from a vehicle, and does
not know the game's ammunition types: the type of its rounds has the weapon's own number.

If the server does not let a bot in, it says why: a server that is not in development mode
answers that it lets in signed-in players only; another build of the server answers that it
speaks another protocol (run the bot command from the same build as the server).

## The path file

A path is a text file of comma-separated values, one point a line:

```text
seconds,x,y,z,heading
0.0,215.3,-810.2,30.7,90
0.5,214.6,-810.2,30.7,90
1.0,213.9,-810.4,30.7,95
```

| Column | What it is |
| --- | --- |
| `seconds` | The time from the path's start, 0 or more. Each line's time is later than the line before |
| `x`, `y`, `z` | The place in the game's world, in metres |
| `heading` | The way the bot faces, in degrees, as the game counts them: 0 faces north, 90 west |
| `doing` | May be left out. What the bot does from this point on: `jump`, `air`, `climb`, `swim`, `crouch`, `aim`, `shoot`, `melee`, `reload`, `limp`, `dead`, several joined by `+`; `weapon:` with a weapon's hash in hexadecimal digits puts it in its hand, aimed straight ahead (`aim+weapon:63701876`) |

Blank lines and lines starting with `#` are skipped, and so is a first line of column names.
Between two points the bot moves in a straight line at the speed between them, turning the short
way; its walk, run or sprint follows from that speed. When the path ends, it starts again from
its first point. A path has at most 100 000 points and a file at most 16 MiB; a file with a bad
line is refused with the line's number.

## The flight recorder

Each player's game keeps, for each other player near it and each vehicle copy it puts in place,
up to ten samples a second over the last 90 seconds: where the session wanted the copy, where
the game actually had it, and what the copy was told. Memory is bounded: at most 64 copies at
once.

It writes them as a file:

- when the game leaves the server;
- about 5 seconds after a copy **snapped** (was put in place by force because it was too far
  from where it should be: a player's copy more than 6 m away, a vehicle's more than 10 m), at
  most once a minute;
- when you ask from the server's console: `flightrecord <player>` for one player's game, or
  `flightrecord` for every game.

The file goes into the same folder as the game's `framework.log` (the game build's folder, under
`framework\home\`), named `flight-recorder-<time>-<reason>.csv`, where the time is in seconds
since 1970 and the reason is `end`, `snap` or `asked`. The newest 10 are kept. `framework.log`
has a line for each:

```text
flight recorder written (asked): ...\framework\home\flight-recorder-1797500000-asked.csv (3 copies, 1840 samples)
```

The columns:

| Column | What it is |
| --- | --- |
| `seconds` | When, in seconds before the file was written: 0 is the moment of writing, the oldest about -90 |
| `track` | `player` for another player's copy, `vehicle` for a vehicle copy |
| `id` | The player's id, or the vehicle's server id |
| `wanted_x`, `wanted_y`, `wanted_z` | Where the session wanted the copy, in metres |
| `wanted_heading` | The heading there, in degrees |
| `actual_x`, `actual_y`, `actual_z` | Where the game had the copy (empty when it was not read: a player driving or riding) |
| `gap` | The distance between the two, in metres (empty with them) |
| `told` | What the copy was told: `walk`, `stand`, `put`, `aim`, `act`, `drive its car`, `sit in a shared vehicle` and the like |
| `snapped` | `1` when the copy was put in place by force at that moment, else `0` |
| `actual_heading` | The way the game had a player's copy facing, in degrees (empty when it was not read) |
| `sample_age_ms` | How old the newest state of that player was, in milliseconds (empty for a vehicle): much more than 100 is their connection |

Sort by `track` and `id` to follow one copy; a growing `gap` before a `snapped` line shows a
copy falling behind its player.

## A test on your own

1. Start the development server, then join it from the launcher (`127.0.0.1:46060`).
2. Start a walking bot near you: `romevi-server bot --walk --at <your x,y,z>` (or let your spawn
   resource put it).
3. Watch it walk its loop in your game. On the server's console, `flightrecord` and then look at
   the newest `flight-recorder-...-asked.csv`: the bot's `gap` should stay small.
4. Get in a car, note its server id from your resource, and start
   `romevi-server bot --vehicle <id>`: the bot comes to the car and gets in.
