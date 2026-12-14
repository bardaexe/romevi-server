# ROME VI dedicated server (Rage Online Modding Engine VI)

Dedicated multiplayer server, using protocol **16**. There is one mode, free roam:
players join, up to the server's player limit, and go around the map using the
resources the server owner adds. A server owns its world, characters, balances and
resource databases (in `db/`), separately from players' single-player saves.
It needs a license key from the ROME VI portal to start.

ROME VI accounts and live launcher sessions control online access. Everything
between a game and its server goes over one encrypted QUIC connection on the
server's UDP port: requests, resources and pages on streams, movement and
shared-world updates as datagrams. Games check the server's key, which the
portal lists, before they send anything.

Protocol 17 (QUIC) follows protocol 16, which brought this scripting API; a client and a server talk
only when their protocols match: players need the game client built from the same framework
commit. Resources written for the previous scripting API do not start, or stop with errors, and
must be updated by their authors. No account, character, economy or world database reset is
needed. Complete shared traffic and character model switching remain unfinished.

Resources are Lua 5.4 and run on the server. A resource is a folder with a `manifest.lua` that
lists its scripts (`scripts { 'server.lua' }`); its scripts use the API's classes and groups
(`Player`, `Vehicle`, `Bucket`, `Http`, `Storage`...), hooks on them
(`Player.OnSpawned(function(player) ... end)`), the game's natives in a player's game
(`player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)`), in-game functions for what must run every
frame there, and an HTML page (`ui_page`). The developer guides and the reference are on the
ROME VI portal; the reference is generated from the code into `docs/api`.

- `crates/romevi-server`: dedicated server, authentication and resources.
- `crates/romevi-session`: shared wire format and client connection.
- `crates/romevi-client`, `romevi-game`, `romevi-abi`: the in-game client DLL the game runtime
  loads (`romevi-client.dll`), built from the same crates as the server. See
  [the framework](docs/framework/README.md).
- `crates/romevi-script`: the sandboxed Lua runtime of the server's resources and the classes
  and groups of the scripting API.
- `crates/romevi-script-plugin`, `romevi-script-loader`: the Lua runtime for a player's game
  (`romevi-lua.dll`), which runs resources' in-game functions.
- `crates/romevi-api`: the developer reference (`docs/api`), generated from the code.
- `crates/romevi-nui`: the program that runs resources' pages beside the game (`romevi-nui.exe`).
- `crates/romevi-voice`: proximity voice.
- `resources/`: your Lua 5.4 resources (not tracked by git). Each has a `manifest.lua`; a broken
  one is reported and left out, never stopping the server.
- [Hosting](docs/HOSTING.md): configuration, persistence, modes and deployment.
- [Moderation](docs/moderation.md): authenticated administrator commands.
- [Security](docs/framework/SECURITY.md): what a server can and cannot do to a player's game.
- [Tools](tools/README.md): the skills for AI assistants and the VS Code extension.

Movement is validated strictly. These checks do not establish complete client tamper or native weapon
detection. Full character appearance remains unverified. The client supports
native map open/close; hiding single-player mission blips online is still integration work.
The shared world has no population of its own (it left with protocol 12).

## Build and run

```
cargo build --release --locked
cargo test --release --locked
target/release/romevi-server init --directory .
target/release/romevi-server
```

Put your server's license key in the generated `server.cfg` before starting.
Each server needs one reachable UDP port (`endpoint_add_udp`); nothing listens on TCP. Players sign in with their
portal account through the launcher; there is no shared password. Client and server protocol versions must match.

The current Windows/Linux development server artifacts are attached to
[release v0.1.13](https://github.com/ViceCityModding/Server-Development/releases/tag/v0.1.13).
Deploy binaries and resources without overwriting existing account databases,
world/economy databases or operator configuration.

Native shared traffic and complete character appearance/model switching remain
unfinished on the client. A running server does not imply the complete native gameplay flow is ready.

Licensed GPL-3.0-or-later.
