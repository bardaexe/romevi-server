# ROME VI dedicated server (Rage Online Modding Engine VI)

Private dedicated server for Story Co-op and Roleplay, using protocol **10**.
Each running instance selects one mode in `server.cfg`. Roleplay owns its world,
characters, balances and resource databases separately from players' Solo saves.

ROME VI accounts and live launcher sessions control online access. Movement and
shared-world updates use authenticated UDP; reliable control, resources and
economy operations use TCP. The host can also serve the server directory and
signed launcher/runtime downloads on its game TCP endpoint.

Launcher/runtime 0.1.13 remains compatible with this protocol-10 server. It wires
isolated Roleplay storage and restricted Lucia entry into the normal launcher.
Character entry requires native application and server confirmation. No account,
character, economy or world database reset is needed. Complete shared traffic
and character model switching remain unfinished.

- `crates/romevi-server`: dedicated server, authentication and resources.
- `crates/romevi-session`: shared wire format and client connection.
- `crates/romevi-client`, `romevi-game`, `romevi-abi`: the in-game client DLL the game runtime
  loads (`romevi-client.dll`), built from the same crates as the server. See
  [the framework](docs/framework/README.md).
- `crates/romevi-script-plugin`, `romevi-script-loader`: the client Lua runtime (`romevi-lua.dll`).
- `crates/romevi-voice`: proximity voice.
- `resources`: standard Lua 5.4 resources and the supported ESX-style subset.
- [Hosting](docs/HOSTING.md): configuration, persistence, modes and deployment.
- [Moderation](docs/moderation.md): authenticated administrator commands.
- [Shared population](resources/dar_population/README.md): server Lua controls
  pedestrian, moving-traffic and parked-car counts using measured spawn slots.
- [Phone services](resources/dar_phone/README.md): character-owned contacts,
  messages and atomic bank transfers. Original-phone custom apps are pending.
- [Discord administration](tools/discord-admin/README.md): private webhook
  notifications or allowlisted signed commands through a loopback-only bridge.

Current source adds strict Roleplay movement validation and throttled,
server-authored refusal logs. Story retains its loading resynchronization.
These checks do not establish complete client tamper or native weapon detection.
The audit bridge and Discord adapter require private operator configuration;
no tokens or webhook URLs belong in this repository. The native population
adapter has passed a single-client pedestrian/car/driver test; two-native-client
handover and full character appearance remain unverified. The client supports
native map open/close; complete Story-blip filtering is still integration work.
Population counts default to zero until spawn slots are configured.

## Build and run

```
cargo build --release --locked
cargo test --release --locked
target/release/romevi-server init --directory .
target/release/romevi-server serve --config server.cfg
```

Review the generated configuration before starting. The example uses Roleplay
with eight slots; Story Co-op uses `set game_mode "story"` and two slots.
Each server needs reachable TCP and UDP endpoints. Shared host/guest passwords
are unnecessary in account mode. Client and server protocol versions must match.

The current Windows/Linux development server artifacts are attached to
[release v0.1.13](https://github.com/ViceCityModding/Server-Development/releases/tag/v0.1.13).
Deploy binaries and resources without overwriting existing account databases,
world/economy databases or operator configuration.

Native shared traffic, complete character appearance/model switching and Co-op
host checkpoint adoption remain unfinished on the client. A running Roleplay
server does not imply the complete native gameplay flow is ready.

Licensed GPL-3.0-or-later.
