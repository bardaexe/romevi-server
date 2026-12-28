# ROME VI dedicated server (Runtime Online Modding Engine VI)

Dedicated multiplayer server, using protocol **20**. There is one mode, free roam:
players join, up to the server's player limit, and go around the map using the
resources the server's owner adds. Each server keeps its own world, characters, balances and
resource databases (in `db/`), apart from the players' single-player saves.
It needs a license key from the ROME VI portal to start (a development server on the
owner's own PC, `set development_mode on`, runs without one, for testing with bots).

## For players: ROME VI as a mod

Do you already play GTA VI on your PC through a game runtime such as VODKA? Then ROME VI is a mod
for it: one file, `romevi.dll`, that goes into the runtime's `mods` folder. It downloads the rest
of ROME VI and updates itself. Only VODKA has been fully played so far; VIctory Bogdy,
larp-more-better and LarpCity are supported, but not fully tried in the game. In the game, press
**Home** to sign in and pick a server. You need a ROME VI account (18 or older).

- Download: <https://portal.romevi.net/downloads>
- How to install, update and remove it: <https://docs.romevi.net/players/other-launchers>

## About the server

Who may play online is decided by ROME VI accounts together with a live launcher session. Everything
between a game and its server goes over one encrypted QUIC connection on the
server's UDP port: requests, resources and pages on streams, movement and
shared-world updates as datagrams. Games check the server's key, which the
portal lists, before they send anything.

Protocol 20 adds the order that asks a game for its flight recorder (the console's
`flightrecord`), the game systems a server turns off, and whether a player crouches, to
protocol 19, which sends the server's orders to a game as typed packets instead of named events;
they follow protocol 17 (QUIC) and protocol 16, which brought this scripting API. A client and a
server talk only when their protocols match: players need the game client built from the same
framework commit. A resource's Lua and its manifest do not change for protocol 20. No
account, character, economy or world database needs a reset. Shared traffic and switching the
character's model are not finished yet.

Resources are written in [Pluto](https://pluto-lang.org/) 0.14, a superset of Lua 5.5, and run on
the server. A resource is a folder with a `manifest.lua` that lists its
scripts (`scripts { 'server.lua' }`); its scripts use the API's classes and groups
(`Player`, `Vehicle`, `Bucket`, `Http`, `Storage`...), hooks on them
(`Player.OnSpawned(function(player) ... end)`), the game's natives in a player's game
(`player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)`), in-game functions for what must run every
frame there, and an HTML page (`ui_page`). The developer guides and the reference are on the
ROME VI portal; the reference is generated from the code into `docs/api`.

- `crates/romevi-server`: the dedicated server, with sign-in and resources.
- `crates/romevi-session`: the protocol both sides share, as plain types and codecs: no sockets,
  threads or statics, and no other crate of this repository.
- `crates/romevi-link`: the game's connection to a server over QUIC: its control, push and files
  streams and the datagram lane.
- `crates/romevi-quic`: the QUIC transport under the server and `romevi-link`.
- `crates/romevi-natives`: the game's natives table (`data/natives.tsv`), the checks of a native's
  arguments and the layout of a call, the same on the server and in the game.
- `crates/romevi-client`, `romevi-game`, `romevi-abi`, `romevi-prompts`: the in-game client DLL
  the game runtime loads (`romevi-client.dll`), built from the same crates as the server, and
  its key prompts. See [the framework](docs/framework/README.md).
- `crates/romevi-script`: the sandboxed script runtime of the server's resources and the
  classes and groups of the scripting API.
- `crates/romevi-pluto`: Pluto, the language of those scripts, built from its vendored sources.
- `crates/romevi-script-plugin`, `romevi-script-loader`: the script runtime for a player's game
  (`romevi-lua.dll`), which runs resources' in-game functions.
- `crates/romevi-api`: the developer reference (`docs/api`), generated from the code.
- `crates/romevi-nui`: the program that runs resources' pages beside the game (`romevi-nui.exe`).
- `crates/romevi-voice`: proximity voice.
- `crates/romevi-guard-api`: the interface to the anti-cheat, which is a separate program and not
  in this repository. A server built from here runs without it, and says so at start.
- `resources/`: your resources (not tracked by git). Each has a `manifest.lua`; a broken
  one is reported and left out, never stopping the server.
- [Hosting](docs/HOSTING.md): configuration, persistence, modes and deployment.
- [Moderation](docs/moderation.md): the administrator commands, which need an authenticated
  administrator.
- [Security](docs/framework/SECURITY.md): what a server can and cannot do to a player's game.
- [Tools](tools/README.md): the skills for AI assistants and the VS Code extension.
- [Architecture](docs/design/ARCHITECTURE.md): how the crates and folders are laid out, the
  layers each may use, and the checks that keep them so.

The server checks movement strictly, but those checks are not complete detection of a tampered
client or of native weapons. The full character appearance has not been verified yet. The client
can open and close the native map; hiding the single-player missions' blips online is still
integration work.
The shared world has no population of its own (it left with protocol 12).

## Build and run

```
cargo build --release --locked -p romevi-server --bin romevi-server
cargo test --workspace --locked
target/release/romevi-server init --directory .
target/release/romevi-server
```

`rust-toolchain.toml` pins the compiler. The in-game DLLs are
`cargo build --release --locked -p romevi-client -p romevi-script-plugin`, the page host
`cargo build --release --locked -p romevi-nui --features engine` (or `media`). Before a pull
request, run the checks of [the architecture](docs/design/ARCHITECTURE.md#the-checks):
`cargo fmt --all`, `cargo clippy --workspace --all-targets --locked -- -D warnings`,
`cargo test --workspace --locked`, `cargo run -p romevi-api --locked -- --check`, and
`python scripts/check-licenses.py`, `check-layers.py`, `check-sizes.py`, `check-packaging.py`,
`pins.py --check`.

Before the first start, put the server's license key from the portal into the `secrets.toml` that
`init` wrote. A server needs one UDP port that players can reach (`listen` in `server.toml`); nothing
listens on TCP. Players sign in through the launcher with their portal account, so there is no
shared password. A game and a server only talk when they speak the same protocol version.

Ready-made server builds for Windows and Linux are on the Downloads page of the ROME VI portal
(https://portal.romevi.net/downloads). When you deploy a new build, leave the existing account
databases, the world and economy databases and your configuration in place: never overwrite
them.

Still unfinished on the client: native shared traffic, and complete character appearance and
model switching. A server that runs does not mean the whole native gameplay flow is ready.

## License

ROME VI is **source-available**, not open source. Most of this repository is under the ROME VI
Source-Available License 1.0 (`LICENSES/ROMEVI-1.0.md`): you may read the code, build it, run
it for development and testing, change it and send changes back, but not redistribute it or
builds of it. Public servers run the official builds from the ROME VI portal. Resources and
scripts you write against the scripting API are yours, on any terms you choose.

Some paths are under other licenses, listed in the root `LICENSE`:

- the key-prompt code (`crates/romevi-prompts/` and the files that hook it into the game) is
  free software under the GNU General Public License 3.0 or later, with the additional terms
  in `ADDITIONAL-TERMS.md`;
- the examples, the script API definitions, `crates/romevi-abi/`, `crates/romevi-guard-api/`, `docs/api/` and the editor
  extension are under the MIT License, so you can copy from them freely;
- the native table and the native pages are under CC BY 4.0.

Each source file names its license in its first lines. `python scripts/check-licenses.py`
checks them; CI runs it with `cargo deny check licenses`.

## Credits

ROME VI uses code and data from other projects: VODKA, larp and Darner (the key prompts),
Sprint Indoors & Hotel Fast Travel, KeepMyHUD, vicehook, the ScriptHook VI NativeDB and the native name
lists built on it, Servo, GStreamer, Lua and many Rust libraries. `NOTICE.md` credits each of
them with its license; every program ships with a `THIRD-PARTY-LICENSES` file. Contributions
are welcome: see `CONTRIBUTING.md`.

## Trademarks

"ROME VI" and "Runtime Online Modding Engine VI" and the ROME VI logos are not licensed by any of
the licenses above. ROME VI is not affiliated with, approved or endorsed by the publisher of
the game it works with; all game names and marks belong to their owners.
