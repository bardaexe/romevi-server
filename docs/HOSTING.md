# Hosting a ROME VI server

ROME VI is a multiplayer mod with one mode, free roam: players join a server,
up to its player limit, and go around the map using the resources the server
owner adds. Each server owns a separate world and player database. Server Lua
runs on the host. Only files declared
as client/shared scripts or client assets are downloaded by joining players;
server scripts and databases are excluded. Client cache entries are checked
against server-provided content hashes.

## Start a host

Download the server for your system (Windows or Linux) from the Downloads page of the
ROME VI portal (https://portal.romevi.net/downloads) and unpack it. On Linux, run
`chmod +x romevi-server`. New versions appear there; to update, stop the server, replace
the `romevi-server` program with the new one and start it again (your `server.cfg`,
resources and databases stay as they are).
Run `romevi-server init --directory .` (Windows: `./romevi-server.exe init`).
Existing `server.cfg` and `permissions.cfg` files are preserved.
Create a server on the portal (Servers > New server) and put its license key in
`server.cfg` (`set license_key "romevi_sk_..."`): a server does not start without
one. Then start `romevi-server` (Windows: open `romevi-server.exe`). It reads
`server.cfg` from the folder it runs in, or else from next to the program;
`--config <file>` names another.

The example binds loopback until the owner changes `endpoint_add_tcp` and
`endpoint_add_udp`. Open both configured ports on the host and provider firewall.
Online access always requires a ROME VI portal account and a live launcher
session. No shared password is needed.
Players sign in on the portal (its own OAuth 2.0 server); the launcher then asks
the portal for a one-minute join ticket for this server, signed by the portal and
naming this server's sign-in key, and the server checks it against the portal's
published keys (`/api/v1/oauth/jwks`). The server never sees a password or a
token that works on the portal, and a ticket for another server is refused. The
keys are fetched on start and kept in the account database, so the server still
signs players in if it restarts while the portal is down. Players come from
`https://portal.romevi.net`.
`romevi-server auth-key` prints the sign-in key (the
launcher also reads it from the server); run it while the service is stopped.

Account registration never grants administrator privileges.

Only one process may open an account database at a time. To run more than one
server, give each its own folder (its own `server.cfg`, `resources` and `db`) and
endpoint; each signs players
in through the portal, and a player's profile id is the same on each.

`sv_maxclients` sets the player limit (2 to 8 in this build; the license's plan
may allow fewer).

## What the server does and what resources do

The server has no gamemode or framework built in: chat, characters, jobs, money and
spawn points are all resources. It gives them these:

- **Spawning.** Players are hidden until a resource spawns them:
  `SpawnPlayer(source, x, y, z, heading)` (heading in radians). The player's game
  gets `romevi:spawn` with `{ x, y, z, heading }` and a one-time token, puts the
  player there, and answers `TriggerServerEvent("romevi:spawned", token)`. Only
  then are they shown, and resources on both sides get `romevi:playerSpawned`. A
  wrong, old or reused token is refused; reconnecting needs a new spawn.
  `DespawnPlayer(source)` hides the player again.
- **Admins.** The server's owner (the portal account holding the license) is always
  an admin; `permissions.cfg` adds others with
  `add_principal identifier.account:<portal account id> group.admin`.
  `IsPlayerAdmin(source)` tells resources. Commands registered as restricted
  (`RegisterCommand(name, handler, true)`) and `/kick`, `/ban`, `/unban` need an admin.
- **Commands.** A client resource sends one with `ExecuteCommand("/name args")`;
  the answer to a refused or moderation command arrives as `romevi:commandReply`.
- **Teleports.** `SetEntityCoords(source, x, y, z)` moves a player; their game gets
  `romevi:teleport` with `[x, y, z]`.

Event names starting `romevi:` belong to the server.

Player damage is applied in full, including lethal hits. The server checks
active entry, loaded world, range and report rate, then applies health updates.
Dead players cannot continue reporting player attacks. Native hit detection and health application must
also be enabled and verified in the client before this is playable in-game.

## On a Linux machine (systemd)

Run the server as its own user from its folder (here `/home/romevi/server`), and
let systemd start it at boot and restart it after a crash. Save as
`/etc/systemd/system/romevi.service`:

```ini
[Unit]
Description=ROME VI server
After=network-online.target
Wants=network-online.target

[Service]
User=romevi
WorkingDirectory=/home/romevi/server
ExecStart=/home/romevi/server/romevi-server
Restart=on-failure
RestartSec=5
# Ctrl-C equivalent: the server releases its license lease on SIGINT.
KillSignal=SIGINT
TimeoutStopSec=20

[Install]
WantedBy=multi-user.target
```

Then `sudo systemctl daemon-reload && sudo systemctl enable --now romevi`;
`journalctl -u romevi -f` follows the console. Stop the service before
`auth-key` or a backup: only one process may open the account database.

Releases: each push to `main` that changes the server builds the Windows and Linux packages
and publishes each on the portal under the next server version (`server-v*` tags;
`.github/workflows/release.yml`). Each platform publishes on its own, on the same count, so a
version can have one or both; **Run workflow** on GitHub can build just one. It needs the
repository secret `PORTAL_RELEASE_TOKEN`. The game client (the runtime, with this repository's
in-game framework) is released from romevi-client-artifacts.

## Resources and configuration

`ensure resource_name` or `start resource_name` selects resources. Each resource
folder has a `manifest.lua` naming its scripts, files and dependencies; the
server reads those and ignores any other lines (such as `fx_version` or
`author`). Dependencies start first, exactly once.

Resources never stop the server. A resource that cannot load (missing folder or
file, broken manifest, a dependency that failed, the 8 MiB download limit) or
whose script fails on start is reported on the console and left out; the others
start normally, and players are never sent a resource that is not running.
`refresh` loads the list again the same way.

`exec file.cfg` includes another file under the configuration directory; cycles,
escaping includes and unknown directives fail startup with a file and line
number. CLI options override settings. server.cfg is the only start list; a
server with no `ensure` lines starts without resources. The `resources/` folder
is yours and is not tracked by git.

## License key and the server list

Create a server in the ROME VI portal to get its license key (shown once),
then add to server.cfg:

```cfg
set license_key "romevi_sk_..."
```

On start the server opens a lease on the key, renews it every 30 seconds with
its player count, and releases it on Ctrl-C. One key runs one server at a time:
a second server on the same key waits up to 90 seconds (in case the first one
crashed) and then refuses to start; a server whose lease is taken over stops.
While licensed and listed, the server appears in the launcher's server list at
the address it connects from, on the `endpoint_add_tcp` port. Player slots are capped by
the owner's plan.

Assets assigned to the server in the portal are downloaded, checked against
their SHA-256 and kept in memory only; `ensure <asset name>` starts one like any
resource. New asset versions load on the next server start.

## The server's page

Players click a server in the list to open its page. Everything on it comes from
server.cfg and is sent to the portal when the server starts; all of it is
optional:

```cfg
sv_hostname "Leonida Free Roam"           # the name in the list (else the portal's name)
set sv_description "Cruise Leonida with friends."
set sv_tags "freeroam, racing"            # up to 8
set sv_region "DE"                        # the country, see below
set sv_icon "page/icon.png"               # square: the server's logo, beside the name in the list
set sv_banner "page/banner.jpg"           # 3:1, across the top of the page
sets Discord "https://discord.gg/..."     # extra details: up to 12 label/value pairs
sets Rules "No griefing"
```

The region is the server's country, as its ISO 3166-1 two-letter code (`US`,
`DE`, `BR`, `JP`, …; `XK` for Kosovo), in any case. The page shows the country's
name with its flag.

