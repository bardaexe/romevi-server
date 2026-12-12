# ROME VI dedicated server (Rage Online Modding Engine VI)

Dedicated multiplayer server, using protocol **11**. There is one mode, free roam:
players join, up to the server's player limit, and go around the map using the
resources the server owner adds. A server owns its world, characters, balances and
resource databases (in `db/`), separately from players' single-player saves.
It needs a license key from the ROME VI portal to start.

ROME VI accounts and live launcher sessions control online access. Movement and
shared-world updates use authenticated UDP; reliable control, resources and
economy operations use TCP. The host can also serve the server directory and
signed launcher/runtime downloads on its game TCP endpoint.

Protocol 11 adds resources' pages (NUI) and needs a game client built from the same framework commit or newer; a protocol-10 client is refused at JOIN, and the launcher itself needs no update. Character entry requires native application and server confirmation. No account,
character, economy or world database reset is needed. Complete shared traffic
and character model switching remain unfinished.

- `crates/romevi-server`: dedicated server, authentication and resources.
- `crates/romevi-session`: shared wire format and client connection.
- `crates/romevi-client`, `romevi-game`, `romevi-abi`: the in-game client DLL the game runtime
  loads (`romevi-client.dll`), built from the same crates as the server. See
  [the framework](docs/framework/README.md).
- `crates/romevi-script-plugin`, `romevi-script-loader`: the Lua runtime for a player's game
  (`romevi-lua.dll`), used only for resources with `legacy_client_scripts 'yes'`.
- `crates/romevi-nui`: the program that runs resources' pages beside the game (`romevi-nui.exe`).
- `crates/romevi-voice`: proximity voice.
- `resources/`: your Lua 5.4 resources (not tracked by git). Each has a `manifest.lua`; a broken
  one is reported and left out, never stopping the server.
- [Hosting](docs/HOSTING.md): configuration, persistence, modes and deployment.
- [Moderation](docs/moderation.md): authenticated administrator commands.
- [Porting](docs/PORTING.md): how a FiveM resource becomes a ROME VI one.
- [Security](docs/framework/SECURITY.md): what a server can and cannot do to a player's game.
- [Tools](tools/README.md): `convert-fivem.py` writes a FiveM resource's `manifest.lua`.

Movement is validated strictly. These checks do not establish complete client tamper or native weapon
detection. The native population
adapter has passed a single-client pedestrian/car/driver test; two-native-client
handover and full character appearance remain unverified. The client supports
native map open/close; hiding single-player mission blips online is still integration work.
Population counts default to zero until spawn slots are configured.

## Build and run

```
cargo build --release --locked
cargo test --release --locked
target/release/romevi-server init --directory .
target/release/romevi-server
```

Put your server's license key in the generated `server.cfg` before starting.
Each server needs reachable TCP and UDP endpoints. Players sign in with their
portal account through the launcher; there is no shared password. Client and server protocol versions must match.

The current Windows/Linux development server artifacts are attached to
[release v0.1.13](https://github.com/ViceCityModding/Server-Development/releases/tag/v0.1.13).
Deploy binaries and resources without overwriting existing account databases,
world/economy databases or operator configuration.

Native shared traffic and complete character appearance/model switching remain
unfinished on the client. A running server does not imply the complete native gameplay flow is ready.

Licensed GPL-3.0-or-later.
