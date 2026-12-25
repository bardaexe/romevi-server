---
title: Troubleshooting
description: The server's real error messages, what they mean and what to do.
audience: owners
order: 9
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
server.cfg has no license_key: create a server on the ROME VI portal (Servers > New server) and set its key with `set license_key "romevi_sk_..."`
```

Every server needs a key. Make one on the portal under **Servers**, then add
`set license_key "romevi_sk_..."` to `server.cfg`. See [Install](install.md#3-get-a-license-key).

```text
license_key must be the key from the portal (romevi_sk_...)
```

The value is not a ROME VI license key. Copy it again from the portal, in quotes.

### The portal refuses the key

```text
the portal refused: <the portal's reason> (<code>)
```

The portal does not accept this key: it was rotated, the server was deleted, or the account
is disabled. Open the server on the portal. If you rotated the key, put the new one in
`server.cfg`.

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

### A server.cfg mistake

```text
unsupported directive; see server.cfg.example
```

A line in `server.cfg` (or a file it `exec`s) is not a command the server knows. The error
names the file and line. Check its spelling against [server.cfg](server-cfg.md).

```text
portal_url is no longer a server.cfg setting; see server.cfg.example
```

The line was a setting in older builds. Remove it. See
[Lines that are gone](server-cfg.md#lines-that-are-gone).

```text
hit_rewind_ms must be a whole number, 0 to 1000 milliseconds
population_crowd must be 0 to 1.5
money_hud must be on or off
voice radius must be 1 to 100 metres
```

A value is out of its range. The message says what the setting takes.

```text
one endpoint_add_udp line at most (the server listens on one address)
```

`server.cfg` has two `endpoint_add_udp` lines (or two `endpoint_add_tcp`). Keep one
`endpoint_add_udp` line.

```text
server.cfg: endpoint_add_tcp is now endpoint_add_udp: listening on UDP 0.0.0.0:46060; rename the line, and make sure UDP port 46060 is open
server.cfg: endpoint_add_tcp "0.0.0.0:30120" is ignored; the server listens on UDP 0.0.0.0:46060 (endpoint_add_udp) only
```

Warnings, not errors: the server starts. It listens on one UDP port only, and
`endpoint_add_tcp` is the old name of that line. Rename it to `endpoint_add_udp` (or remove it
when an `endpoint_add_udp` line is there), and open the UDP port. See
[server.cfg explained](server-cfg.md#endpoints).

```text
config include escapes its directory, cycles or exceeds depth 8
```

An `exec` names a file outside server.cfg's folder, two files `exec` each other, or the files
nest more than 8 deep.

### The port is taken

The server cannot listen on its port because another program already does, often a server
you forgot to stop. The message is the system's own:

- Windows: `Only one usage of each socket address (protocol/network address/port) is normally permitted. (os error 10048)`
- Linux: `Address already in use (os error 98)`

Stop the other program, or choose another port in `endpoint_add_udp`.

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

## The server runs, but nobody can join

**It is not in the server list.** Check, in order:

1. The console shows no portal error, and the server is Online on its portal page.
2. **Show in the server list** is on for the server on the portal. An unlisted server has no
   public page and is not in the list.
3. The portal must reach the server from the internet. Your server's page on the portal says
   **Not reachable** and why when it cannot:
   - `no answer on UDP` or `timed out`: open UDP port 46060 (or yours) in the system
     firewall, your router (port forwarding) and your provider's firewall, and listen on every
     address: `endpoint_add_udp "0.0.0.0:46060"` (not `127.0.0.1`). Opening a TCP port does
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

1. `endpoint_add_udp` listens on `0.0.0.0`, not `127.0.0.1`.
2. The UDP port is open in the system firewall, the router (port forwarding) and the
   provider's firewall. A rule for TCP only does not let players in.
3. If only some players cannot connect, their own network may block UDP (some workplaces,
   schools and public networks do). They can try another network.

**No access to the router, and the server is not in the list.** `reach` on the console says
how the server is reached ([Reach](server-cfg.md#reach)):

- `UPnP off` with `sv_upnp on` in server.cfg: the log at start says why, for example
  `UPnP: no router answered (UPnP may be off on it)`. Turn UPnP on in the router's settings, or
  forward the port by hand.
- `outside unknown`: no STUN server answered (the log says `no STUN server answered`). Check
  that the server's PC reaches the internet on UDP, or name other STUN servers with
  `set sv_stun`.
- `(the port changes)`: your router (or your provider's network) shows another port to each
  address, which hole punching cannot pass. Forward the port, or turn on UPnP.
- Listed, but a player's launcher says "Could not reach the server": that player's own network
  may change ports too (some mobile networks do). Forward the port so they can join directly.
- Players on the home network do not see the server under **On this network**: the system
  firewall on the server's PC must let UDP 46070 in (46070 to 46077 when several servers run on
  it), and both PCs must be on the same network (not a guest Wi-Fi that keeps devices apart).
- Friends on a virtual network (Radmin VPN, Hamachi, ZeroTier) do not see the server under
  **On this network**: the server must listen on every address (`endpoint_add_udp
  "0.0.0.0:46060"`), and the firewall must let UDP 46060 and 46070 to 46077 in on the virtual
  network's adapter, which Windows often counts as a public network. Both PCs must be connected
  to the virtual network, and a network that carries no broadcasts (Tailscale) does not show the
  server in the list ([Virtual networks](server-cfg.md#reach)).

**The relay is not linked.** `relays` on the console, and the log, say why:

- `did not prove the secret`: server.cfg's `sv_relay_secret` and relay.cfg's `relay_secret`
  are not the same. Copy the one from relay.cfg into server.cfg, exactly, and restart the
  server.
- `did not answer`: the relay is not running, `sv_relay` names the wrong address or port, or
  the relay machine's firewall (or its provider's) blocks the link port, 46070 by default. Open
  it for UDP.
- `does not carry 1244-byte datagrams`: something between your server and the relay drops
  large datagrams (some VPNs and tunnels do). Run the server without that VPN, or host the
  relay where the path carries full-size packets.
- `speaks another link version`: update the relay and the server to builds of the same time.

**Listed through the relay, but nobody gets in.** The relay's players' port (46060 by default)
is closed: open it for UDP in the relay machine's firewall and its provider's. If relay.cfg sets
`relay_public`, that address must lead to the relay's players' port.

**Players lag through the relay.** The relay adds the way from the player to the relay and from
the relay to your server. `relays` shows the round trip between your server and the relay: put
the relay closer to your server, or between your server and most players. If `relays` shows
many refusals while real players are in, raise relay.cfg's limits (see
[Hosting behind a relay](relay.md#relaycfg)).

**Players wait about a minute on the loading screen at every join.** A player's game keeps its
loading screen up until the server has spawned them, their character is made and the ground
around them is loaded; past a minute it comes down all the same. When it takes the full minute
every time, either no resource spawns the player (`player:Spawn`), or something cannot finish in
their game. Their `framework.log` (in the build's folder, under `framework\home\`) then has a
warning that starts with `join: the loading screen comes down` and names what was still awaited:
the story, the look, the spawn (none was ordered or it could not be placed) or the ground. A
resource that shows its own screen before the spawn holds the spawn (`player:SetSpawnHold`): the
loading screen then comes down for that screen and does not wait.

**Players past a certain number cannot join, and the log says `could not start a stream's
thread`.** The system or the container does not let the server start more threads. The server
uses up to about five threads for each player (one for each of their game's conversations and
their launcher's lease) and a few of its own; a connection costs none until it opens one. Raise
the process limit of the container or the user the server runs as to at least five for each
slot and some room (see [Many players](docker.md#many-players) for Docker, and the Pterodactyl
page's [If it does not start](pterodactyl.md#if-it-does-not-start)).

**Players are refused when they join.** What the player sees tells you why:

| The player sees | Why |
| --- | --- |
| `the server is full` | Every slot is taken: raise `sv_maxclients` (up to 2048). Also shown when one address opens too many connections at once (an IPv6 address counts as its whole /64 network): when players behind the same address (a household, a café, a campus, a mobile network, a proxy) cannot join past about ten of them, and the log says `refused ... connection attempts over the limit per address`, raise [`sv_connections_per_address`](server-cfg.md#connections-from-one-address), three for each player behind that address |
| `This server's identity does not match what the ROME VI portal lists. You were not connected. ...` | The server that answered does not have the server key the portal lists. Right after you moved the server, or lost its `db` folder, the portal lists the new key at its next start: players try again a minute later. If it stays, another machine answers on your address and port |
| `Update the ROME VI launcher to join this server.` | Their launcher is too old to give the game your server's key. They update the launcher |
| `incompatible session protocol` | Their game build and your server speak different protocols. This server build speaks protocol 40: a protocol 39 game cannot join it, and a protocol 40 game cannot join an older server. Update the server to the newest build, and the players their game build in the launcher; see [Updating](updating.md#which-games-can-join-which-servers) |
| `This account is banned from this server.` | You banned them |
| `the sign-in ticket is not valid or has expired` | Their join ticket did not check out. Usually the PC's clock is far off, or they took too long: try again |
| `Keep launcher open to play online.` | They closed the launcher. It must stay open while they play |
| `Your game did not leave the story for free roam. Restart it from the launcher.` | Their game did not reach free roam within 5 minutes of joining, so the server removed it. Restarting the game usually fixes it |
| `invalid player name (1–20 letters, digits, hyphens or underscores)` | The name they play under breaks the rule |
| `that name is not allowed` | The name contains a word blocked by `add_blocked_name` or the built-in list |

## A resource does not start

The console says why, with the file and the line:

```text
resource  error: jobs did not start: server.pluto line 42: attempt to index a nil value (local 'job')
resource  error: shops did not start: it depends on `money`, which did not load: `scripts` names money.pluto, which does not exist in resources/[core]/money
```

`resources` on the console lists every resource with its reason. Some common ones:

| Message | What to do |
| --- | --- |
| `<name> is already running` | Use `ensure` or `restart` instead of `start` |
| ``<name> is not running (`resources` lists what runs)`` | It was never started, or it failed: see `resources` |
| `<other> depends on <name>; stop it first` | Stop the dependant first, or restart the whole category |
| ``<name> depends on `<missing>`, which is not running; start it first`` | Start the dependency first, or list it earlier in `server.cfg` |
| `a script ran too long without returning (100,000 instructions); move long work into Thread.Create and Thread.Wait between steps` | A script does too much work at once. Tell its author |
| `it used more than 16 MiB of memory; keep less in tables` | A script keeps too much. Tell its author |
| `<call> waits, so it runs only in a thread: ...` | A script bug. Tell its author |

Two folders with one name anywhere in `resources` are refused, naming both. Rename one.

### The folder has no manifest

```text
resource  error: spawn did not start: resources/spawn has no manifest.pluto (or manifest.lua); every resource needs one, listing its scripts (scripts { 'server.pluto' })
```

Every resource is a folder with a `manifest.pluto` or a `manifest.lua`, and only those names are
read. A folder without one is not a resource for this server. If you made the resource, add a
`manifest.pluto` (see [Resources](resources.md)). If someone else made it, it was not written for
this server: ask its author for a version that is.

### The folder has two manifests

```text
resource  error: spawn did not start: resources/spawn has both manifest.pluto and manifest.lua: delete one
```

Usually a new version was unpacked over an old one. Delete the old file (`manifest.lua`), and the old
`.lua` scripts that have a `.pluto` file of the same name beside them.

### This is not valid Pluto

```text
resource  error: shops did not start: server.lua line 2: this is not valid Pluto: function arguments expected near '<eof>'. 'new' is a keyword of Pluto: rename it, or put compatible_mode 'on' in the manifest to write this resource as plain Lua
```

The resource was written before ROME VI's scripts became Pluto, and uses one of its new keywords
as a name. Add the line `compatible_mode 'on'` to its manifest and start it again. If the message
names no keyword, the script has a mistake: tell its author.

### An unknown key in the manifest

```text
resource  error: spawn did not start: manifest.pluto:2: unknown key 'game'
resource  error: spawn did not start: manifest.pluto:1: unknown key 'scirpt' (did you mean 'script'?)
```

A manifest takes fourteen keys and no others; the message names the key and its line. A key
that is not one of them is a typing mistake, or comes from a resource written for an older
version of ROME VI, or not for ROME VI at all. You cannot make the server accept it: the resource
must be updated by its author. If it is your own resource, fix the line; the developer guide's
[The manifest](../developers/manifest.md) lists the keys.

### A key that is no more

For a key that this server once read, the message says what to write instead:

```text
manifest.lua:2: 'server_scripts' is now 'scripts'
manifest.lua:1: 'server_script' is now 'script'
manifest.lua:3: 'shared_scripts' is gone: list those scripts first in 'scripts'
```

The other keys that are no more say in the same way what took their place. A resource whose
manifest has one was written for an older version of ROME VI, and its scripts most likely
were too: its author must update it. Renaming the key fixes the manifest, not the scripts.

### attempt to call a nil value

```text
resource  error: shops did not start: server.pluto line 3: attempt to call a nil value (global '<name>')
```

The script calls a function that does not exist on this server. If the resource worked on an
older version of ROME VI, it was written for its old scripting API, and its author must update
it for this one: see [Updating](updating.md#this-version-has-a-new-scripting-api). If it is
your own script, check the name against the reference; names are case-sensitive.

## A resource stops working while the server runs

Errors that happen later (in an event, a command, a page callback) are logged under the
`script` topic with the resource's name:

```text
12:31:07  script    error: shops/Player.OnDied: server.pluto line 88: attempt to compare nil with number
```

A resource written for an older version of ROME VI may start and then fail like this, with
`attempt to call a nil value (global '<name>')` or `attempt to index a nil value`, the first
time a player does something. Its author must update it; see
[Updating](updating.md#this-version-has-a-new-scripting-api).

Raise the log for that topic to see more: `verbosity debug script`, or `verbosity debug
hook` to see every hook the resources handle.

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

## A resource cannot run a command

A resource that runs a server command without being allowed it gets a warning under the
`command` topic. It names the resource and the command line, and ends with the line to add:

```text
refused: it is not allowed command.kick; server.cfg needs `add_ace resource.admin-menu command.kick allow`
```

Add the line it gives you to `permissions.cfg`. See
[Permissions](permissions.md#6-let-a-resource-stop-and-start-other-resources).

## A console command is not found

```text
there is no command hostname; type help for the list
```

Three console commands of earlier builds are gone. Use the names `server.cfg` uses:

| Earlier builds | Now |
| --- | --- |
| `hostname <name>` | `sv_hostname <name>` |
| `maxclients <n>` | `sv_maxclients <n>` |
| `voice_radius <m>` | `set voice_radius <m>` |

A resource that ran one of them with [`Command.Run`](ref:function/Command.Run) needs the new
name, and its permission is the new command's: `add_ace resource.<name> command.sv_hostname
allow`, `command.sv_maxclients`, or `command.set` for `set voice_radius`.

```text
license_key is read from server.cfg when the server starts; change it there and restart
```

That line is read at start only. Change it in `server.cfg` and restart the server.

## Still stuck

- Run `status` and `resources` on the console and keep their output.
- Raise the log with `verbosity debug` and reproduce the problem.
- Ask ROME VI support on the portal (**Support**), with those lines. Remove your license key
  from anything you paste: the server never prints it, but `server.cfg` contains it.