Pictures are PNG, JPEG, WebP or GIF files of at most 4 MB in the server's folder.
The portal crops each from its centre and draws it again at a fixed size (icon
192×192, banner 1200×400), so any size
works and nothing else of the file is kept. A picture is sent only when its file
changed; one removed from server.cfg leaves the page on the next start. Text is
shown as plain text: no HTML or formatting, and characters that hide or reverse
text are refused. An `https://` value in `sets` shows as a link.

Players count, the 24-hour peak and which server each player is on (for their
friends) come from the license heartbeat; nothing else needs setting.

Console commands include `refresh`, `start`, `stop` and `restart`; dependencies
are checked. Resources store data in `db/framework.sqlite` (SQLite), not a MySQL
server. The supported Lua subset is standard Lua 5.4. FiveM-specific
syntax, NUI/native calls, ACE permissions and third-party scripts need compatible
host APIs; they are not automatically supported by this executable.

## Persistence and shared world

Every database lives in the `db` folder beside `server.cfg`, under fixed names:

| File | Belongs to | Holds |
|---|---|---|
| `db/profiles.redb` | the server | player profiles, sign-in keys, bans |
| `db/world.sqlite` | the server | the shared world: clock, weather, entities |
| `db/framework.sqlite` | your resources | what Lua resources save (KVP, characters, money) |

