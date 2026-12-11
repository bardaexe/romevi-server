# Hosting a ROME VI server

Each dedicated server owns a separate world and player database. Co-op and
Roleplay are different modes. Server Lua runs on the host. Only files declared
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
Edit `server.cfg`, then run `romevi-server serve --config server.cfg`.

The example binds loopback until the owner changes `endpoint_add_tcp` and
`endpoint_add_udp`. Open both configured ports on the host and provider firewall.
With `accounts_database` configured, online access requires a ROME VI portal
account and a live launcher session. Shared host/guest passwords are unnecessary.
Players sign in on the portal (its own OAuth 2.0 server); the launcher then asks
the portal for a one-minute join ticket for this server, signed by the portal and
naming this server's sign-in key, and the server checks it against the portal's
published keys (`/api/v1/oauth/jwks`). The server never sees a password or a
token that works on the portal, and a ticket for another server is refused. The
keys are fetched on start and kept in the account database, so the server still
signs players in if it restarts while the portal is down. Players come from
`https://portal.romevi.net` unless `set portal_url` names another portal.
`romevi-server auth-key --accounts profiles.redb` prints the sign-in key (the
launcher also reads it from the server); run it while the service is stopped.

Use `set game_mode "story"` and `sv_maxclients 2` for story co-op.
Any signed-in player can occupy an available Story host seat by default.
Optionally restrict hosting with `set story_host_profiles "account-id,..."`.
Account registration never grants administrator privileges.

One running instance owns one game mode. To use the same public endpoint for
Roleplay instead of Co-op, stop the Co-op service before starting Roleplay on
that endpoint, and disable the old service's automatic startup. Retain the
original account database path. Keep Roleplay's world and resource
databases separate, and retain directory/download settings on the new primary
service so launcher login, browsing and updates remain available.

Only one process may open an account database at a time. When running both modes
later, use different endpoints and account database files; both sign players in
through the portal, and a player's profile id is the same on each.
Do not point two active services at the same redb file.

Use `set game_mode "free-roam"` for Roleplay (maximum eight players in this
build). Roleplay with the framework requires a verified sign-in and selected
server character; unsigned LAN guests cannot create persistent characters.
The spawn point comes from your resources (measured coordinates and a heading
in radians); a missing or invalid spawn keeps native entry blocked. Character selection generates a connection-scoped nonce; the
client acknowledges it after applying the character, spawn and isolation.
Only the matching confirmation enables movement. Reconnect invalidates the old
acknowledgement. Pending characters do not receive periodic job paychecks.
Roleplay enables full player damage, including lethal hits. The server checks
active entry, loaded world, range and report rate, then applies health updates.
Dead players cannot continue reporting player attacks. Story Co-op retains
reduced friendly-fire damage. Native hit detection and health application must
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
ExecStart=/home/romevi/server/romevi-server serve --config server.cfg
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

`portal_url` defaults to `https://portal.romevi.net`; set it only for another
portal (a local one in development).

On start the server opens a lease on the key, renews it every 30 seconds with
its player count, and releases it on Ctrl-C. One key runs one server at a time:
a second server on the same key waits up to 90 seconds (in case the first one
crashed) and then refuses to start; a server whose lease is taken over stops.
While licensed and listed, the server appears in the launcher's server list at
the address it connects from, on `public_game_port`. Player slots are capped by
the owner's plan.

Assets assigned to the server in the portal are downloaded, checked against
their SHA-256 and kept in memory only; `ensure <asset name>` starts one like any
resource. New asset versions load on the next server start. Without a license
key the server runs privately: not listed, no portal assets.

Console commands include `refresh`, `start`, `stop` and `restart`; dependencies
are checked. Database settings are paths to SQLite/redb files, not a MySQL
connection string. The supported Lua subset is standard Lua 5.4. FiveM-specific
syntax, NUI/native calls, ACE permissions and third-party scripts need compatible
host APIs; they are not automatically supported by this executable.

## Persistence and shared world

Back up the accounts database, `framework.sqlite` and `world.sqlite` while the
server is stopped (or use an SQLite-aware backup). The world stores its own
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
Native character appearance/spawn and Story isolation are also unfinished;
the current CND client keeps Roleplay gameplay blocked after character selection.

Jason creation and selection are temporarily disabled online while native model
switching is repaired. Existing Jason profiles, balances and inventories remain
saved. Players can use a separate Lucia slot; this does not convert an existing
character or affect Story Mode.

## Discovery and launcher downloads

Set `directory_endpoint` and `public_game_port` to advertise an account-backed
server. The directory verifies the public game endpoint before listing it and
removes expired registrations. A central account server can enable the embedded
directory with `set master_directory true`. Every server signs players in with
their portal account; characters and each server's economy remain separate.

On the central host, configure both `launcher_files` and `game_files` to enable
read-only release downloads on the game TCP port. The launcher checks signed
`/Launcher/latest.json` and `/GameFile/latest.json` manifests and verifies artifact
hashes. Upload versioned artifacts first and their signed manifests last.
Keep the publishing private key off the host and outside source repositories.
Only release manifests, versioned installers/runtime ZIPs and
`/GameFile/release-notes.txt` are served. Directory listings and arbitrary files
are inaccessible. Edit that UTF-8 text file to update the launcher's public
release notes. Game archives contain runtime files and dependency notices;
each player selects their own local game files in the launcher.
