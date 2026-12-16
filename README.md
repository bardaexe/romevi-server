# ROME VI dedicated server (Rage Online Modding Engine VI)

Dedicated multiplayer server, using protocol **16**. There is one mode, free roam:
players join, up to the server's player limit, and go around the map using the
resources the server's owner adds. Each server keeps its own world, characters, balances and
resource databases (in `db/`), apart from the players' single-player saves.
It needs a license key from the ROME VI portal to start.

Who may play online is decided by ROME VI accounts together with a live launcher session. Everything
between a game and its server goes over one encrypted QUIC connection on the
server's UDP port: requests, resources and pages on streams, movement and
shared-world updates as datagrams. Games check the server's key, which the
portal lists, before they send anything.

Protocol 17 (QUIC) follows protocol 16, which brought this scripting API; a client and a server talk
only when their protocols match: players need the game client built from the same framework
commit. Resources written for the previous scripting API do not start, or stop with errors, and
their authors have to update them. No account, character, economy or world database needs a
reset. Shared traffic and switching the character's model are not finished yet.

Resources are Lua 5.4 and run on the server. A resource is a folder with a `manifest.lua` that
lists its scripts (`scripts { 'server.lua' }`); its scripts use the API's classes and groups
(`Player`, `Vehicle`, `Bucket`, `Http`, `Storage`...), hooks on them
(`Player.OnSpawned(function(player) ... end)`), the game's natives in a player's game
(`player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)`), in-game functions for what must run every
frame there, and an HTML page (`ui_page`). The developer guides and the reference are on the
ROME VI portal; the reference is generated from the code into `docs/api`.

- `crates/romevi-server`: the dedicated server, with sign-in and resources.
- `crates/romevi-session`: the wire format both sides share, and the client's connection.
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
- [Moderation](docs/moderation.md): the administrator commands, which need an authenticated
  administrator.
- [Security](docs/framework/SECURITY.md): what a server can and cannot do to a player's game.
- [Tools](tools/README.md): the skills for AI assistants and the VS Code extension.

The server checks movement strictly, but those checks are not complete detection of a tampered
client or of native weapons. The full character appearance has not been verified yet. The client
can open and close the native map; hiding the single-player missions' blips online is still
integration work.
The shared world has no population of its own (it left with protocol 12).

## Build and run

```
cargo build --release --locked
cargo test --release --locked
target/release/romevi-server init --directory .
target/release/romevi-server
```

Before the first start, put the server's license key from the portal into the `server.cfg` that
`init` wrote. A server needs one UDP port that players can reach (`endpoint_add_udp`); nothing
listens on TCP. Players sign in through the launcher with their portal account, so there is no
shared password. A game and a server only talk when they speak the same protocol version.

Ready-made server builds for Windows and Linux are on the Downloads page of the ROME VI portal
(https://portal.romevi.net/downloads). When you deploy a new build, leave the existing account
databases, the world and economy databases and your configuration in place: never overwrite
them.

Still unfinished on the client: native shared traffic, and complete character appearance and
model switching. A server that runs does not mean the whole native gameplay flow is ready.

## License

ROME VI is free software: you can redistribute it and/or modify it under the terms of the GNU
General Public License as published by the Free Software Foundation, either version 3 of the
License, or (at your option) any later version. See `LICENSE`. That covers all of this
repository, the examples, the script API definitions and the native table included. Resources
and scripts you write are yours to license as you choose. The names "ROME VI" and "Rage Online
Modding Engine VI" and the ROME VI logos are not covered by the GPL: see `TRADEMARKS.md`.

Each source file names its license in its first lines; `python scripts/check-licenses.py`
checks them, and CI runs it with `cargo deny check licenses`.

## Credits

ROME VI is built on the work of AutumnSoftwares (the first version of this server), VODKA,
larp, Darner, SixM, VISE, vise-skate, vicehook, Sprint Indoors & Hotel Fast Travel, the
ScriptHook VI NativeDB and the native name lists built on it, Servo, GStreamer, Lua and many Rust
libraries. `NOTICE.md` credits each of them, says what of theirs is used and where, and keeps
their notices; every program ships with a `THIRD-PARTY-LICENSES` file. Contributions are
welcome: see `CONTRIBUTING.md`.

ROME VI is not affiliated with, approved or endorsed by the publisher of the game it works with;
all game names and marks belong to their owners.
