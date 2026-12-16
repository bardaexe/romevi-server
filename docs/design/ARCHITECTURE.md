# Architecture: how the code is laid out, and the rules that keep it so

This is the rule contributors read before they add a file, a module or a crate. The checks named
here run on every pull request (`.github/workflows/checks.yml`) and locally with the same commands.

## Principles

1. **A folder is one subject, a file is one job, a function is one step.**
2. **Data flows down, effects come back up as values.** The world's rules take what happened and
   the time, and return decisions. They never lock, send, log to a player, or read the clock
   themselves.
3. **One definition of each thing.** A setting, a console command, an order to a game, a hook:
   declared once, as data, and read by the code, the console, the reference and the docs.
4. **Names say the subject.** "nui" is a resource's page. "gameui" is the game's own interactions,
   menus and notices. "ui" alone is not used for a module name.
5. **Ported GPL files are not reshaped.** They stay where `scripts/license-map.toml` puts them,
   whole, so they can still be compared with their sources.

## Crates

| Crate | One job | May use (workspace crates) |
|---|---|---|
| `romevi-abi` | The runtime's contract with the client DLL | none |
| `romevi-quic` | QUIC transport | none |
| `romevi-natives` | The natives table (`data/natives.tsv`), name search, argument checks, call layout | none |
| `romevi-session` | The protocol as plain types and codecs. No sockets, no threads, no statics | `romevi-natives` |
| `romevi-link` | The protocol over QUIC: the game's connection, push stream, files stream, inspect, the in-memory pipe | `romevi-session`, `romevi-quic` |
| `romevi-voice` | Proximity voice | none |
| `romevi-prompts` | Key prompts (GPL) | none |
| `romevi-game` | Knowledge of the game build | `romevi-abi` |
| `romevi-nui` | The page host and what the game shares with it | `romevi-session` |
| `romevi-script` | The Lua runtime and the API's classes | `romevi-session`, `romevi-natives` |
| `romevi-script-loader` | Loads the Lua DLL | `romevi-session` |
| `romevi-script-plugin` | The Lua DLL | `romevi-script`, `romevi-session`, `romevi-natives` |
| `romevi-client` | The in-game framework | abi, game, prompts, natives, session, link, nui, script-loader |
| `romevi-server` | The dedicated server | natives, session, link, quic, script, voice |
| `romevi-api` | The reference | server, script, session, natives |

The release workflows of this repo and of the runtime repo build by crate name and output path:
`romevi-client` (`romevi_client.dll`), `romevi-script-plugin` (`romevi_script_plugin.dll`),
`romevi-nui` (`romevi-nui.exe`, features `media` and `engine`), `romevi-server`. These names, the
DLLs' exported functions and the `repr(C)` layouts that cross a DLL or process boundary do not
change; tests pin them. The page host depends on `romevi-session` alone, so a build cache keyed on
`crates/romevi-nui/**` and `crates/romevi-session/**` is complete.

## romevi-server

```
src/
  lib.rs              the module list and the public names
  bin/romevi-server/  main.rs, cli.rs, serve.rs, keys.rs, inspect.rs
  log.rs
  config/             server.cfg: registry.rs (every command and setting, the one table),
                      reader.rs, tokenize.rs, values.rs, retired.rs
  store/              what is on disk: accounts, bans, world, money, scripts
  world/              the rules. Pure: no locks, threads, clocks, sockets
    mod.rs            World: the one owner of everything below
    decisions.rs      what a rule returns: orders to games, notices for hooks, removals
    happening.rs      what happened to an entity, and how it is told
    roster.rs         players and the world side of a seat
    motion.rs  routing.rs  sync.rs  features.rs
    entities/  views/  fights/  blasts/  vehicles/  peds/  objects/  streets/  buckets/
    gameui/  money/
  identity/           who may join and act: auth, tickets, tokens, names, launcher, moderation,
                      permissions
  portal/             the license lease, the server list, profile calls
  resources/          the script host: service.rs (the thread), host/, catalog, entry,
                      api/ (one file per class, named as the class), hooks.rs
  net/                connections and streams: accept, connection, control/, push, files,
                      datagrams, voice, discovery, load
  console/            editor, completion, painting, commands/
  app/                the composition root: server.rs, hub.rs (what every thread shares),
                      dispatch.rs (carries decisions out)
  reference.rs        typed tables for romevi-api
```

