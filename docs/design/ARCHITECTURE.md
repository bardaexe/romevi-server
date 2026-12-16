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

Inside `world`: `decisions`, `routing` and `motion` use none of the others; `fights` uses
`decisions`; `entities` uses `routing` and `fights`; `happening` and `views` use `entities`; the
features (`vehicles`, `peds`, `objects`, `streets`, `blasts`, `gameui`, `money`, `buckets`) use
those and never each other (`roster` uses `fights` too, for a player's standing); `sync`,
`mod.rs` and `rules/` (the `World` methods, one file per feature) use all of them. No file under `world/` names
`Mutex`, `RwLock`, `thread`, `mpsc`, `Instant::now`, `SystemTime::now`, `crate::net`, `crate::app`
or `crate::resources`: time is an argument, which also keeps the tests free of real time.

### Locks

The world and its seats sit under one lock, taken only through `hub.world`. While it is held a
thread may take a seat's viewer lock (a sync makes its view under the viewer's own lock after the
world's is let go), the seats' links', the launchers' or the removals' lock, and read the convars
or the permissions; never the other way round. The push streams' lock is never taken under the
world's: `hub.dispatch` runs after it is let go.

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
| `romevi-server`: the type `Shared` | `Hub` (`src/app/hub.rs`) |
| `romevi-server/src/lib.rs`: `Server`, `ServerOptions`, `Closer`, `bind*`, `run`, `set_owner`, `set_permissions` | `src/app/server.rs` (still `romevi_server::{Server, ServerOptions, Closer}`) |
| `romevi-server/src/lib.rs`: `Shared` (now `Hub`), `Requester`, `principals`, `is_admin`, `profile_call`, `playing_accounts`, `requires_*`, `lease_live`, `expire_lobby`, `world_settings`, `features` | `src/app/hub.rs` |
| `romevi-server/src/lib.rs`: `Lobby`, `Seat`, `Handover`, `GRACE` | `src/world/roster.rs` (`Seat<L>`, `Handover`, `GRACE`; `Lobby` is `World<SeatLink>`, the seat's connection side `SeatLink` in `src/app/lobby.rs`) |
| `romevi-server/src/app/hub.rs`: `Requester` | `src/world/roster.rs` (still `app::Requester`) |
| `romevi-server/src/app/lobby.rs`: `Lobby::{connect, pose, despawned, placed, remove, expire, retake, name}` | `src/world/rules/seats.rs` (`World` methods; `placed` takes the time) |
| `romevi-server/src/world/service.rs`: `now` | `src/app/hub.rs` `wall_clock` (the world database is given the time) |
| `Hub::send` | `Hub::dispatch` (`src/app/dispatch.rs`) |
| `romevi-server/src/lib.rs`: `clock`, `sync`, `answer_sync` | `src/app/ops/sync.rs` |
| `romevi-server/src/lib.rs`: `accept` | `src/net/accept.rs` |
| `romevi-server/src/lib.rs`: `Link`, `Links`, `word`, `StreamSlot`, `serve_connection`, `ordinary_end`, `keep_gap`, `refusal`, `MAX_STREAM_WORKERS`, `MIN_REQUEST_GAP`, `bind`, `unbind`, `hang_up`, `seat_of`, `serve_wire`, `serve_stream`, `authenticate` | `src/net/connection.rs` |
| `romevi-server/src/lib.rs`: `Member`, `serve_session`, `unspelled` | `src/net/control/mod.rs` |
| `romevi-server/src/lib.rs`: `signed_in`, `join` | `src/net/control/join.rs` |
| `romevi-server/src/lib.rs`: `resume`, `resume_token`, `seat_by_token` | `src/net/control/resume.rs` |
| `romevi-server/src/lib.rs`: `serve_requests`, `take_push`, `holds_seat`, `request`, `acts_for`, `request_for`, `state`, `encode_state`, `own_packet` | `src/net/control/requests.rs` |
| `romevi-server/src/lib.rs`: `serve_listen`, `serve_pushes`, `push_world`, `WorldSent`, `CLOCK_EVERY` | `src/net/push.rs` |
| `romevi-server/src/lib.rs`: `serve_files`, `files_request`, `blob`, `FilesAnswer`, `FilesOpen` | `src/net/files.rs` |
| `romevi-server/src/lib.rs`: `Load` | `src/net/load.rs` |
| `romevi-server/src/lib.rs`: `MAX_SYNC` | `src/datagrams.rs` |
| `romevi-server/src/lib.rs`: `key_matches` | `src/token.rs` |
| `romevi-server/src/lobby_tests.rs`, `quic_tests.rs`, `stream_tests.rs` | `src/net/tests/lobby.rs`, `quic.rs`, `stream.rs` |
| `romevi-server/src/console.rs`: `Catalog`, `ResourceState`, `State` | `src/app/catalog.rs` (still `romevi_server::console::{Catalog, ResourceState, State}`) |
| `romevi-server/src/world.rs` | `src/world/service.rs` (`crate::world::{Service, Settings, now}` re-exported) |
| `romevi-server/src/resources/host.rs`: `Outgoing` | `src/world/decisions.rs` |
| `romevi-server/src/referee.rs`: `Decisions` | `src/world/decisions.rs` |
| `romevi-server/src/buckets.rs`: `Routing`, `Bucket`, `Clock`, `Lockdown`, `Sky`, `Place` and the clock's constants | `src/world/routing.rs` (`Sky` sits with the routing that uses it, not in `world/buckets/`); their three pure tests `src/world/routing/tests.rs` |
| `romevi-server/src/streets.rs`: `Limits` | `src/entities/limits.rs` (then `src/world/entities/limits.rs`) |
| `romevi-server/src/entities.rs`: `Lifetimes` | `src/entities/limits.rs` (then `src/world/entities/limits.rs`) |
| `romevi-server/src/entities.rs`: module documentation, the constants | `src/world/entities/mod.rs` |
| `romevi-server/src/entities.rs`: `Orphan`, `Origin`, `Refusal`, `Removal`, `Life`, `Pickup`, `Entity`, `Happening`, `is_ped`, `holder` | `src/world/entities/entity.rs` |
| `romevi-server/src/entities.rs`: `Registry`, `newer` and the registry's own methods (`create`, `create_with`, `change`, `remove`, `index`, ...) | `src/world/entities/registry.rs` |
| `romevi-server/src/entities.rs`: `Sat`, `Occupant`, `Registry::{sit_ped, seat_of, sit, may_sit, leave, observe}` | `src/world/entities/seats.rs` |
| `romevi-server/src/entities.rs`: `Load`, `Registry::{simulated_by, hand, report, destroyed, wreck_reported, choose}` | `src/world/entities/simulate.rs` |
| `romevi-server/src/entities.rs`: `Presence`, `Registry::{due, maintain, take_out}` | `src/world/entities/upkeep.rs` |
| `romevi-server/src/entities.rs`: `Placed`, `Nearby`, `cell_of`, `cell`, `distance`, `Registry::{in_cell, near}` | `src/world/entities/grid.rs` |
| `romevi-server/src/entities/limits.rs`, `entities/tests.rs` | `src/world/entities/limits.rs`, `src/world/entities/tests.rs` |
| `romevi-server/src/views.rs`: module documentation, the radii constants | `src/world/views/mod.rs` |
| `romevi-server/src/views.rs`: `radii`, `budget` | `src/world/views/budget.rs` |
| `romevi-server/src/views.rs`: `Candidate`, `candidates` | `src/world/views/candidates.rs` |
| `romevi-server/src/views.rs`: `Viewer`, `Header`, `distance` | `src/world/views/viewer.rs` |
| `romevi-server/src/views.rs`: `mod tests` | `src/world/views/tests.rs` |
| `romevi-server/src/validate.rs` | `src/world/motion.rs` |
| `romevi-server/src/fights.rs`: module documentation, the constants | `src/world/fights/mod.rs` |
| `romevi-server/src/fights.rs`: `History` | `src/world/fights/history.rs` |
| `romevi-server/src/fights.rs`: `Death`, `Standing` | `src/world/fights/standing.rs` |
| `romevi-server/src/fights.rs`: `Zone`, `Owners`, `Owned`, `Rules` | `src/world/fights/rules.rs` |
| `romevi-server/src/fights.rs`: `Refusal`, `Fighter`, `distance`, `rewound`, `Shot`, `judge` | `src/world/fights/shot.rs` |
| `romevi-server/src/fights.rs`: `mod tests` | `src/world/fights/tests.rs` |
| `romevi-server/src/fights/weapons.rs` | `src/world/fights/weapons.rs` |
| `romevi-server/src/referee.rs`: `DAMAGE`, `REFUSED`, `PLAYER_DAMAGED`, `PLAYER_DIED`, `part`, `died` (and their two tests) | `src/world/fights/orders.rs` |
| `romevi-server/src/referee.rs`: `Hub::{rewind_window, shot, judge_shot, set_player_health, reported_death}`, `watchers` | `src/app/ops/fights.rs`; its server tests `src/app/ops/fights/tests.rs` |
| `romevi-server/src/referee.rs`: `Hub::send` | `src/app/dispatch.rs` |
| `romevi-server/src/blasts.rs`: module documentation, the constants, `distance`, `finite`, `path_distance` | `src/world/blasts/mod.rs` |
| `romevi-server/src/blasts.rs`: `Zone`, `Owned`, `Rules` | `src/world/blasts/rules.rs` |
| `romevi-server/src/blasts.rs`: `Flight`, `Fire`, `Burn`, `Exposure`, `Book` and its book-keeping | `src/world/blasts/book.rs` |
| `romevi-server/src/blasts.rs`: `Book::{claim, judge_explosion, judge_launch, expire_flights, judge_fire}` | `src/world/blasts/claims.rs` |
| `romevi-server/src/blasts/kinds.rs` | `src/world/blasts/kinds.rs` |
| `romevi-server/src/blasts/orders.rs`: `EXPLOSION`, `PROJECTILE`, `FIRE`, `REFUSED`, `id_or_zero`, `id_or_null`, `event`, `refuse` | `src/world/blasts/orders.rs` |
| `romevi-server/src/blasts/orders.rs`: `Boom`, `Moment`, `vehicle_claim`, the hub's checks of a claimer | `src/app/ops/blasts/mod.rs` |
| `romevi-server/src/blasts/orders.rs`: `Hub::{blast_claim, explosion_claim, launch_claim, fire_claim, burning_claim, hooks_said}` | `src/app/ops/blasts/claims.rs` |
| `romevi-server/src/blasts/orders.rs`: `Hub::{fire_orders, explode, blast_harm, blast_order, exposure}` | `src/app/ops/blasts/effects.rs` |
| `romevi-server/src/blasts/tests.rs` | the book's tests `src/world/blasts/tests.rs`; the server tests `src/app/ops/blasts/tests.rs` |
| `romevi-server/src/driving.rs`: module documentation, the event names | `src/world/vehicles/mod.rs` |
| `romevi-server/src/driving.rs`: `model_value`, `event`, `seat_order`, `entered` | `src/world/vehicles/events.rs` |
| `romevi-server/src/driving.rs`: `Pending`, `Pending::{player, connection}` | `src/world/vehicles/pending.rs` |
| `romevi-server/src/driving.rs`: `told` | `src/app/ops/happenings.rs` |
| `romevi-server/src/driving.rs`: `Hub::{in_world, seconds, lifetimes, presences, maintain_entities, member_at}` | `src/app/ops/vehicles/mod.rs` |
| `romevi-server/src/driving.rs`: `Pending::{event, refused}`, `Hub::{check, propose, ask_seat, ask, settle, apply, left_vehicle}` | `src/app/ops/vehicles/proposals.rs` |
| `romevi-server/src/driving.rs`: what resources do with entities (`Hub::{create_vehicle, delete_entity, ...}`) | `src/app/ops/vehicles/resources.rs` |
| `romevi-server/src/driving/tests.rs` | `src/app/ops/vehicles/tests.rs` |
| `romevi-server/src/npcs.rs`: module documentation, the event names and limits | `src/world/peds/mod.rs` |
| `romevi-server/src/npcs.rs`: `Relations` | `src/world/peds/relations.rs` |
| `romevi-server/src/npcs.rs`: `shoot`, `fighter`, `invincible`, `Blow`, `source`, `died_event`, `credited` | `src/world/peds/damage.rs` |
| `romevi-server/src/npcs.rs`: `created`, `left_vehicle` | `src/world/peds/events.rs` |
| `romevi-server/src/npcs.rs`: `watchers`, `hurt`, the `impl Hub` (creation, tasks, health, relationship groups) | `src/app/ops/peds.rs` |
| `romevi-server/src/npcs/tests.rs` | `src/app/ops/peds/tests.rs` |
| `romevi-server/src/props.rs`: module documentation | `src/world/objects/mod.rs` |
| `romevi-server/src/props.rs`: the pickups' events and limits, `answer`, `respawned` | `src/world/objects/pickups.rs` |
| `romevi-server/src/props.rs`: `may_take`, `taken`, the `impl Hub` (objects, doors, pickups) | `src/app/ops/objects.rs` |
| `romevi-server/src/props/tests.rs` | `src/app/ops/objects/tests.rs` |
| `romevi-server/src/streets/tests.rs`: the tests over loopback | `src/streets/server_tests.rs` (then `src/app/ops/streets/tests.rs`) |
| `romevi-server/src/streets.rs`: module documentation, the constants, `relevant`, `populate_event` | `src/world/streets/mod.rs` |
| `romevi-server/src/streets.rs`: `Cells`, `reach`, `cells_within` | `src/world/streets/cells.rs` |
| `romevi-server/src/streets.rs`: `Answer`, `settle`, `settle_one` and its steps, `appearance_of`, `appearances`, `Asked`, `with_their_cars` | `src/world/streets/settle.rs` |
| `romevi-server/src/streets.rs`: the `impl Hub` (models kept out, limits, proposals, appearances) | `src/app/ops/streets.rs` |
| `romevi-server/src/streets/tests.rs`: the registry's tests | `src/world/streets/tests.rs` |
| `romevi-server/src/streets/server_tests.rs` | `src/app/ops/streets/tests.rs` |
| `romevi-server/src/streets/load.rs` | `src/app/ops/streets/load.rs` |
| `romevi-server/src/buckets.rs`: module documentation, `DEFAULT_IDLE`, `ZERO_FOLLOWS` | `src/world/buckets/mod.rs` |
| `romevi-server/src/buckets.rs`: the `impl Hub` (players and entities moved, a bucket's settings, a bucket closed) | `src/app/ops/buckets.rs` |
| `romevi-server/src/buckets/tests.rs` | `src/app/ops/buckets/tests.rs` |
| `romevi-server/src/ui.rs`: module documentation, the constants | `src/world/gameui/mod.rs` |
| `romevi-server/src/ui.rs`: `PlayerView`, `EntityView`, `View`, `distance`, `plus`, `target_position` | `src/world/gameui/view.rs` |
| `romevi-server/src/ui.rs`: `PlayerUi`, `Fired`, `DIALOG_ANSWERED`, `Refused`, `Registry` and its book-keeping, the players and resources coming and going, `maintain` | `src/world/gameui/registry.rs` |
| `romevi-server/src/ui.rs`: `Spec`, `Entry`, `Registry::{create, exists, update, enable_for, delete, position_of, shown_to, used, stream}` | `src/world/gameui/interactions.rs` |
| `romevi-server/src/ui.rs`: `Anchor`, `OpenMenu`, the menus' `Registry` methods, `maintain_menu`, `clean_rows` | `src/world/gameui/menus.rs` |
| `romevi-server/src/ui.rs`: `OpenDialog`, `Registry::{ask, answered, close_dialog}` | `src/world/gameui/dialogs.rs` |
| `romevi-server/src/ui.rs`: `Registry::{notify, clear_notices, objective}` | `src/world/gameui/notices.rs` |
| `romevi-server/src/ui/tests.rs` | `src/world/gameui/tests.rs` |
| `romevi-server/src/money.rs`: module documentation, `MAX`, `account_key`, `Proposal`, `dollars` | `src/world/money/mod.rs` |
| `romevi-server/src/money.rs`: `Purse`, `Cause`, `Balances`, `Change`, `Refusal`, `Changed` | `src/world/money/balances.rs` |
| `romevi-server/src/money.rs`: `Settings` | `src/world/money/settings.rs` |
| `romevi-server/src/money.rs`: `WAITING`, `now`, `Store`, `insert`, `storage` | `src/app/ops/money/store.rs` |
| `romevi-server/src/money.rs`: the `impl Hub` (`money`, `money_settings`, `money_seen`, `money_proposed`, `settle_money`) | `src/app/ops/money/mod.rs` |
| `romevi-server/src/money.rs`: `command` | `src/app/ops/money/command.rs` |
| `romevi-server/src/money/tests.rs` | `src/app/ops/money/tests.rs` |
| `romevi-server/src/features.rs` | `src/world/features.rs` |