Back up the `db` folder while the server is stopped (or use an SQLite-aware
backup). The world stores its own
identity, clock/weather configuration, entity IDs and last persisted poses.
Entity ownership generations advance on handover and restart; late or replayed
reports from previous owners cannot update the new owner's entity.

`--world-population population.json` (or `set world_population`) accepts a JSON
array of measured spawn records: `key`, `kind`, `model`, `pose` (`position`,
`heading` in radians, `velocity`) and `task`. Allowed kinds are `pedestrian`,
`vehicle` and `police`; vehicles use `parked`, `drive` or `hold`, pedestrians use
`wander` or `hold`. A stable key preserves a parked vehicle's saved location.
Driving vehicles require a nonzero, verified pedestrian `driver_model` hash.
The vehicle and driver share one identity, pose stream and ownership generation;
parked vehicles and pedestrians omit that field. Changing the driver under an
existing spawn key is rejected.
Changed model/kind/task under the same key fails startup. Unknown or invalid
model hashes must not be enabled without testing the title adapter.

`endpoint_add_udp` enables authenticated, sequenced movement and world-state
datagrams on the specified UDP port. The client negotiates this lane over TCP;
its session credential authenticates packets and its TCP peer IP pins the source.
Reconnect rotates the credential. Individual packets stay under 1200 bytes;
larger snapshots are bounded fragments, and incomplete/old frames are discarded.
Sending backs off with delay/loss, and a three-second outage restores the reliable
fallback. Login, resources, character saves, wounds and economy remain on TCP.
This authenticates datagrams; it does not add transport encryption to the legacy
TCP gameplay connection.

The native population simulation adapter and measured population catalog remain
integration work. A successful dedicated server build is not proof of working
in-game traffic. Weather hash zero explicitly means unconfigured native weather.
Native character appearance/spawn and hiding the single-player missions online
are also unfinished.

What a character looks like is a ped model your resources choose; no ped (Jason,
Lucia or any other) is special to the server. Native model switching is still
being repaired.

## Discovery and launcher downloads

Set `directory_endpoint` to advertise an account-backed
server. The directory verifies the public game endpoint before listing it and
removes expired registrations. A central account server can enable the embedded
directory with `--master-directory`. Every server signs players in with
their portal account; characters and each server's economy remain separate.

On the central host, pass both `--launcher-files` and `--game-files` to enable
read-only release downloads on the game TCP port. The launcher checks signed
`/Launcher/latest.json` and `/GameFile/latest.json` manifests and verifies artifact
hashes. Upload versioned artifacts first and their signed manifests last.
Keep the publishing private key off the host and outside source repositories.
Only release manifests, versioned installers/runtime ZIPs and
`/GameFile/release-notes.txt` are served. Directory listings and arbitrary files
are inaccessible. Edit that UTF-8 text file to update the launcher's public
release notes. Game archives contain runtime files and dependency notices;
each player selects their own local game files in the launcher.