A world rule is called the same way everywhere:

```rust
let decisions = hub.world(|world| world.something(args, now));
hub.dispatch(decisions);
```

A setting is declared by the module that owns it as a `config::Setting` value and listed once in
`config/registry.rs`; the reader, the console's `set`, `Server.GetSetting` and the reference read
that list.

### Layers (lowest first; a module may use only the ones named)

| Module | May use |
|---|---|
| `log` | nothing |
| `config` | `log` |
| `store` | `log`, `config` |
| `world` | `log`, `config` |
| `identity` | `log`, `config`, `store` |
| `portal` | `log`, `config`, `identity` |
| `resources` | `log`, `config`, `store`, `world`, `identity` |
| `net` | `log`, `config`, `world`, `identity`, `resources::service` |
| `app` | everything above |
| `console` | `log`, `config`, `app` |
| `reference`, `bin` | everything |

Inside `world`: `decisions`, `routing`, `motion` and `fights` use none of the others; `entities`
uses `routing` and `fights`; `happening` and `views` use `entities`; the features (`vehicles`,
`peds`, `objects`, `streets`, `blasts`, `gameui`, `money`, `buckets`) use those and never each
other; `sync` and `mod.rs` use all of them. No file under `world/` names `Mutex`, `RwLock`,
`thread`, `mpsc`, `Instant::now`, `SystemTime::now`, `crate::net`, `crate::app` or
`crate::resources`: time is an argument, which also keeps the tests free of real time.

## romevi-client

```
src/
  lib.rs
  attach/       the four `extern "C"` entry points, setup, tick
  platform/     settings.rs (every environment read), storage, log, fatal, launcher
  frame/        schedule.rs (the per-frame order, in one place), snapshot, free_roam, probe
  game/         calls.rs (the `Game` facade), local, census
  natives/      natives the server runs in this game
  world/        the shared world in this game: mod.rs (orders, requests, clear, moved),
                registry.rs (server id to game handle, for every kind), spawn, others/,
                vehicles/, peds/, objects/, streets/, places/, indoors
  combat/       fight, hits, blasts/
  net/          session/, reconnect, telemetry/
  pages/        host/, compose/, files, notice, profile_prompt
  ingame/       mailbox, scripts
  gameui/       mod.rs (GPL), menu, runner, interactions
  prompts/      (GPL)
```

| Module | May use |
|---|---|
| `platform` | nothing of the crate |
| `game` | `platform` |
| `natives` | `platform`, `game`, `world::registry` |
| `world` | `platform`, `game`; across its features only `registry` |
| `combat` | `platform`, `game`, `world::registry` |
| `ingame`, `gameui`, `prompts` | `platform`, `game`, `world::registry` |
| `pages` | `platform`, `ingame`, `prompts` |
| `net` | `platform`, and the `mod.rs` of `world`, `combat`, `pages`, `gameui` |
| `frame` | everything above |
| `attach` | everything |

`std::env::var` is read only in `platform/settings.rs`, `platform/launcher.rs` and `attach/`. The
order of the per-frame steps (streets before vehicles before peds before objects before others;
hits before the ordered fight and blasts) is behaviour: it lives in `frame/schedule.rs` alone and
is pinned.

## Sizes

| What | Aim | Limit |
|---|---|---|
| A source file (code lines; tests, comments and blank lines not counted) | 150 to 350 | 500 |
| A test file | | 900 |
| A function | up to 40 lines | 70 |
| A function that is one `match` whose arms are one call each | | 120 |
| `lib.rs`, `main.rs` and `mod.rs` | the module list and re-exports | 150 |

The ported GPL files are exempt (`crates/romevi-prompts/**`, `romevi-game/src/callhook.rs`,
`romevi-game/src/prompts.rs`, `romevi-game/src/ui/**`, `romevi-client/src/prompts/**`,
`romevi-client/src/gameui/mod.rs`); so are data tables and generated code, each listed with a reason.

## The checks

| Script | Reads | What it checks |
|---|---|---|
| `scripts/check-licenses.py` | `scripts/license-map.toml` | every file names the license of its path |
| `scripts/check-layers.py` | `scripts/layers/<crate>.toml` | the crates a crate names, the modules a module references, forbidden words, class stems |
| `scripts/check-sizes.py` | `scripts/sizes/<crate>.toml` | file and function sizes |
| `scripts/pins.py --check` | `docs/design/refactor/pins/` | what in-game code does, read from the source |

