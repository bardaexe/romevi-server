---
title: Updating, builds and channels
description: How server builds are numbered, which game builds can join which servers, and how to update.
audience: owners
order: 9
section: Running a server
---

# Updating, builds and channels

## Server builds

The server is published on the portal's **Downloads** page as numbered builds: Build 1,
Build 2, Build 3, and so on. A higher number is newer. Windows and Linux get the same number;
now and then one system's package appears a little after the other's.

New server builds come out on the **dev** channel first, for servers whose license key belongs
to a developer (see [The Dev channel](#the-dev-channel)). A build reaches the **release** channel,
which every other server follows, when the ROME VI team publishes it there, with the same
number. Each build is also a container image (`ghcr.io/bardaexe/romevi-server`) tagged with its
number and its channel, `latest` being the newest Release build: see
[Run it in Docker](docker.md).

## Updating the server

The server updates itself: see [Automatic updates](#automatic-updates). By hand, for a server that runs in
Docker, was built by hand or may not write to its own folder, or for one of build 14 or older:

1. Download the newest server build for your system from **Downloads**.
2. Stop the server (`quit` on the console, or `sudo systemctl stop romevi`).
3. Replace the `romevi-server` program (`romevi-server.exe` on Windows) with the new one.
   On Linux, `chmod +x romevi-server` again.
4. Start the server.

Your `.toml` files, `resources` and `db` stay as they are. No database
reset is needed between builds unless a build's notes say otherwise.

The package also carries new example resources. Copy those over if you want them; nothing
makes you.

In Docker, pull the new image instead: see [Updating the image](docker.md#updating-the-image). On a hosting
panel, see [Pterodactyl](pterodactyl.md#updating) or [AMP](amp.md#updating): the panel installs the server once, and the
server updates itself.

## Automatic updates

Every server installs newer builds of its channel by itself. **It looks for one when it starts, and only
then**: a server that runs gets a newer build after its next restart. When the portal did not answer or a
download failed, it tries again every half hour until it worked once. There is no
setting that turns this off: players' launchers and games update by themselves too, and a server on
an older protocol cannot be joined.

| Key under `[updates]` | What it does | Default |
| --- | --- | --- |
| [`channel`](ref:setting/sv_updatechannel) | Follow `"release"` or `"dev"` builds (`"dev"` needs a developer's license key: see [The Dev channel](#the-dev-channel)) | `"release"` |
| [`restart_when_empty`](ref:setting/sv_autoupdate_restart) | `true`: restart into a new build as soon as nobody plays or joins. `false`: the new build waits for the next start | `true` |

The log tells you each step under the `update` topic:

```text
14:02:11  update    build 41 · channel release · newer builds are installed, and taken up once nobody plays or joins
14:02:12  update    build 42 is out (this is build 41); downloading it
14:02:19  update    build 42 is checked and ready: it takes over as soon as nobody plays or joins, or at the next start
14:02:20  update    build 42 is in place (the files it replaced are in updates/previous); starting it
14:03:24  update    build 42 runs; the update is done
```

The look comes before the server opens, so the new build usually runs before the first player is on. The
start waits at most five seconds for the portal's answer and a minute for the download. When that is not
enough, the server starts on its build and goes on beside it; the new build then takes over as soon as
nobody plays, or at the next start.

**From build 14 or older.** Those builds install nothing unless `automatic = true` is under `[updates]`.
Put a newer build in once by hand, or write that line and restart the server: it downloads the new build and
takes it up at the restart after that. From then on it updates by itself. The line `automatic`, on or off, counts for nothing in newer builds: the log says so in one line,
and you can delete it.

### What happens

1. **Check.** The server asks the portal's Downloads page for the newest server build of its
   channel for its system. On `release` it sends no license key and nothing about your server;
   on `dev` it sends its license key, which the portal needs to know whether the key's owner is
   a developer (see [The Dev channel](#the-dev-channel)). If the portal cannot be reached, it
   says so and tries again every half hour.
2. **Download and verify.** It downloads the package and checks it three times: its signature,
   which only ROME VI can make; the size and SHA-256 the portal lists for it; and every file against
   the package's own list (`manifest.json`). A package that fails a check is thrown away. The checked
   files wait in the `updates` folder beside the program (`updates/staged`).
3. **Try your files.** The new program reads your `.toml` files as its `check` command does, without
   opening anything. If it does not take them, the log says what is wrong, and your server stays on
   its build. Correct the files; the server tries again every half hour while it is empty, and at the next start.
4. **Take over.** At once while the server is still starting. Later, as soon as nobody plays, is joining or may still come back after a lost connection,
   the server stops as `quit` does (resources stop, the license is released), and the program and the
   files that ship with it (the license texts, the starter `.example.toml` files, the package's
   notes) are replaced. The files they replace are kept in `updates/previous`. Then the new build
   starts. The server looks once a minute whether it is empty and never restarts while a player is
   on. A stop and a start of yours do the same at once.
5. **Go back if it does not start.** When the new build ends with an error before it has run for a
   minute, or is not ready within 20 minutes, the files of the build before are put back and it runs again.
   The log says why. That build is not installed again; the next newer one is.
   A portal that does not answer is not held against a build: the server waits for it.

The server never installs a build while it runs, and never touches your `.toml` files, `resources`
or `db`. The rest of the new package (its example resources and assistant skills) waits in
`updates/package`; copy what you want from there.

**A server that is never restarted stays on its build**, and does not hear of newer ones. Restart it now and
then, once a day at a quiet hour for example. A build of a new protocol installs the same way. Players' games follow it by
themselves, and a server on the older protocol cannot be joined by them (see
[Which games can join which servers](#which-games-can-join-which-servers)).

A server that may not write to its own folder (a panel that keeps the program read-only, for example)
says that a newer build is out and leaves it to you.

### The Dev channel

Dev builds are the newest server builds, for developers: every new build comes out on Dev
first, and reaches `release` later, when the ROME VI team publishes it there. They are tested
less. A server follows them only when its license key belongs to an account with the developer
role on the portal:

```toml
[updates]
channel = "dev"
```

```toml
# secrets.toml
[server]
license_key = "romevi_sk_..."
```

With `dev`, the server sends its license key to the portal when it looks for a build (in the
request's header, over https; never in the address, and never to the storage the package is
downloaded from). The portal answers with the Dev builds when the key's owner is a developer.
Otherwise it says the owner is not one, and the server writes this once in its log:

```text
14:02:12  update    sv_updatechannel dev: the owner of this server's license key is not a developer (Dev needs a license key whose owner has the developer role); following release, so this server still gets fixes
```

It then follows `release`, so it keeps getting fixes, and at every start it asks for
Dev again: once the key's owner has the developer role, restart the server and it follows
Dev. A license key the portal does not know (rotated, or from a deleted server) is named in the
log as such, and no build is installed until the key is fixed and the server restarted.

### Going back to the build before

A build that does not start is taken back by itself. If one starts and something else is wrong with it,
stop the server, move the files from `updates/previous` back beside the program and start it. The server
stays on that build until one newer than the one you left is out.

The same folder helps when the power fails in the very moment the server installs a build and the
program is missing afterwards (Windows): move it back from `updates/previous` and start it.

### Running as a service

The server restarts in place. On Linux without a panel the new program takes over the same process, so systemd (see
[Run it as a service on Linux](install.md#run-it-as-a-service-on-linux)) sees no stop. On Windows the
server is two processes of `romevi-server.exe`, and on Linux too with the [panel](panel.md) on or restarts
planned: the first one runs all the time, starts the server and
puts new builds in place, so the console window, script or service that started it sees no stop either.
Closing the first one closes the server.

If the whole program crashes in its first start on Linux, nothing is left that could go back: a service with
`Restart=on-failure` starts it again, and the third start brings the build before back.

[`restart_server`](ref:command/restart_server), typed on the console or run by a resource you
allow it, restarts the server the same way, and what started it sees no stop: with two processes the
first one starts the server again, as after a restart from the [panel](panel.md); with one, the program
runs again by itself. A newer build that waits to be installed is installed by that start. If the program
cannot be started again, the server ends with exit code 1, so a service manager that restarts on failure
brings it back.

The `updates` folder must be writable by the user the server runs as. A server built by hand
(not downloaded from the portal) has no build number: it names the newest build and installs
nothing.

## The configuration is TOML now

A server reads `server.toml`, `permissions.toml` and `secrets.toml`, and no `.cfg` file. A server
folder from before needs its settings written anew, once:

1. Update the program, and run `romevi-server init` in the server's folder. It writes the three files
   and touches nothing else.
2. Move what you changed: settings and the resources to start into `server.toml`, permissions into
   `permissions.toml`, the license key and passwords into `secrets.toml`. The page of each setting in
   the reference shows its key in the file and its name on the console, which has not changed.
3. Run `romevi-server check` until it says the configuration is good, then start the server.

A server older than build 14 that installs this build by itself does not start until its `.toml` files are
there. A relay reads `relay.toml` in the same way: run `romevi-relay init`, and put your secret in it.

What works differently: nothing depends on the order of lines any more, a name the server does not
know stops the start instead of being a variable, `exec` on the console applies a `.toml` file, and
your resources' own settings are under `[variables]`. [server.toml, table by table](server-toml.md)
explains the files.

## Nobody has aim help unless you turn it on

The game's help with aiming (the lock onto a target, the slower stick near one, shots bent onto it) is off
on every server now, and its rows are not in the game's Settings screen there. To have it back as before,
with each player's own choices, write:

```toml
[game]
aim_assist = true
```

You can also give everyone the same help: see [Aim help](server-toml.md#more-about-the-game-systems). Players'
own settings are untouched, and count off your server as before.

## Walls now hide players and stop explosions

Where you or your resources put up boxes that block sight ([`occluder`](ref:command/occluder)),
a player behind one is no longer sent to the games that cannot see them, a hit through one is
logged (`hit_cover = "log"`, the default), and **an explosion no longer hurts a player one shields**.
Without boxes nothing changes. Under `[visibility]`, `hit_cover = "off"` turns the hit and explosion
checks off, and `enabled = false` sends everything in range again. See [Visibility and cover](visibility.md).

## What changed in this build

This build speaks **protocol 42**. Players need ROME VI of protocol 42 to join; those who play with
[ROME VI in their own game runtime](../players/other-launchers.md) get it by themselves. The
configuration is TOML now: **write your `server.toml` before you update**
([The settings](server-toml.md)); a `.cfg` file is not read any more.

A resource's manifest is a `manifest.toml` now. **Resources with only a `manifest.lua` do not start any more**
([what to do](troubleshooting.md#it-still-has-a-manifestlua)).

Every door of a vehicle now opens, shuts and comes off the same for everyone. Resources can now
find the parts of cars and people by name, tune one vehicle's power,
top speed and grip for everyone who drives it, and open garage doors, gates and vault doors for
everyone, slowly or at once. Four things work differently without a change of yours:

- **Dead players come back by themselves** after 8 seconds. A game mode with its own deaths writes
  `enabled = false` under `[death]` (see [`death_system`](ref:setting/death_system)).
- **The server holds every player's ammunition**, by kind of ammunition, and keeps it between
  visits. Rounds from the game's own shops and crates need a resource's yes
  ([Weapons and ammunition](../developers/weapons-and-ammunition.md)).
- **A weapon a resource takes from a player** leaves their weapon wheel too.
- **Prompts on vehicles and people** sit where the resource put them, and turn with them.

New for resources: a person's height, vehicles held in place or invincible, prompts on every object
of a model, a prop in a player's hand and a car on a truck, the same for everyone. The server keeps
flags against players it or a resource doubts, and you can see and clear them
([Anti-cheat](anti-cheat.md)). You can also clear the world of the items the game itself lays out
to take, such as guns, drugs, jewellery and cash, and empty its safes and cash registers
([`world_loot`](ref:setting/world_loot); on, as before, unless you turn it off), and decide for gun
shops ([`gun_shop_loot`](ref:setting/gun_shop_loot)), jewelry stores
([`jewelry_store_loot`](ref:setting/jewelry_store_loot)), other shops
([`shop_loot`](ref:setting/shop_loot)), registers ([`register_loot`](ref:setting/register_loot)) and
safes ([`safe_loot`](ref:setting/safe_loot)) one by one.

Since protocol 38, the build before, resources are written in Pluto, a superset of Lua 5.5
(before: Lua 5.4). The database does not change, and nearly every
resource runs as it is. After the update:

- Read the start log. A line that starts with `warning:` names a script, a line and what is
  doubtful there; the resource runs all the same.
- A resource that stops starting after this update, with `this is not valid Pluto`, most likely uses
  one of Pluto's new keywords as a name. Add `compatible_mode = true` to its manifest and start it
  again. Its author finds every change in [Moving to protocol 38](../developers/migrating.md).
- Numbers with a fraction may show more digits in a resource's texts (`0.30000000000000004` for
  `0.1 + 0.2`). Its author gives them a format.
- On Windows the server needs the Visual C++ runtime ([Install](install.md)).

Protocol 37, an earlier build, lets resources hear every shot a player fires and see what a
player aims at.

Protocol 36, an earlier build, lets resources attach a player to another player, a person, a
vehicle or an object, the same in every player's game.

Protocol 35, an earlier build, lets resources add entries and pages to the game's own pause
menu. You set how fast vehicles use fuel (`vehicle_fuel_use`), and whether the vehicle a player
drives takes less damage (`reduced_vehicle_damage`, off by default): players' own choice for it in
the game's Settings has no effect on your server, and the kill shot and crash cameras never play
there.

Protocol 34, an earlier build, makes a door torn off a car, a burst tyre and a missing window the
same in every player's game, and resources can set and repair them.

Protocol 33, an earlier build, lets resources choose how voices sound (a radio, a phone, a
voice through a wall); until one does, every voice sounds as before. After several failed starts in
a row, the launcher can start the game without anything of the framework drawn over it, so a
player can get back in and say what they see.

Protocol 32, an earlier build, shares the map's broken and looted objects: a display
case a player smashes or a till they empty is broken and empty in every game near it, and a
player who comes later finds it so. The server holds them for
[`map_object_reset_seconds`](server-toml.md#vehicles-and-entities) (30 minutes unless you set
it), then they are whole again. You can also turn off that people who are down are searched
(`body_loot`) and that they leave weapons behind (`weapon_drops`).

Protocol 31, an earlier build, asks players about the web. A server's pages, and its radio
station, reach a site on the web only once the player ticked it for your server: a page that loads a library or a font from the
web misses it until then, so your resources should ship such files themselves (see
[Moving to protocol 31](../developers/migrating.md#sites-on-the-web-need-the-players-yes)). When a
resource changes a car someone is driving (opens a door, turns it, starts or stops its engine), the
car drives on where it is instead of jumping back a little, and resources can turn vehicles and
objects whole and open and shut vehicles' doors. You can also put [relays](relay.md) of your own in
front of your server.

Protocol 30, an earlier build, took five switches away, and what they did is now the same on
every server: the game draws no names over players' heads (`name_plates`; a resource draws its
own), its "Explore Leonida" map entry is always removed (`map_idle_entry`), other players' bodies
always show as their own games drew them, with the clips each body plays (`body_poses`,
`body_pose_clips`), and the story's character wheel is always disabled (`character_wheel`).

Your server also tells each game less about players it cannot see: someone behind a hill, a
building or a box you place is left out of the other player's game until they could come into
view ([Visibility](visibility.md)). A server runs any number of resources now
(before: 64), and `enabled = false` under `[money]` takes the framework's money away for servers whose
resources keep their own.

Protocol 29, an earlier build, made a vehicle's number plate, its dirt and a locked engine the
same in every player's game, and resources can set them (for keys, car washes and their own
plates). What the game keeps locked until its story is played, such as weapons, vehicle parts,
clothes and hairstyles, is open to everyone on your server, with
[a setting for each kind](unlocks.md).

Protocol 28, an earlier build, lets resources dress the peds they make in skins that every
player sees, turn a ped to face a way, and have one go along with a player, on foot and in their
vehicle. They can also make a player invincible or hold them in place, kept by the server.

Protocol 27, an earlier build, has the server keep more of what every game shows: a player's
armour, their character's attribute ranks, who carries whom, spectators, who sits where, the phone
each player holds, emergency vehicles, and the game's own map parts and scenery objects that
resources show or hide. A player's game shows the server's cash and bank as its own money, and
resources can ask for a photo of a player's game, if the player allows it. Resources can hold players while they join (a check, a queue) and refuse them with their
own words; a kick shows the player its reason. There are new switches in `server.toml`: the game's
rentals, trunk loot, personal vehicles, its prompts for player actions, the Wasted screen and a
combat roll (see [Game systems](server-toml.md#game-systems)).

Protocol 26, an earlier build, lets resources run the main world's weather and time when you
allow it: [`resources_set_weather_time = true`](server-toml.md#world). It is off by default, so
the main world keeps the server's clock and `world_weather` until you turn it on.

Protocol 21 adds blips' own names and colours on the map, and players
passing through each other where a resource says so. Protocol 20, the build before, adds the game
systems to what the server tells every game:
the phone, the weapon, emote and character wheels, the stunt jumps, the collectibles' and photo
ops' icons, the police and the rest, each a switch in `server.toml` (see
[Game systems](server-toml.md#game-systems)). Their defaults keep the game as it was, except the
story's character wheel, which is off; and `activities off` (the default) now also takes the
activities' icons off the map. It also adds one order from the server to a player's game: write
the flight recorder (the console's `flightrecord`, see [Testing with bots](testing-with-bots.md)).
A player's game now also tells the server when the player crouches, so the other players see
them crouch; other players act out what they do (their shots, punches, jumps, climbs, reloads,
falls), and a hit looks like a hit.

It also adds players' own characters: the server can make a player a person of their own (a
face, a body, clothes) and keeps it for their account; see [Players' skins](characters.md). (A
character screen that came built in with this version was removed later.)

Other players' cars, aircraft and boats follow their drivers more smoothly: they are pushed
along by the driver's speed and left to their own wheels and suspension instead of being put
in place every frame, and they show their driver's lights, indicators, siren, horn, open doors
and steering.

A routing bucket's weather can also change over a while instead of at once: the players' games
show both weathers, the new one more and more (see
[`weather_change_seconds`](server-toml.md#vehicles-and-entities) and the developer guide's
Routing buckets). Nothing changes until you or a resource asks for it.

Car radios are shared: everyone in a car and around it hears the station its driver tuned, and a
server can have a radio station of its own, a stream on the web (see
[The server's radio station](server-toml.md#the-servers-radio-station)).

Voice now travels as datagrams on the server's UDP port, as players' movement does, so it is
not held up behind a lost packet; and resources can give players voice ranges and channels
([Voice](../developers/voice.md)). The server's own radius is the range of every
player a resource gave none.

Players need a game build of the same protocol: an older game cannot join this server, and a
newer one cannot join an older server. See
[Which games can join which servers](#which-games-can-join-which-servers).

New for testing: a **development server** (`development = true` under `[server]`) that runs on your own PC
without a license key, and **bots** (`romevi-server bot`), headless players that join it. See
[Testing with bots](testing-with-bots.md). A development server never updates itself.

Protocol 19, the build before, sends the server's orders to a player's game (a spawn, a
teleport, damage, the time and weather...) in a compact form of their own instead of as named
messages. Players notice nothing of it.

Your files keep working:

- Resources need no change: their Lua and their manifests work as they are. Their
  authors find the details in [Moving between protocols](../developers/migrating.md).
- No database needs a reset.

What changed for you is on the console. Three console commands have other names:

| Earlier builds | This build |
| --- | --- |
| `hostname <name>` | `sv_hostname <name>` |
| `maxclients <n>` | `sv_maxclients <n>` |
| `voice_radius <m>` | `set voice_radius <m>` |

What follows from that:

- **Permissions.** An ACE for one of the old commands names the new one now:
  `command.hostname` is `command.sv_hostname`, `command.maxclients` is `command.sv_maxclients`,
  and changing the voice radius needs `command.set`. Rename them in `permissions.toml` if you
  gave someone, or a resource, these commands. Admins in `group.admin` need
  their own permission for these in the game: see [The console from elsewhere](rcon.md#with-a-permission).
- **`set hostname` and `set maxclients`** only make variables for resources now, and change
  nothing about the server. Use `sv_hostname` and `sv_maxclients`.
- **Settings read at start only** (the license key, the world's weather and a few others) are refused on the console, with a note to change them in `server.toml` and
  restart. Earlier builds took `set` of one of them as a variable that did nothing.
- **`romevi-server inspect --name`** is gone: the option did nothing, and is now refused. Run
  `romevi-server inspect --server <ip:port>` without it.
- A resource that ran `hostname` or `maxclients` with `Command.Run` needs the new names. Tell
  its author.

## Settings that are gone

| Key (console name) | Now |
| --- | --- |
| `game.stamina` (`stamina`) | Stamina is as in the game. A resource changes it for a player or a bucket: `SetGameSystem('stamina', false)` |
| `game.story_door_locks` (`story_door_locks`) | The doors the story keeps locked are always open, except those a resource locks with the `Door` class |

A line that still sets one, in your files or on the console, counts for nothing: the server starts
as always and says so in the log, once for each line. Delete it when you like.

## This version listens on one UDP port

Servers since protocol 21 speak over one port: everything (players' games, their launchers, voice
and the portal's check) goes over one **UDP** port. Nothing listens on TCP any more. When you
update a server from an earlier version:

1. Update the server program as above. Keep your `.toml` files and the `db` folder: `db` holds the
   server key the portal lists and players' games check.
2. Make sure **UDP** on the server's port is open in the system firewall, the router (port
   forwarding) and your provider's firewall. If you opened TCP and UDP as the guide said
   before, nothing changes; the TCP rule can go.
3. Check your server's page on the portal: it shows whether the portal reached the server.
   **Not reachable** with `no answer on UDP` means the UDP port is not open yet.

Players need nothing but an up-to-date launcher and game build.

## This version has a new scripting API

This version of ROME VI has a new scripting API: the way resources are written changed
completely. Resources written for the old one must be updated by their authors. You cannot
fix them with a setting, and the server does not run them as they are.

Such a resource either does not start, or starts and stops with errors. The console reports
it under the `resource` and `script` topics, with the file and line:

- In its manifest: `manifest.toml:<line>: unknown key '<key>'`, or a key that is no more
  naming what took its place, such as `manifest.toml:2: 'server_scripts' is now 'scripts'`.
- In its scripts: `attempt to call a nil value (global '<name>')`, when it starts or the
  first time a player does something that runs the old code.

`resources` on the console lists every resource that did not start, with its reason.
[Troubleshooting](troubleshooting.md#a-resource-does-not-start) explains each message.

Before you update a server that runs resources you did not write, ask their authors for
versions written for this API. Keep the old server build and its `resources` folder until
they are ready.

## Players' game builds and channels

Players run a **game build** from one of two channels in the launcher:

| Channel | For |
| --- | --- |
| Release | Everyone: the tested build |
| Dev | Developers: accounts with the developer role |

Game builds have versions such as 0.1.32; a higher one is newer, and a build keeps its version
when it goes from Dev to Release.

## Which games can join which servers

A game and a server talk only when both speak the same **protocol**: the version of the
conversation between them. This server build speaks protocol 42, so it needs a game of
protocol 42 as well: protocol 41 games cannot join it, nor can this build's games join a protocol
41 server. A game of another protocol, older or newer, is refused when it joins, and the player
is told the protocol does not match.

In practice:

- Keep your server on the newest build. A new protocol usually arrives in the server and in
  the game builds together.
- When the channels move to a new protocol at different times, players on Release and on Dev
  may for a while be able to join different servers. A server cannot speak two protocols at
  once.
- The launcher's server list does not show a server's version.

## Telling your players

The launcher keeps itself and its game builds up to date, so most players never need to do
anything. If players report they cannot join after an update, check that your server is on
the newest build first.
