---
title: Troubleshooting
description: The server's real error messages, what they mean and what to do.
audience: owners
order: 10
section: Running a server
---

# Troubleshooting

The server says what is wrong in plain words, usually with the file and line. Find the
message below. Messages are shown as the server prints them.

## The server does not start

### Windows says MSVCP140.dll or VCRUNTIME140_1.dll was not found

The server needs Microsoft's Visual C++ runtime, and this PC does not have it, or has an old one.
Install the current **Visual C++ Redistributable** for x64 from Microsoft and start the server again. A
PC that runs the game has it already.

### No license key

```text
there is no license key: create a server on the ROME VI portal (Servers > New server) and write its key in secrets.toml, under [server]: license_key = "romevi_sk_..."
```

Every server needs a key. Make one on the portal under **Servers**, then write it in
`secrets.toml`, under `[server]`: `license_key = "romevi_sk_..."`. See [Install](install.md#3-get-a-license-key).

```text
secrets.toml:8:15: license_key must be the key from the portal (romevi_sk_...)
```

The value is not a ROME VI license key. Copy it again from the portal, in quotes.

### The portal refuses the key

```text
the portal refused: <the portal's reason> (<code>)
```

The portal does not accept this key: it was rotated, the server was deleted, or the account
is disabled. Open the server on the portal. If you rotated the key, put the new one in
`secrets.toml`.

```text
the portal is unreachable: <why>
```

The server could not reach `https://portal.romevi.net`: no internet, a firewall blocking
outgoing HTTPS, or a portal outage. The server tries a few times before it gives up. Check
that the machine can open the portal in a browser or with `curl`.

### The license key is in use

```text
this license key is in use. If that was this server's last run and it did not close cleanly, its lease ends within 90 seconds; waiting...
```

One key runs one server at a time. If the last run crashed, wait: the old lease ends within
90 seconds and the server carries on by itself. If another server really runs on this key
(a second machine, an old copy), stop it or give this one its own key.

```text
another server is running on this license key; stopping
```

Another server took the key while this one ran, so this one stopped. Two servers are using
the same key: give each its own.

### A mistake in a .toml file

```text
2 problems in the configuration:
  server.toml:12:1: [visibility] has no key lookahed_ms; did you mean lookahead_ms?
  server.toml:20:9: places.banks takes true or false, not text
```

Each line names the file, the line and the column, and says what is wrong. The server lists every
mistake of every file at once. `romevi-server check` says the same without starting the server.
[server.toml, table by table](server-toml.md) lists every key. The usual ones:

| Message | What to do |
| --- | --- |
| `there is no table [...]`, `[...] has no key ...` | The name is misspelt, or it is a console name. The message says the nearest one |
| `... is a key of [...], not of [...]` | The line is under the wrong `[table]`: move it below the right one |
| `... is the console's name; in server.toml it is ...` | Use the key the message gives |
| `... takes true or false, not text` | A switch is written without quotes: `banks = false` |
| `... takes "on", "log" or "off", in quotes` | One word of a few is written in quotes: `weapons_from_game = "log"` |
| `string values must be quoted`, `text is written in quotes` | Text needs quotes: `name = "My server"` |
| `this key or [table] is already in the file` | A table's line is written once. Put its keys together below it |
| `hit_rewind_ms must be a whole number, 0 to 1000 milliseconds` | The value is out of its range |
| `include is written above the first [table] line` | Move the `include` line to the top of the file |
| `license_key belongs in secrets.toml` | Move the line to `secrets.toml`, under `[server]` there |
| `... would include itself`, `... is outside the server's folder` | A file of `include` is a `.toml` file of the server's folder, and no two include each other |

```text
No server.toml in this folder or next to the program, and a server reads nothing else.
```

The server runs in another folder, or the files are not there yet. `romevi-server init` writes them.

### The port is taken

The server cannot listen on its port because another program already does, often a server
you forgot to stop. The message is the system's own:

- Windows: `Only one usage of each socket address (protocol/network address/port) is normally permitted. (os error 10048)`
- Linux: `Address already in use (os error 98)`

Stop the other program, or choose another port in `listen` under `[network]`.

### The server key cannot be read

```text
reading the server key
```

The server keeps its key in `db/profiles.redb` (see
[Install](install.md#the-server-key)). The database is damaged, or is not the server's. Restore
the `db` folder from a backup; without one, move the file away and start again: the server makes
a new key and new, empty player profiles.

### The account database is already open

Only one process may open `db/profiles.redb` at a time. A second copy of the server in the
same folder, or `romevi-server auth-key` or `profiles` while the server runs, fails to open
it (the database library's message says the database is already open). Stop the other
process. Each server needs its own folder.

### The database cannot be used

`mysql at db.example.com:3306, database romevi, user romevi: ...` ends with what the database said.
`romevi-server check` tries the settings again without starting the server. A wrong password is in
`secrets.toml` under `[database]`; a certificate that is not trusted needs `ca_file`; an address that does
not answer is often a firewall, or a database that listens on its own PC only. See
[Databases and backups](databases-and-backups.md#use-mysql-mariadb-or-postgresql).

### The log says a backup was not restored

The server started with the data it had, and the line says why: often the database did not answer, or
the backup is from another kind of database. Put that right, then run `backup restore <name>` and restart
again. See [Restore one](databases-and-backups.md#restore-one).

## The server runs, but nobody can join

**It is not in the server list.** Check, in order:

1. The console shows no portal error, and the server is Online on its portal page.
2. **Show in the server list** is on for the server on the portal. An unlisted server has no
   public page and is not in the list.
3. The portal must reach the server from the internet. Your server's page on the portal says
   **Not reachable** and why when it cannot:
   - `no answer on UDP` or `timed out`: open UDP port 46060 (or yours) in the system
     firewall, your router (port forwarding) and your provider's firewall, and listen on every
     address: `listen = "0.0.0.0:46060"` under `[network]` (not `127.0.0.1`). Opening a TCP port does
     not help: the server listens on UDP only.
   - `identity mismatch`: what answers on that port shows another server key than the one your
     server reported. Usually another server answers there (an old copy, another machine the
     router forwards to). Stop it, or fix the port forwarding.
   - `closed without answering`: something on that port took the connection and closed it.
     Check that it is your server, and that it started without errors.
   - `private address`: the server reached the portal from a private network address (a LAN,
     a VPN, or carrier-grade NAT, `100.64.x.x`). Players cannot reach such an address; host on
     a connection with a public address.
   - `not a ROME VI server`: another program answers on that port.

   A VPN on the server's PC usually blocks incoming players: turn it off, or forward the port
   through the VPN. The portal checks again about once a minute. To play on your own server
   meanwhile, use **On this PC** in the launcher's server list.

**Players see it but cannot connect.** They see "Could not reach the server at … It may be
off, or its UDP port is not open to the internet. Some networks block UDP."

1. `listen` under `[network]` is on `0.0.0.0`, not `127.0.0.1`.
2. The UDP port is open in the system firewall, the router (port forwarding) and the
   provider's firewall. A rule for TCP only does not let players in.
3. If only some players cannot connect, their own network may block UDP (some workplaces,
   schools and public networks do). They can try another network.

**No access to the router, and the server is not in the list.** `reach` on the console says
how the server is reached ([Reach](server-toml.md#reach)):

- `UPnP off` with `upnp = true` in `server.toml`: the log at start says why, for example
  `UPnP: no router answered (UPnP may be off on it)`. Turn UPnP on in the router's settings, or
  forward the port by hand.
- `outside unknown`: no STUN server answered (the log says `no STUN server answered`). Check
  that the server's PC reaches the internet on UDP, or name other STUN servers with
  `stun` under `[network]`.
- `(the port changes)`: your router (or your provider's network) shows another port to each
  address, which hole punching cannot pass. Forward the port, or turn on UPnP.
- `UPnP port 46060 (behind the provider's shared address)`: the router forwards the port, but your
  provider shares its public address among customers, so nobody reaches it from the internet.
  Use [your own relay](relay.md) or a virtual network
  ([When no port can be opened](server-toml.md#reach)).
- Listed, but a player's launcher says "Could not reach the server": that player's own network
  may change ports too (some mobile networks do). Forward the port so they can join directly.
- Players on the home network do not see the server under **On this network**: the system
  firewall on the server's PC must let UDP 46070 in (46070 to 46077 when several servers run on
  it), and both PCs must be on the same network (not a guest Wi-Fi that keeps devices apart).
- Friends on a virtual network (Radmin VPN, Hamachi, ZeroTier) do not see the server under
  **On this network**: the server must listen on every address (`listen = "0.0.0.0:46060"`
  under `[network]`), and the firewall must let UDP 46060 and 46070 to 46077 in on the virtual
  network's adapter, which Windows often counts as a public network. Both PCs must be connected
  to the virtual network, and a network that carries no broadcasts (Tailscale) does not show the
  server in the list ([Virtual networks](server-toml.md#reach)). They can always join with
  [Direct connect](../players/joining.md#direct-connect), at your PC's address in the virtual network,
  which needs UDP 46060 only.

**The relay is not linked.** `relays` on the console, and the log, say why:

- `did not prove the secret`: `relay_secret` in the server's `secrets.toml` and `secret` in the
  relay's `relay.toml` are not the same. Copy the relay's into `secrets.toml`, exactly, and restart the
  server.
- `did not answer`: the relay is not running, `sv_relay` names the wrong address or port, or
  the relay machine's firewall (or its provider's) blocks the link port, 46070 by default. Open
  it for UDP.
- `does not carry 1244-byte datagrams`: something between your server and the relay drops
  large datagrams (some VPNs and tunnels do). Run the server without that VPN, or host the
  relay where the path carries full-size packets.
- `speaks another link version`: update the relay and the server to builds of the same time.

**Listed through the relay, but nobody gets in.** The relay's players' port (46060 by default)
is closed: open it for UDP in the relay machine's firewall and its provider's. If relay.toml sets
`relay_public`, that address must lead to the relay's players' port.

**Players lag through the relay.** The relay adds the way from the player to the relay and from
the relay to your server. `relays` shows the round trip between your server and the relay: put
the relay closer to your server, or between your server and most players. If `relays` shows
many refusals while real players are in, raise relay.toml's limits (see
[Hosting behind a relay](relay.md#relaytoml)).

**Players wait on the loading screen at every join.** A player's game keeps its loading screen up
until the server has spawned them, their character is made and the ground around them is loaded; past
a minute it comes down all the same. When only the spawn is missing, 20 seconds after everything else
was ready, it stops waiting for it: then most likely no resource spawns the player (`player:Spawn`).
The server's log says so at start when no script of any started resource spawns players (`no started
resource spawns players`), and once when a player has been on for 30 seconds and nothing spawned
them (`joined 30 seconds ago and no resource has spawned them`). Start `spawnmanager`
([The resource that spawns players](resources.md#the-resource-that-spawns-players)). When it takes the full minute, something cannot finish in their game.
Their `framework.log` (in the build's folder, under `framework\home\`) then has a
warning that starts with `join: the loading screen comes down` and names what was still awaited:
the story, the look, the spawn (none was ordered or it could not be placed) or the ground. A
resource that shows its own screen before the spawn holds the spawn (`player:SetSpawnHold`): the
loading screen then comes down once that screen has the player's keyboard or mouse, or shows a camera
of its own (15 seconds later at the latest), and does not wait for the spawn. The line in
`framework.log` ends with what ended it (`ended by ...`).

**Players past a certain number cannot join, and the log says `could not start a stream's
thread`.** The system or the container does not let the server start more threads. The server
uses two threads for each player who plays and up to five while their game downloads or is
recorded (one for each of their game's conversations and their launcher's lease) and a few of its own; a connection costs none until it opens one. Raise
the process limit of the container or the user the server runs as to at least five for each
slot and some room (see [Many players](docker.md#many-players) for Docker, and the Pterodactyl
page's [If it does not start](pterodactyl.md#if-it-does-not-start)); an AMP
[container](amp.md#in-a-container) may have such a limit too.

**Players are refused when they join.** What the player sees tells you why:

| The player sees | Why |
| --- | --- |
| `the server is full` | Every slot is taken: raise `server.max_players` (up to 2048). Also shown when one address opens too many connections at once (an IPv6 address counts as its whole /64 network): when players behind the same address (a household, a café, a campus, a mobile network, a proxy) cannot join past about ten of them, and the log says `refused ... connection attempts over the limit per address`, raise [`players.connections_per_address`](server-toml.md#connections-from-one-address), three for each player behind that address. Behind a proxy that forwards players from its own addresses, list those in [`players.shared_addresses`](server-toml.md#behind-a-proxy-or-ddos-protection) |
| `This server's identity does not match what the ROME VI portal lists. You were not connected. ...` | The server that answered does not have the server key the portal lists. Right after you moved the server, or lost its `db` folder, the portal lists the new key at its next start: players try again a minute later. If it stays, another machine answers on your address and port |
| `Update the ROME VI launcher to join this server.` | Their launcher is too old to give the game your server's key. They update the launcher |
| `incompatible session protocol` | Their game build and your server speak different protocols. This server build speaks protocol 42: a protocol 41 game cannot join it, and a protocol 42 game cannot join an older server. Update the server to the newest build, and the players their game build in the launcher; see [Updating](updating.md#which-games-can-join-which-servers) |
| `This account is banned from this server.` | You banned them |
| `the sign-in ticket is not valid or has expired` | Their join ticket did not check out. Usually the PC's clock is far off, or they took too long: try again |
| `This server could not reach the ROME VI portal to learn who you are. Try again in a moment.` | Your server asks the portal for each player's names when they sign in, and got no answer, for a player who was never on your server. Players it knows still come in. Check that the machine reaches `https://portal.romevi.net` |
| `Keep launcher open to play online.` | They closed the launcher. It must stay open while they play |
| `Your game did not leave the story for free roam. Restart it from the launcher.` | Their game did not reach free roam within 5 minutes of joining, so the server removed it. Restarting the game usually fixes it |
| `invalid player name (1–20 letters, digits, hyphens or underscores)` | The name they play under breaks the rule |
| `that name is not allowed` | The name contains a word of `blocked_names` or the built-in list |

## A resource does not start

The console says why, with the file and the line:

```text
resource  error: jobs did not start: server.lua line 42: attempt to index a nil value (local 'job')
resource  error: shops did not start: it depends on `money`, which did not load: `scripts` names money.lua, which does not exist in resources/[core]/money
```

`resources` on the console lists every resource with its reason. Some common ones:

| Message | What to do |
| --- | --- |
| `<name> is already running` | Use `ensure` or `restart` instead of `start` |
| ``<name> is not running (`resources` lists what runs)`` | It was never started, or it failed: see `resources` |
| `<other> depends on <name>; stop it first` | Stop the dependant first, or restart the whole category |
| ``<name> depends on `<missing>`, which is not running; start it first`` | Start the dependency first, or list it earlier in `server.toml` |
| `a script ran too long without returning (100,000 instructions); move long work into Thread.Create and Thread.Wait between steps` | A script does too much work at once. Tell its author |
| `it used more than 16 MiB of memory; keep less in tables` | A script keeps too much. Tell its author |
| `<call> waits, so it runs only in a thread: ...` | A script bug. Tell its author |

Two folders with one name anywhere in `resources` are refused, naming both. Rename one.

### The folder has no manifest

```text
resource  error: shops did not start: resources/shops has no manifest.toml; every resource needs one, listing its scripts (scripts = ["server.lua"])
```

Every resource is a folder with a `manifest.toml`. A folder without one is not a resource for this server. If you made the resource, add a
`manifest.toml` (see [Resources](resources.md)). If someone else made it, it was not written for
this server: ask its author for a version that is.

### The file ends in .pluto

```text
resource  error: shops did not start: resources/shops has a manifest.pluto, which is not read: write it as manifest.toml (scripts = ["server.lua"])
```

The manifest is `manifest.toml`, and scripts and maps are `.lua` files. Rename each script or map the console
names, and change its name in `scripts` or `maps`. When a `.lua` file of the same name is there too, that one is used, and the console warns of the
other: delete it.

### This is not valid Pluto

```text
resource  error: shops did not start: server.lua line 2: this is not valid Pluto: function arguments expected near '<eof>'. 'new' is a keyword of Pluto: rename it, or put compatible_mode = true in the manifest to write this resource as plain Lua
```

The resource was written before ROME VI's scripts became Pluto, and uses one of its new keywords
as a name. Add the line `compatible_mode = true` to its manifest and start it again. If the message
names no keyword, the script has a mistake: tell its author.

### It still has a manifest.lua

```text
resource  error: shops did not start: resources/shops has a manifest.lua, which is not read: write it as manifest.toml (scripts = ["server.lua"]); see https://docs.romevi.net/developers/migrating#the-manifest-is-toml
```

The resource was written for an older version. Take a newer version of it from its author. If it is your own, write
a `manifest.toml` in its folder with the same keys ([The manifest is TOML](../developers/migrating.md#the-manifest-is-toml)
shows both forms side by side), and delete `manifest.lua`.

### An unknown key in the manifest

```text
resource  error: spawn did not start: manifest.toml:2: unknown key 'game'
resource  error: spawn did not start: manifest.toml:1: unknown key 'scirpts' (did you mean 'scripts'?)
```

A manifest takes sixteen keys and no others; the message names the key and its line. A key
that is not one of them is a typing mistake, or comes from a resource written for an older
version of ROME VI, or not for ROME VI at all. You cannot make the server accept it: the resource
must be updated by its author. If it is your own resource, fix the line; the developer guide's
[The manifest](../developers/manifest.md) lists the keys.

### A key that is no more

For a key that this server once read, the message says what to write instead:

```text
manifest.toml:2: 'server_scripts' is now 'scripts'
manifest.toml:3: 'shared_scripts' is gone: list those scripts first in 'scripts'
```

The other keys that are no more say in the same way what took their place. A resource whose
manifest has one was written for an older version of ROME VI, and its scripts most likely
were too: its author must update it. Renaming the key fixes the manifest, not the scripts.

### attempt to call a nil value

```text
resource  error: shops did not start: server.lua line 3: attempt to call a nil value (global '<name>')
```

The script calls a function that does not exist on this server. If the resource worked on an
older version of ROME VI, it was written for its old scripting API, and its author must update
it for this one: see [Updating](updating.md#this-version-has-a-new-scripting-api). If it is
your own script, check the name against the reference; names are case-sensitive.

## A resource stops working while the server runs

Errors that happen later (in an event, a command, a page callback) are logged under the
`script` topic with the resource's name:

```text
12:31:07  script    error: shops/Player.OnDied: server.lua line 88: attempt to compare nil with number
```

A resource written for an older version of ROME VI may start and then fail like this, with
`attempt to call a nil value (global '<name>')` or `attempt to index a nil value`, the first
time a player does something. Its author must update it; see
[Updating](updating.md#this-version-has-a-new-scripting-api).

Raise the log for that topic to see more: `verbosity debug script`, or `verbosity debug
hook` to see every hook the resources handle.

## The console says the disk is slow

`the disk is slow: saving world.sqlite has taken 3 seconds so far` means another program (a
download, a virus scan, a backup) keeps the disk busy. Nobody on the server is held up, and what
waits is saved as soon as the disk answers; the console says when. Don't end the server's process
meanwhile: what is not saved yet would be lost. Stop it with `quit`, which waits for the saves. If it
happens often, move the server to a faster disk.

## A player is missing from another player's game

With boxes that block sight up (`occluder`, or a resource's), the server leaves a player out of
the games that cannot see them. If someone should be seen and is not, ask the console why:

```text
romevi › visibility why 3 7
  player 7 is not shown to player 3: hidden
```

`hidden` means a box stands between them from everywhere the server tried: check the box with
`visibility` and your `occluder` lines (a box that sticks out past a corner or covers a door
hides too much). `never shown` means a resource said so (`SetShownTo`). "Not judged" means they
are out of range or in another routing bucket. `set visibility off` sends everything in range
again while you look.

## A player's game fell behind

Everything the server sends a player on its own (orders, what resources send, what other
players look like) waits in a queue until the player's game takes it. When a game takes much
less than the server has for it, for example on a very slow line or while a resource sends that
player a flood of messages, the queue fills up. The server then stops filling it and starts that
part of the connection again, and the log says so:

```text
21:04:12  player    warning: player 7's game fell too far behind in reading its push stream (16384 messages, 912 KiB waiting); the stream was ended
```

The player stays on the server: their game opens it again within a second and is sent anew
what the server keeps for them. If you see this often for one resource's players, look at what
that resource sends.

## A resource cannot run a command

A resource that runs a server command without being allowed it gets a warning under the
`command` topic. It names the resource and the command line, and ends with what to add:

```text
refused: it is not allowed command.kick; add "command.kick" to allow under [permissions.resource.admin-menu] in permissions.toml
```

Write that in `permissions.toml`. See
[Permissions](permissions.md#7-let-a-resource-stop-and-start-other-resources).

## A console command is not found

```text
there is no command hostname; type help for the list
```

Three console commands of earlier builds are gone. Use these names:

| Earlier builds | Now |
| --- | --- |
| `hostname <name>` | `sv_hostname <name>` |
| `maxclients <n>` | `sv_maxclients <n>` |
| `voice_radius <m>` | `set voice_radius <m>` |

A resource that ran one of them with [`Command.Run`](ref:function/Command.Run) needs the new
name, and its permission is the new command's: `command.sv_hostname`, `command.sv_maxclients`, or
`command.set` for `set voice_radius`.

```text
license_key is read when the server starts; change license_key under [server] in secrets.toml and restart
```

That setting is read at start only. Change it in the file it names and restart the server.

## Still stuck

- Run `status` and `resources` on the console and keep their output.
- Raise the log with `verbosity debug` and reproduce the problem.
- Ask ROME VI support on the portal (**Support**), with those lines. Remove your license key
  from anything you paste, and never send `secrets.toml`. `server.toml` holds no secret.