Each layers file has a `[known]` list and each sizes file `[[exception]]` entries: what is wrong
today. They may only get shorter. A new violation is fixed, not recorded; `--prune` removes entries
that no longer occur. A layers file's `[plan]` table says where a module that has not moved yet
belongs; it is checked as if it were there already.

### Pins

Code that only runs inside the game has no test that can run it, so what it does is pinned:

| Pin | Where | What it proves |
|---|---|---|
| Native calls per function of `romevi-client` | `pins/natives.txt` | a move or split kept every call |
| The frame's steps in order | `pins/frame.txt` | the schedule moved whole |
| Hex numbers, byte strings and `const` values of `romevi-game` | `pins/game-constants.txt` | no offset, pattern or id changed |
| Exported functions with their signatures | `pins/exports.txt` | the DLLs' entry points |
| `unsafe` counts and every `// SAFETY:` text | `pins/unsafe.txt` | an `unsafe` block moved with its comment and none appeared |
| Statics of the client and game with type and first value | `pins/statics.txt` | no state changed kind or start value |
| Layouts of what crosses a DLL or process boundary | tests in their crates | `repr(C)` sizes and offsets |
| The protocol's bytes | `pins/wire.txt`, a test in `romevi-session` | the wire |
| The parsed starter `server.cfg`, `permissions.cfg` and the console's help | `pins/config.txt`, `pins/console-help.txt` | server.cfg and the console |

A pin that changes on purpose is rewritten in the same commit (`python scripts/pins.py --write`, or
the test's own write switch), and the commit message says why.

## How to add

- **A class of the script API**: `romevi-script/src/api/<class>.lua`, `<class>.api.toml`,
  `<class>.examples.toml`; its Rust side, if any, in `romevi-script/src/classes/<class>.rs`; its
  server side in `romevi-server/src/resources/api/<class>.rs`. The stems match (checked).
- **A setting**: a `config::Setting` value in the module that owns it, listed in
  `config/registry.rs`. The console, `Server.GetSetting`, the reference and the docs follow.
- **A console command**: one entry in the table of its group under `console/commands/`.
- **An order from the server to a game**: one variant of the order enum in `romevi-session`; both
  sides match on it.

## Commits

Two kinds, never mixed: a **move** (files and items change place, bodies are identical, only `use`
lines and visibility change; review with `git diff --color-moved=zebra -M`) and an **edit**.

## Old path to new path

Filled in as code moves; parked branches are ported by it.

| Old | New |
|---|---|
| `romevi-client/src/attach.rs` (the four entry points) | `romevi-client/src/attach/exports.rs` |
| `romevi-client/src/attach.rs` (`attach`, `dll_dir`) | `romevi-client/src/attach/setup.rs` |
| `romevi-client/src/attach.rs` (`Tick`, `TICK`, `tick`) | `romevi-client/src/attach/tick.rs` |
| `romevi-client/src/settings.rs` | `romevi-client/src/platform/settings.rs` (`romevi_client::settings` kept) |
| `romevi-client/src/storage.rs` | `romevi-client/src/platform/storage.rs` (`romevi_client::storage` kept) |
| `romevi-client/src/launcher.rs` | `romevi-client/src/platform/launcher.rs` (`romevi_client::launcher` kept) |
| `romevi-client/src/log.rs` | `romevi-client/src/platform/log.rs` |
| `romevi-client/src/fatal.rs` | `romevi-client/src/platform/fatal.rs` |
| `romevi-client/src/features.rs` (`SESSION`, `tick`, `session`) | `romevi-client/src/frame/schedule.rs` (`crate::frame::{tick, session}`) |
| `romevi-client/src/features.rs` (`FreeRoam`, `FREE_ROAM`, `free_roam`) | `romevi-client/src/frame/free_roam.rs` |
| `romevi-client/src/features.rs` (`probe_log`) | `romevi-client/src/frame/probe.rs` |
| `romevi-client/src/features.rs` (`guests`) | `romevi-client/src/platform/settings.rs` (`guests`) |
| `romevi-client/src/ingame.rs` (`keys_log`) | `romevi-client/src/platform/settings.rs` (`keys_log`) |
| `romevi-client/src/nui.rs` (`strict_handles`) | `romevi-client/src/platform/settings.rs` (`pages_strict_handles`) |
| `romevi-client/src/natives.rs` (`Game`, `FAILED`, `failed`, `vector`, `entity`) | `romevi-client/src/game/calls.rs` (`crate::game::{Game, entity}`) |
| `romevi-client/src/local.rs` | `romevi-client/src/game/local.rs` |
| `romevi-client/src/census.rs` | `romevi-client/src/game/census.rs` |
| `romevi-client/src/natives.rs` (module doc) | `romevi-client/src/natives/mod.rs` (re-exports what other modules call) |
| `romevi-client/src/natives.rs` (`QUEUED`, `PER_FRAME`, `ANSWERS`, `SERVER`, `Request`, `QUEUE`, `ANSWERED`, `answer`, `request`, `answers`, `unsent`, `clear`, `find`, `tick`) | `romevi-client/src/natives/requests.rs` |
| `romevi-client/src/natives.rs` (`FRAMEWORK`, `Failed`, `ending`, `execute_in`, `execute`, `run`, `check_lock`) | `romevi-client/src/natives/execute.rs` |
| `romevi-client/src/natives.rs` (`Memory`, `MEMORY`, `with_memory`) | `romevi-client/src/natives/memory.rs` |
| `romevi-client/src/natives.rs` (`RUNNING_NAMES`, `RUNNING`, `CALLING`, `running_name`, `running`, `native_fault`, `described`, `fault_ending`, `faulted`) | `romevi-client/src/natives/fault.rs` |
| `romevi-client/src/natives.rs` (`Trace`, `TRACE`) | `romevi-client/src/natives/trace.rs` |
| `romevi-client/src/natives.rs` (`shared_local`, `me`, `player_ped`, `arrive`) | `romevi-client/src/natives/handles.rs` |
| `romevi-session/src/lib.rs` (`PlayerId`, `Player`) | `romevi-session/src/ids.rs` |
| `romevi-session/src/lib.rs` (`Error`) | `romevi-session/src/error.rs` |
| `romevi-session/src/lib.rs` (`DEFAULT_ADDRESS`, `FRAME_LIMIT`, `MAX_PLAYERS`, `PLAYER_CEILING`, `FREE_ROAM_WITHIN`, `FREE_ROAM`, `RECONNECT_WINDOW`, `CONNECT_TIMEOUT`, `FRAME_TIMEOUT`, `MODE`, `PLAYER_ROLE`, `MAX_DATA`) | `romevi-session/src/limits.rs` |
| `romevi-session/src/lib.rs` (`validate_name`, `validate_ticket`, `validate_key`, `key_word`, `check_lease`, `check_token`, `parse_field`) | `romevi-session/src/validate.rs` |
| `romevi-session/src/lib.rs` (`Connection`, `connect`, `control`, `parse_joined`, joining and resuming) | `romevi-session/src/control/join.rs` |
| `romevi-session/src/lib.rs` (`ask`, `acknowledged`, the streams, `PUSH`, `LOADED`) | `romevi-session/src/control/requests.rs` |
| `romevi-session/src/lib.rs` (`Snapshot`, `parse_snapshot`, `Connection::snapshot`) | `romevi-session/src/control/roster.rs` |
| `romevi-session/src/lib.rs` (`Update`, `Deltas`, `Connection::synchronize*`) | `romevi-session/src/control/sync.rs` |
| `romevi-session/src/state.rs` (`part`, `entity_part`, the limits) | `romevi-session/src/state/mod.rs` |
| `romevi-session/src/state.rs` (`Packed*`, `Writer`, `Reader`) | `romevi-session/src/state/packed.rs` |
| `romevi-session/src/state.rs` (bodies, entity entries, `entity_changed`, `entity_entry_size`) | `romevi-session/src/state/entities.rs` |
| `romevi-session/src/state.rs` (`write_sample`, `read_sample`, `Baselines`) | `romevi-session/src/state/delta.rs` |
| `romevi-session/src/state.rs` (`Sync`) | `romevi-session/src/state/sync.rs` |
| `romevi-session/src/state.rs` (`View`, `Seen`, `MAX_VIEW`) | `romevi-session/src/state/view.rs` |
| `romevi-session/src/packet.rs` (`Function`, `Keys`, `Page`) | `romevi-session/src/packet/page.rs` |
| `romevi-session/src/packet.rs` (`lines`, `encode`, `decode`) | `romevi-session/src/packet/codec.rs` |
| `romevi-session/src/packet.rs` (`ToClient`) | `romevi-session/src/packet/to_client.rs` |
| `romevi-session/src/packet.rs` (`ToServer`, `Appearance`, `Ambient`, `Hit`) | `romevi-session/src/packet/to_server.rs` |
| `romevi-session/src/natives.rs` (`Kind`, `Pointee`, `Parameter`, `Native`) | `romevi-session/src/natives/kinds.rs` |
| `romevi-session/src/natives.rs` (`Table`, `Domain`, `domain_name`, `table`) | `romevi-session/src/natives/table.rs` |
| `romevi-session/src/natives.rs` (`Table::{no_domain, callable, find}`, `squash`, `distance`) | `romevi-session/src/natives/search.rs` |
| `romevi-session/src/natives.rs` (`joaat`, `model_key`) | `romevi-session/src/natives/hash.rs` |
| `romevi-session/src/natives.rs` (`prepare`, `prepare_exact`, `model`, `MAX_TEXT`) | `romevi-session/src/natives/prepare.rs` |
| `romevi-session/src/natives.rs` (`Call`, `marshal`, `Failure`, `CALL_CELLS`, `RESULT_CELLS`) | `romevi-session/src/natives/call.rs` |
| `romevi-session/src/natives.rs` (`resolve_entities`, `resolve_handles`, `resolve_arguments`, `reserved`, `ARG_*`, `PLAYER`) | `romevi-session/src/native_args.rs` (`romevi_session::natives::*` kept) |
| `romevi-quic/src/endpoint.rs` (module doc, the constants, `Endpoint`, `Owner`, `lock`, `deadline_passed`) | `romevi-quic/src/endpoint/mod.rs` |
| `romevi-quic/src/endpoint.rs` (`Shared`, `Command`, `Slot`, `Entry`, `PerIp`, `Blocked`, `State`, `State::{entry, touch, mark, close, remove}`) | `romevi-quic/src/endpoint/state.rs` |
| `romevi-quic/src/endpoint.rs` (`Endpoint::{server, server_on, client, client_for, client_on, start, shared}`, `run`) | `romevi-quic/src/endpoint/start.rs` |
| `romevi-quic/src/endpoint.rs` (`Endpoint::{local_addr, connections, connect, accept, recv_datagram, close, wait_idle, rebind, release, close_connection, peek, wait}`, `wait_on`) | `romevi-quic/src/endpoint/commands.rs` |
| `romevi-quic/src/endpoint.rs` (`Endpoint::{insert, adopt}`, `State::{incoming, refuse, forget_ip, expire}`) | `romevi-quic/src/endpoint/accept.rs` |
| `romevi-quic/src/endpoint.rs` (`State::{rebind, timeout, send, send_transmit, watch_writable, retry_blocked, receive, datagram}`) | `romevi-quic/src/endpoint/socket.rs` |
| `romevi-quic/src/endpoint.rs` (`State::{drive, drive_one, transmit_all, endpoint_events, events}`) | `romevi-quic/src/endpoint/drive.rs` |
| `romevi-game/src/image.rs` | `romevi-game/src/image/image.rs` |
| `romevi-game/src/memory.rs` | `romevi-game/src/image/memory.rs` |
| `romevi-game/src/guard.rs` | `romevi-game/src/image/guard.rs` |
| `romevi-game/src/lock.rs` | `romevi-game/src/image/lock.rs` |
| `romevi-game/src/repair.rs` | `romevi-game/src/image/repair.rs` |
| `romevi-game/src/script.rs` | `romevi-game/src/script/script.rs` |
| `romevi-game/src/frame.rs` | `romevi-game/src/script/frame.rs` |
| `romevi-game/src/story.rs` | `romevi-game/src/script/story.rs` |
| `romevi-game/src/holds.rs` | `romevi-game/src/script/holds.rs` |
| `romevi-game/src/pools.rs` | `romevi-game/src/entities/pools.rs` |
| `romevi-game/src/player.rs` | `romevi-game/src/entities/player.rs` |
| `romevi-game/src/spawn.rs` (module doc, the shared types) | `romevi-game/src/entities/spawn/mod.rs` |
| `romevi-game/src/spawn.rs` (the create and give tasks, tokens, strong handles, progress) | `romevi-game/src/entities/spawn/create.rs` |
| `romevi-game/src/spawn.rs` (ped cells, the give request, the animation block) | `romevi-game/src/entities/spawn/peds.rs` |
| `romevi-game/src/spawn.rs` (vehicle cells) | `romevi-game/src/entities/spawn/vehicles.rs` |
| `romevi-game/src/spawn.rs` (object cells) | `romevi-game/src/entities/spawn/objects.rs` |
| `romevi-game/src/spawn.rs` (tests) | `romevi-game/src/entities/spawn/tests.rs` |
| `romevi-script/src/runtime.rs` (`Runtime`, its state, settings, hooks and commands) | `romevi-script/src/runtime/runtime.rs` |
| `romevi-script/src/runtime.rs` (`Outbound`, `FightRule`, `Game`, the outgoing queue) | `romevi-script/src/runtime/outbound.rs` |
| `romevi-script/src/runtime.rs` (`ScriptPlayer`, the players) | `romevi-script/src/runtime/players.rs` |
| `romevi-script/src/runtime.rs` (`Resource`, starting, preparing and stopping one, `require`) | `romevi-script/src/runtime/resource.rs` |
| `romevi-script/src/runtime.rs` (`Runtime::tick`, callbacks) | `romevi-script/src/runtime/tick.rs` |
| `romevi-script/src/runtime.rs` (`lifecycle_tests`) | `romevi-script/src/runtime/lifecycle_tests.rs` |
| `romevi-script/src/classes.rs` (module doc, registry names, `primitives`, `part`, `Context`, `install`, `pure`, `load`, `record`, `Runtime::records`) | `romevi-script/src/classes/install.rs` |
| `romevi-script/src/classes.rs` (`waitable`, `delay`, `keep_waiting`, `caller`, `traceback`, `unhandled_rejections`, `threads`, `exec`) | `romevi-script/src/classes/threads.rs` |
| `romevi-script/src/classes.rs` (`TimerEntry`, `tick_timers`, `Runtime::before_tick`) | `romevi-script/src/classes/timers.rs` |
| `romevi-script/src/classes.rs` (`server`) | `romevi-script/src/classes/server.rs` |
| `romevi-script/src/classes.rs` (`IN_GAME_FILES`, `IN_GAME_API`, `install_game`, `load_game`) | `romevi-script/src/classes/ingamefunction.rs` |
| `romevi-script/src/classes.rs` (`fire_hook`, `fire_in`, `Runtime::{listens_to, fire, fire_with, deliver_events, started, stopping}`) | `romevi-script/src/classes/event.rs` |
| `romevi-script/src/classes.rs` (tests) | `romevi-script/src/classes/tests.rs` |
| `romevi-script/src/players.rs` | `romevi-script/src/classes/player.rs` |
| `romevi-script/src/blasts.rs` | `romevi-script/src/classes/world.rs` |
| `romevi-script/src/natives.rs` | `romevi-script/src/classes/natives.rs` |
| `romevi-script/src/nui.rs` | `romevi-script/src/classes/nui.rs` |
| `romevi-script/src/http.rs`, `http/tests.rs` | `romevi-script/src/classes/http.rs`, `classes/http/tests.rs` |
| `romevi-script/src/exports.rs` | `romevi-script/src/classes/exports.rs` |
| `romevi-script/src/commands.rs` | `romevi-script/src/classes/command.rs` |
| `romevi-script/src/spec.rs` | `romevi-script/src/classes/command/spec.rs` |
| `romevi-script/src/presence.rs` | `romevi-script/src/classes/discord.rs` |
| `romevi-script/src/profiles.rs` | `romevi-script/src/classes/profile.rs` |
| `romevi-script/src/sandbox.rs` | `romevi-script/src/sandbox/sandbox.rs` |
| `romevi-script/src/pattern.rs` | `romevi-script/src/sandbox/pattern.rs` |
| `romevi-script/src/output.rs` | `romevi-script/src/sandbox/output.rs` |
| `romevi-script/src/failure.rs` | `romevi-script/src/sandbox/failure.rs` |
| `romevi-script/src/lex.rs` | `romevi-script/src/sandbox/lex.rs` |
| `romevi-script/src/manifest.rs` (module doc, `FILE`, `KEYS`, the limits) | `romevi-script/src/manifest/mod.rs` |
| `romevi-script/src/manifest.rs` (`Manifest` and how it is read) | `romevi-script/src/manifest/read.rs` |
| `romevi-script/src/manifest.rs` (`ManifestError`, `note`, `located`) | `romevi-script/src/manifest/error.rs` |
| `romevi-script/src/manifest.rs` (`gone`, `near`, `distance`, `kind`, `check`, `check_page_file`) | `romevi-script/src/manifest/keys.rs` |
| `romevi-script/src/manifest.rs` (`Reading`, `line`, `locked`, `refuse`, `sequence`, `key`, `names`) | `romevi-script/src/manifest/reading.rs` |
| `romevi-script/src/manifest.rs` (`install`) | `romevi-script/src/manifest/install.rs` |
| `romevi-script/src/manifest.rs` (tests) | `romevi-script/src/manifest/tests.rs` |
| `romevi-script/src/ingame/game.rs` (`Keyboard`, `same_key`) | `romevi-script/src/ingame/game/keyboard.rs` |
| `romevi-script/src/ingame/game.rs` (`Space`, `Run`, `impl Space`) | `romevi-script/src/ingame/game/space.rs` |
| `romevi-script/src/ingame/game.rs` (`Runner::install_api`, `install_page`) | `romevi-script/src/ingame/game/install.rs` |
| `romevi-script/src/ingame/server.rs` (`define`, `start`, `everyone`, `send`, `cancel`, `one_to_wire`, `to_wire`, `targets`) | `romevi-script/src/ingame/server/calls.rs` |
| `romevi-script/src/ingame/server.rs` (`Runtime::{player_joined, player_left, function_*, stop_functions, define_again, take_run, settle_api, report_api}`) | `romevi-script/src/ingame/server/games.rs` |
| `romevi-script/src/sandbox/pattern.rs` (`to_value`, `values`, `start_at`, `no_specials`, `find_plain`, `failed`, `find`, `add_text`, `install`, `add_value`) | `romevi-script/src/sandbox/pattern/strings.rs` |
| `romevi-nui/src/ipc.rs` | `romevi-nui/src/shared/ipc.rs` |
| `romevi-nui/src/shm.rs`, `shm/layout_pins.rs` | `romevi-nui/src/shared/shm.rs`, `shared/shm/layout_pins.rs` |
| `romevi-nui/src/audio.rs` | `romevi-nui/src/shared/audio.rs` |
| `romevi-nui/src/h264.rs` | `romevi-nui/src/media/h264.rs` |
| `romevi-nui/src/ogg.rs` | `romevi-nui/src/media/ogg.rs` |
| `romevi-nui/src/launch.rs` (module doc, `CONTAINER`, `handle`, `owned`, `error`, `under_wine`, `wide`) | `romevi-nui/src/launch/mod.rs` |
| `romevi-nui/src/launch.rs` (`Sid`, the container, folder rights, `grant`, `granted`, `restricted_token`) | `romevi-nui/src/launch/token.rs` |
| `romevi-nui/src/launch.rs` (`Limits`, `job`) | `romevi-nui/src/launch/job.rs` |
| `romevi-nui/src/launch.rs` (`pipe`) | `romevi-nui/src/launch/pipes.rs` |
| `romevi-nui/src/launch.rs` (`Options`, `Priority`, `Isolation`, `Host`, `environment`, `Attributes`, `attributes`, `start`) | `romevi-nui/src/launch/start.rs` |
| `romevi-nui/src/main.rs` (module doc, `Arguments`, `arguments`, `clamp`, `main`) | `romevi-nui/src/bin/romevi-nui/main.rs` |
| `romevi-nui/src/main.rs` (`Waker`, `Delegate`, `Clipboard`, `Host`, `Stats`, `sound`, `Host::{run, flush, respond, block, serve, file, tick}`, `prepare_media`) | `romevi-nui/src/bin/romevi-nui/engine.rs` |
| `romevi-nui/src/main.rs` (`Phase`, the heartbeat, `report_panics`, `Host::{handle, publish, read_direct}`, `Read`, `shows`, `take`) | `romevi-nui/src/bin/romevi-nui/turn.rs` |
| `romevi-nui/src/main.rs` (`key`) | `romevi-nui/src/bin/romevi-nui/input.rs` |
| `romevi-api/src/examples.rs` (module doc) | `romevi-api/src/example_check/mod.rs` (the module is `example_check`, re-exported as `romevi_api::examples`: `check-sizes.py` takes a folder named `examples` for Cargo's examples) |
| `romevi-api/src/examples.rs` (`COVERAGE`, `WITHOUT_EXAMPLE`, `Report`) | `romevi-api/src/example_check/report.rs` |
| `romevi-api/src/examples.rs` (what the brief allows: the names' lists, `closest`, `did_you_mean`, `Name`, `name_kind`, `model_like`, `names_platform`) | `romevi-api/src/example_check/brief.rs` |
| `romevi-api/src/examples.rs` (`ClassView`, `Side`, `Natives`, `Index`, `on`, `Entry`, `home_of`, `params_text`, `entries`, `given_names`) | `romevi-api/src/example_check/load.rs` |
| `romevi-api/src/examples.rs` (`Tk`, `Token`, `lex` and the token helpers, `declared`) | `romevi-api/src/example_check/lex.rs` |
| `romevi-api/src/examples.rs` (`Check` and its methods but the natives') | `romevi-api/src/example_check/check.rs` |
| `romevi-api/src/examples.rs` (`Check::{native_global, native_of_player, domain, native_call}`) | `romevi-api/src/example_check/natives.rs` |
| `romevi-api/src/examples.rs` (`check_one`, `check_example`, `check`, `missing`, `required`, `check_all`) | `romevi-api/src/example_check/run.rs` |
| `romevi-api/src/examples.rs` (tests) | `romevi-api/src/example_check/tests.rs` |
| `romevi-api/src/classes.rs` (module doc, `SIDES`, `BASIC`, `Built`, `member_id`, `member_sides`, `pascal`, `camel`) | `romevi-api/src/classes/mod.rs` |
| `romevi-api/src/classes.rs` (`assemble`) | `romevi-api/src/classes/assemble.rs` |
| `romevi-api/src/classes.rs` (`member`, `add_members`) | `romevi-api/src/classes/members.rs` |
| `romevi-api/src/classes.rs` (`check_classes`, `check_signature`, `check_type`, `check_record`) | `romevi-api/src/classes/check.rs` |
| `romevi-api/src/classes.rs` (`type_names`, `tokenize`, `TypeParser`) | `romevi-api/src/classes/types.rs` |
| `romevi-api/src/classes.rs` (tests) | `romevi-api/src/classes/tests.rs` |
| `romevi-api/src/build.rs` (module doc, `SIDES`, `Problems`, `internal`, `Reference`, `build`, `reference`) | `romevi-api/src/build/mod.rs` |
| `romevi-api/src/build.rs` (`id_kinds`) | `romevi-api/src/build/ids.rs` |
| `romevi-api/src/build.rs` (`assemble`, `surface`, `command_params`, `directive_params`, `directive_usage`, `commands`, `directive_default`, `takes_text`) | `romevi-api/src/build/assemble.rs` |
| `romevi-api/src/build.rs` (`events`) | `romevi-api/src/build/events.rs` |
| `romevi-api/src/build.rs` (`settings`, `permissions`) | `romevi-api/src/build/settings.rs` |
| `romevi-api/src/build.rs` (`manifest`) | `romevi-api/src/build/manifest.rs` |
| `romevi-api/src/build.rs` (tests) | `romevi-api/src/build/tests.rs` |
| `romevi-api/src/luals.rs` (module doc) | `romevi-api/src/luals/mod.rs` |
| `romevi-api/src/luals.rs` (`KEYWORDS`, `identifier`, `tidy`, `comment`, `one_line`, `words`, `push_line`, `typed`, `fun_type`) | `romevi-api/src/luals/write.rs` |
| `romevi-api/src/luals.rs` (`new_class`) | `romevi-api/src/luals/class.rs` |
| `romevi-api/src/luals.rs` (`SIDE_TITLES`, `side`, `lua_type`) | `romevi-api/src/luals/side.rs` |
| `romevi-api/src/luals.rs` (`natives`, `new_param_type`, `new_result_type`, `domains`, `native_params`) | `romevi-api/src/luals/natives.rs` |
