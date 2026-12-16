# B-f Resources on the server: behaviour specification

Phase B of the licensing plan (`licensing/PLAN.md`, section 7), package B-f. This document is
what the writer works from, with the tree as the remover left it. Stubs say
`todo!("B-f §<section> <item>")`; the sections below have the same numbers.

## 0. Before you start

### 0.1 Files

`crates/romevi-server/src/`: `resources.rs`, `resources/host.rs`, `resources/storage.rs`,
`resources/entry.rs`, `resources/catalog.rs`, `resources/tests.rs`, `world.rs`, `discovery.rs`,
`datagrams.rs`, `datagrams/tests.rs`; and single helpers in `blasts.rs`, `entities.rs`,
`views.rs`, `npcs/tests.rs`, `blasts/tests.rs`, `money/tests.rs`, `resources/buckets/tests.rs`,
`resources/storage/tests.rs`, `resources/players/{start_tests,tests,money_tests,seat_tests}.rs`,
`resources/entity_tests.rs`.

### 0.2 Items removed

| § | Item |
|---|---|
| 1.1 | `resources.rs` `enum Request`: the requests of the resource service |
| 1.2 | `resources.rs` `struct Service`: the handle to the service |
| 1.3 | `Service::call`, `Service::frame`: a text request with an answer |
| 1.4 | `Service::call_bytes`: a byte request with an answer |
| 1.5 | `Service::listen`: open a player's push stream |
| 1.6 | `send_within`: queue a request, retrying until a deadline |
| 1.7 | `Server::set_resource_list` |
| 1.8 | `Server::set_resources_with_assets`: start the service thread |
| 1.9 | `Server::resource_console_from`: console lines into the service |
| 1.10 | `run`: the service thread's loop |
| 1.11 | `seated` |
| 1.12 | `script_players` |
| 1.13 | `synchronize_connections` |
| 1.14 | `apply`: carry out what the resources asked of the world |
| 2.1 | `host.rs` `struct Host` |
| 2.2 | `enum WorldAction` |
| 2.3-2.5 | `Host::with_starts`, `with_world`, `with_assets`: building a host |
| 2.6 | `Host::players` |
| 2.7 | `Host::connection` |
| 2.8 | `Host::entered` |
| 2.9 | `Host::street_heard` |
| 2.10 | `Host::lifecycle` |
| 2.11 | `Host::frame`: `RESOURCES`, `UI`, `EVENT` |
| 2.12 | `Host::bundle` |
| 2.13 | `Host::flush` |
| 2.14 | `Host::flush_to` |
| 2.15 | `Host::outgoing`: the host's frame step |
| 2.16 | `Host::console` |
| 2.17 | `Host::player_command` |
| 2.18 | `Host::running` |
| 2.19 | `Host::stop_one` |
| 2.20 | `Host::start_one` |
| 2.21 | `Host::reply` |
| 3.1-3.7 | `storage.rs` `open`, `install`, `locked`, `to_lua`, `parameter`, `query`, `deadline` |
| 4.1-4.11 | `entry.rs` `PREPARE_TIME`, `Prepared`, `Pending`, `Entries`, `pose`, `Entries::{remove, prepare, send, acknowledgement, confirm}`, its tests |
| 5.1-5.7 | `catalog.rs` `Bundle`, `load_selected`, `load_with_assets`, `visit`, `load_one`, `read`, `read_limited` |
| 6.1-6.6 | `world.rs` `Service`, `now`, `Service::open`, `seconds_at`, `event_in`, two tests |
| 7.1-7.2 | `discovery.rs` `Shared::public_info`, `Server::set_name` |
| 8.1-8.4 | `datagrams.rs` `Peer` and its `Default`, `start`, `Shared::datagram_answer`; `datagrams/tests.rs` helpers and three tests |
| 9.1-9.7 | `resources/tests.rs` `NEXT`, `Fixture` and its methods and `Drop`, `player`, five tests |
| 10.1-10.4 | three `distance` functions; `at` and two `pose` test helpers; ten test-folder constructors; two `ScriptPlayer` test helpers |

### 0.3 Names and signatures that must stay

The stubs carry them; keep them exactly (owner code and owner tests call them):

- `Service`: `pub(crate) struct Service(mpsc::SyncSender<Request>)`; `pub fn frame(&self, id:
  PlayerId, connection: u64, frame: &str) -> Result<String, Error>`; `fn call_bytes(&self,
  build: impl FnOnce(mpsc::SyncSender<Result<Vec<u8>, Error>>) -> Request) -> Result<Vec<u8>,
  Error>`; `pub fn listen(&self, id: PlayerId, connection: u64, send: mpsc::Sender<Outgoing>)
  -> Result<(), Error>`; `fn send_within(send: &mpsc::SyncSender<Request>, request: Request,
  timeout: Duration) -> bool`. `Request` keeps the variants `Push`, `Events`, `Decide`,
  `Street`, `Money`, `Console`, `Shutdown` with their payloads (built by the surviving
  `Service` methods).
- `Server::set_resource_list(&self, root: PathBuf, database: PathBuf, starts: Vec<String>) ->
  anyhow::Result<()>`; `Server::set_resources_with_assets(&self, root, database, starts, assets:
  Assets) -> anyhow::Result<()>`; `Server::resource_console_from(&self, input: impl
  std::io::BufRead + Send + 'static) -> std::io::Result<()>`; `Server::set_name(&self, name:
  &str) -> Result<(), Error>`.
- `Host`: the constructors `with_starts` and `with_world` (both `#[cfg(test)]`) and
  `with_assets`; `players`, `connection`, `entered`, `street_heard`, `lifecycle`, `frame`,
  `bundle`, `flush`, `outgoing`, `console`, `player_command`, `running`, `stop_one`, `reply`,
  with the signatures of the stubs. The fields of `Host` that surviving code reads (see the
  stub). `WorldAction` with all six variants and their shapes (owner tests match them).
- `storage::open`, `storage::install` (tests call both), and the private helpers that
  `primitives` and `statement` call: `locked`, `to_lua`, `parameter`, `query`, `deadline`.
- `entry::Prepared`, `entry::Entries` with `send(&mut self, id: u64, now: Instant) ->
  Option<Event>`.
- `catalog::Bundle` with its four public fields; `load_selected` (test-only), `load_with_assets`,
  `read`, `read_limited`.
- `world::now() -> u64`; `world::Service` with `open`, `seconds_at`, `event_in`, and a field
  `weather: u32`.
- `Shared::public_info(&self) -> Result<Info, Error>`; `datagrams::Peer` with `Default`;
  `datagrams::start(shared: &Arc<Shared>) -> std::io::Result<()>`;
  `Shared::datagram_answer(&self, member: &Requester, bytes: &[u8], now: Instant) ->
  Result<Vec<Vec<u8>>, Error>`.
- Test helpers: `resources::tests::{Fixture, player}` with the stubs' signatures (32 tests use
  `Fixture`, others `player`; `ui_tests.rs` imports both); the helpers of §10.

### 0.4 What surrounds these items

- `romevi_session::Error` is the error players and tests see; its `code()` is the word sent as
  `ERROR <code>`. This package uses `Error::Resource`, `Error::Key`, `Error::BadFrame`,
  `Error::Rate`, `Error::Launcher`.
- Logging: the crate's macros `info!`, `warn!`, `error!`, `debug!` take a topic and a format
  (`info!("resource", "{name} started")`). Every log line quoted below is kept word for word:
  owners read them and some are quoted in `docs/HOSTING.md` and `docs/site/`.
- The script runtime (`romevi_script::Runtime`) runs the resources. What its methods do is the
  runtime's business (package B-g); here they are called by name.
- `resources/players.rs` (owner) keeps the API's view of players: `players::left`, `leaving`,
  `joining`, `reconnected`, `spawned`, `despawned`, `kicked`, `fire`, `street_heard`, `street`,
  `orders`, `money_changed`, `rule`, `reply`, `stopped`. `resources/ui_api.rs` (owner) keeps the
  UI registry (`ui_api::lock`). `Host`'s surviving methods (`in_world`, `name`, `enqueue`,
  `pull`, `push`, `send`, `has_page`, `publish_pages`, `listen`, `ui_refresh`, `ui_report`,
  `ui_outgoing`, `ui_maintain`, `publish_presence`, `presence`, `category`, `start_many`,
  `decision`, `money_command`, `resource_command`, `stopped`, `moderate`, `money_changes`,
  `money_asked`, `start_loaded`, `stop_all`, `states`) and the free functions `warn_duplicates`,
  `describe`, `command_object` stay: use them.
- The owner's documentation of this behaviour: `docs/HOSTING.md` ("What the server does and what
  resources do", the resources folder, the console), `docs/site/owners/console.md`,
  `docs/site/owners/resources.md`, `docs/site/developers/players.md` (spawning),
  `docs/site/developers/storage.md` and `docs/design/SCRIPT-API.md` §3.18-3.19 (`Storage`,
  `Database`), `docs/design/GAME-NETWORK.md`.
- Constants used below, with their values: `romevi_session::FRAME_LIMIT` = 8192 bytes;
  `resource::MAX_EVENTS_PER_SECOND` = 20; `resource::MAX_PENDING` = 32 (events waiting for one
  player); `resource::MAX_FILE` = 1 MiB; `resource::MAX_RESOURCES` = 64;
  `resource::ui::MAX_FILE` = 16 MiB; `resource::ui::MAX_DOWNLOAD` = 256 MiB;
  `push::MAX_EVENTS` = 64 (event tokens per push frame); `packet::MAX_PACKET` = 256 KiB;
  `datagram::CHUNK` = 1000; `datagram::MAX_PARTS` = 9; `crate::validate::HEIGHT` = -1000.0 to
  10000.0; `crate::MAX_SYNC` (lib.rs).

Where this document says "the writer chooses", any structure is fine.

---

## 1. `resources.rs`: the resource service

The resources (Lua, and their SQLite database) live on one thread of their own, the
**resource service**. Everything else talks to it through a bounded queue of requests. A caller
never blocks the thread and never waits for long.

### 1.1 `Request`

The requests the service takes. The variants kept by the stub, built by surviving code:

| Variant | Payload | Meaning |
|---|---|---|
| `Push` | player id, connection number, bytes, answer channel (`Result<Vec<u8>, Error>`) | `PUSH`: packets from a player's game |
| `Events` | list of (source player id, `Event`) | what the server tells resources on its own |
| `Decide` | `crate::driving::Pending` | a decision resources may refuse |
| `Street` | `crate::streets::Asked` | a game's street proposals |
| `Money` | `crate::money::Proposal` | a change a game made to its own money |
| `Console` | line | a console line |
| `Shutdown` | answer channel `()` | stop every resource, then answer |

The writer adds what §1.3 and §1.5 need: a text request from a player (player id, connection
number, frame text, answer channel `Result<String, Error>`) and the opening of a push stream
(player id, connection number, `mpsc::Sender<Outgoing>`).

### 1.2 `Service`

`pub(crate) struct Service(mpsc::SyncSender<Request>)`: the sending side of the service's
queue. `Shared::resources` (a `OnceLock<Service>`) holds it once the service runs.

### 1.3 `Service::call` and `Service::frame`

`frame(id, connection, text)` asks the service to answer a player's text request (`RESOURCES`,
`EVENT`, `UI`) on behalf of the seat `id` held by connection `connection`.

- The request is queued **without waiting**: when the queue is full or the service is gone, the
  answer is `Err(Error::Resource)` at once.
- The caller then waits for the answer **at most 2 seconds**; no answer in time (or the service
  dropped the channel) is `Err(Error::Resource)`.
- Otherwise the answer is what the service returned (§1.10).

`call` was the shared helper for this; the writer chooses whether to keep one.

### 1.4 `Service::call_bytes`

As §1.3, for requests whose answer is bytes: build the request with a fresh one-slot answer
channel, queue it without waiting (full or gone: `Error::Resource`), wait at most 2 seconds
(`Error::Resource` when nothing comes), return the answer. The surviving `push` uses it.

### 1.5 `Service::listen`

Queue the opening of player `id`'s push stream on `connection`, with the channel `send` the
stream reads from. No answer is awaited. Full queue or service gone: `Err(Error::Resource)`.
What the service does with it: §1.10 and §2.13.

### 1.6 `send_within`

Queue `request` on `send`, trying again until `timeout` has passed: true once queued; false
when the service is gone (at once) or the queue stayed full until the deadline. Between tries
it sleeps 5 ms (the service empties its queue every few milliseconds). The surviving `shutdown`
uses it.

### 1.7 `Server::set_resource_list`

As §1.8 with no portal assets (an empty `Assets`). Called by the program
(`bin/romevi-server.rs` through §1.8), tests and `examples/push-latency.rs`.

### 1.8 `Server::set_resources_with_assets`

Starts the resource service for this server, once.

- When a service is already set: `Err` with the text `resource host already configured`.
- The request queue holds **128** requests.
- A thread named **`romevi-resources`** builds the host (`Host::with_assets(root, database,
  starts, assets, Some(weak server))`) and reports the outcome to the caller through a one-slot
  channel; on success it then runs the loop of §1.10 (only if the caller is still there to hear
  the report). When the host could not be built and the caller is gone, the thread logs
  `error!("resource", "the resource host stopped during startup")`.
- The caller waits for that report: the thread ended without one → `Err` with the text
  `resource worker stopped during startup`; the host's error → that error. A failure to spawn the
  thread is returned as is.
- Then the service is stored in `Shared::resources`; if one appeared meanwhile:
  `resource host already configured`.
- The thread holds the server only weakly: it ends when the server is dropped.

### 1.9 `Server::resource_console_from`

Reads console commands from `input`, one per line, on a thread named **`romevi-console`**, and
queues each line as a console request. When no service runs, it does nothing and returns
`Ok(())`. Each line is queued **waiting for room** (a console line is never dropped). The thread
ends when the input ends, when the service is gone (queueing fails), or when reading fails; a
read error is logged `error!("server", "reading console input failed: {error}")`. A failure to
spawn the thread is returned. The network tests drive the console this way
(`tests/*_network.rs`).

### 1.10 `run`: the service loop

The loop runs until the server is dropped or the request queue's last sender is gone. Each
**turn**:

1. **Console catalog.** When it was never published, or 2 seconds have passed since, or a console
   line was handled in the previous turn: publish what the console completes and lists (the
   surviving `publish(&server, &host)`).
2. **Players.** Lock the lobby (a poisoned lock is taken over), let it expire seats
   (`lobby.expire(Instant::now())`), take the players as resources see them (§1.12), unlock, and
   hand them to the host (`Host::players`). Then synchronise connections (§1.13).
3. **Routing buckets** nobody was in for the owner's idle time close:
   `server.close_idle_buckets(now)`.
4. **Tick** the runtime: `host.runtime.tick(elapsed since the loop started, 5 ms budget)`.
5. **Profiles.** For each answer the portal gave to `GetPlayerProfile`
   (`server.profiles.take_done()`): when it says the portal was unreachable,
   `runtime.profile_unreachable(player, id, why)`; otherwise
   `runtime.profile_result(player, id, &profile)`.
6. **Requests.** Wait at most **10 ms** for one request; then take up to **31** more that are
   already there, without waiting (at most 32 a turn). A disconnected queue ends the loop.
7. For **each request**, in order: first read the players again (without expiring) and hand them
   to the host, and synchronise connections again (a `JOIN` or `RESUME` may have happened while
   the thread waited); then handle it:
   - **Text request** (§1.3): when the seat `id` exists, is held by that connection and has not
     left: `host.connection(id, connection)`, then the answer is `host.frame(id, text)`.
     Otherwise the answer is `Err(Error::Key)`. If the caller stopped waiting (sending the answer
     fails): `debug!("resource", "a player's request timed out before its answer")`.
   - **Push stream** (§1.5): only when that connection holds the seat (§1.11):
     `host.connection(id, connection)` and `host.listen(id, connection, sender)`. Otherwise the
     sender is dropped, which ends the stream at once.
   - **Events**: for each (source, event), in order: `host.lifecycle(&event, source)`, then
     `buckets::hooks(&mut host.runtime, &event)`, then the entity classes' hooks
     (`entity_hooks.told(&mut host.runtime, Some(&server), &event, source)`). One
     `entity_api::EntityHooks` value lives as long as the loop (created when it starts).
   - **Decide**: `allowed = entity_hooks.asked(&mut host.runtime, Some(&server),
     &pending.event(), pending.player().get())`; then `server.settle(pending, !allowed)`.
   - **Street**: the references refused start empty; only when a resource hears the streets
     (`host.street_heard()`), for each (reference, event) of `server.street_events(&asked)`:
     refused when `host.street(&event, asked.player.get())` is true. Then
     `server.settle_street(asked, &refused)` (a `BTreeSet<u32>`).
   - **Money**: `allowed = host.money_asked(&proposal)`; `server.settle_money(proposal,
     !allowed)` (its result is not used).
   - **Push** (`PUSH`): when that connection holds the seat: `host.connection(id, connection)`
     and the answer is `host.push(id, &bytes)` (success answers an empty byte list); otherwise
     `Err(Error::Key)`. If the caller stopped waiting: `debug!("nui", "a player's packet timed
     out before its answer")`.
   - **Console**: `host.console(&line)`. On an error: when it is a script error whose
     `romevi_script::refusal` gives a usage text, `warn!("command", "{usage}")`; otherwise
     `error!("command", "{line}: {error:#}")`. Then the catalog is published on the next turn.
   - **Shutdown**: `host.stop_all()`, publish the catalog, answer `()` (an answer nobody hears is
     ignored).
   - After each request: carry out the host's actions (§1.14).
8. After the requests: the UI registry's step (`host.ui_maintain(Instant::now())`), then §1.14
   once more. The thread holds the server strongly only within a turn.

Timing and order that callers rely on: answers to text requests and pushes come within the same
turn as the request; the players a request sees include every `JOIN` and `RESUME` that happened
before it was handled; what the resources sent in a turn is handed to the push streams at the
end of §1.14 in that same turn.

### 1.11 `seated`

Whether connection `connection` holds player `id`'s seat and the seat has not left. A poisoned
lobby lock counts as no.

### 1.12 `script_players`

The players as resources see them (`romevi_script::ScriptPlayer`), from the lobby: every lobby
player whose seat exists and has not left, in the lobby's order of players, with:

| Field | Value |
|---|---|
| `id` | the player id |
| `name` | the player's name |
| `identifier` | `romevi:<profile id>` when the seat has a ROME VI profile, else none |
| `coords` | the position of the player's last accepted pose, when there is one |
| `dead` | when there is a pose: dead when the seat's standing says dead, or the pose's action has `romevi_session::action::DEAD`, or the pose's combat state has health 0; none without a pose |
| `health` | when the pose carries a combat state: the seat's standing health (`seat.standing.health().0`); else none |
| `admin` | `server.is_admin(id, seat)` |
| `account` | the seat's portal account, when signed in |

### 1.13 `synchronize_connections`

For every seat that has not left and has a connection (number not 0): tell the host its
connection (`host.connection(id, connection)`) and whether its game is in free roam in the
current world (`host.in_world(id, seat.loaded == Some(lobby.world_epoch))`). A poisoned lobby
lock: nothing.

### 1.14 `apply`: carrying out what resources asked

Takes the host's actions (`host.outgoing()`, §2.15) and carries them out, in order:

1. Under the lobby lock (poison taken over), each action:
   - `Moderate(command)`: kept for step 3.
   - `Enter { player, connection, prepared }` (a game confirmed a spawn): refused, in this order
     of checks, when: the seat is gone (`they left`); the seat has left or another connection
     holds it now (`their game reconnected`); the seat has no ROME VI profile (`they are not
     signed in with a ROME VI profile`); the seat's game is not in free roam in the current
     world (`their game answered before it was in free roam`). A refusal logs
     `warn!("player", "{name} · #{player} was not spawned: {why}")` with `name` from
     `lobby.name(id)`, and the action is dropped. Otherwise, when the seat is not yet spawned:
     the movement check must authorise a teleport to the spawn's pose now
     (`seat.motion.authorize_teleport(spawn, Instant::now())`); refused →
     `warn!("player", "{name} · #{player} was not spawned: the movement check refused the
     place")` and the action is dropped; allowed → the seat is spawned, its standing is reset to
     alive with full health (`seat.standing.respawn()`), and the lobby player's motion becomes
     sequence 0 with the spawn pose. Spawned already or just now, the confirmation is kept for
     step 4.
   - `Despawn(id)`: the seat is no longer spawned and its movement check starts over
     (`seat.motion.restart()`); the lobby player's motion is cleared.
   - `Fight(resource, rule)`: `server.rules` (when its lock is available) `.change(&resource,
     rule)`.
   - `Blast(resource, blast)`: kept for step 2 (the blast referee locks the lobby itself).
   - `Teleport(id, coords)`: a pose at `coords` with heading 0 (invalid coordinates: dropped);
     the seat's movement check must authorise the teleport now (no seat or refused: dropped);
     then, when the lobby player has a motion, its pose becomes the new one.
2. With the lobby free: each kept blast, in order: `server.blast_order(&resource, blast)`.
3. Each kept moderation command, in order: `server.moderate(command)`; its message goes to the
   command's source with `host.reply(source, &message)`. On an error:
   `warn!("admin", "moderation failed: {error:#}")` and the source is told
   `Moderation failed; check the target and server console.`
4. Each kept confirmation: `host.entered(player, &prepared)`.
5. `host.flush()`: what the resources sent goes to the push streams now.

Tests: `lobby_tests.rs` `a_spawn_ordered_at_join_reaches_a_game_that_reaches_free_roam_later`,
`only_games_in_free_roam_enter_the_world_and_stuck_ones_are_removed`; `console.rs` tests that
start a service; `resources/buckets/tests.rs` (the closer resource on the real service);
`tests/functions_network.rs`, `tests/natives_network.rs`, `tests/nui_network.rs` (requests,
pushes, streams and console over QUIC). New test (§1.10, §1.14): a server with a resource that
spawns each joining player (`player:Spawn`) and logs `Player.OnSpawned`; a game joins over
loopback, reports free roam, receives `romevi:spawn` on its push stream, answers
`romevi:spawned` with the token; check that the lobby seat is spawned and the stream then
carries `romevi:playerSpawned`; then a second game answering with the first one's token is
refused.

---

## 2. `resources/host.rs`: the resource host

The host owns the runtime and everything the server keeps per player for the resources. It is
used only on the service thread (and directly by tests).

### 2.1 `Host`

Fields the surviving code reads, with their meaning (keep names, types and visibility as in the
stub): `world` (the server, weakly; none in tests without one), `entries` (pending spawns, §4),
`actions` (world actions waiting for `outgoing`), `runtime`, `bundles` (the resources started,
in start order, dependencies first; a resource that stopped stays in the list until it is
started again or a refresh replaces the list), `queues` (per known player, the events waiting
for their game, oldest first, at most `resource::MAX_PENDING`), `players` (the players by id, as
last handed over), `root` (the resources folder), `starts` (the start list, as configured and
then changed by console starts and stops), `assets` (portal assets), `failed` (resources that
did not load or start, and why), `presence`, `packets`, `pushes`, `reports`, `published`,
`listeners` (per player: the connection a push stream was opened on, and its sender),
`in_world`, `book`, `ui`, `ui_maintained`, and, in tests, `printed` (what the resources printed,
as `(resource, message)`).

The writer adds what removed code needs: at least the connection number last seen for each
player, and each player's `EVENT` rate window.

### 2.2 `WorldAction`

What the host asks of the world, taken by §1.14. The variants and shapes are fixed by owner
tests: `Moderate(crate::moderation::Command)`; `Enter { player: u64, connection: u64, prepared:
entry::Prepared }` (a game confirmed its spawn; `connection` is the connection the confirmation
came on, 0 when none was recorded); `Despawn(u64)` (hide the player until spawned again);
`Teleport(u64, [f32; 3])`; `Fight(String, romevi_script::FightRule)` (a fight rule and the
resource that set it); `Blast(String, romevi_script::Blast)` (an explosion, projectile or fire
rule or order, and the resource that gave it).

### 2.3 `Host::with_starts` (tests)

`with_world(root, database, starts, None)`.

### 2.4 `Host::with_world` (tests)

`with_assets(root, database, starts, no assets, world)`.

### 2.5 `Host::with_assets`

Builds a host and starts what the start list names.

1. Warn about resource folders that share a name (`warn_duplicates(&root)`).
2. Load the start list (§5.3) with the assets.
3. A new runtime. With a server: the runtime reads the server's variables and permissions
   (`runtime.use_convars(Arc::clone(&shared.convars))`,
   `runtime.use_permissions(Arc::clone(&shared.permissions))`).
4. Open the resource database at `database` (§3.1) and install the server's primitives in the
   runtime (§3.2) with the world. **This is the only error the constructor returns**: a database
   that cannot be opened.
5. A new players book (`players::Players::default()`) installed with
   `players::install(&mut runtime, Arc::clone(&book), world.clone())`; a new UI state
   (`ui_api::Ui::default()`) installed with `ui_api::install(&mut runtime, Arc::clone(&ui),
   world.clone())`. Everything is installed before any resource starts, so scripts see it from
   their first line.
6. Every other field empty.
7. Start what loaded (the surviving `start_loaded`): dependencies first; a resource that fails to
   start, or whose dependency did, is put in `failed` and left out; the rest start.

A missing resources folder is not an error: the start list's names fail to load and the host
runs without them.

Tests: `resources/tests.rs` `a_broken_resource_is_flagged_and_left_out_while_the_rest_run`,
`a_resource_that_does_not_start_says_what_is_wrong_and_where`,
`two_folders_of_one_name_are_refused_naming_both`, and the rewritten §9.7 tests.

### 2.6 `Host::players`

Hands the host the players now on the server (§1.12). Called every turn and before every request.

1. Players who are no longer in the list (**leaving**): first, while resources still know them,
   the UI registry is told each left (`ui_api::lock(&self.ui).registry.left(id)`), and what the
   registry wants sent or fired is handled (`ui_outgoing()`). This happens only when someone
   left.
2. The runtime gets the new list (`runtime.set_players(&players)`).
3. For each leaving player, in id order: `runtime.player_left(id)`; their report rate is
   forgotten; the reason is `kicked` when `players::left(&self.book, id)` says they were kicked,
   else `disconnected`; resources hear it with `players::leaving(&mut runtime, &their last
   ScriptPlayer, reason)`; then everything kept for them goes: their event queue, `EVENT` rate,
   packets, push rate, pending spawn, connection, push stream and free-roam mark.
4. The host's players become the new list **before** the joining handlers run (a handler may
   run in-game functions for the player).
5. Each new player, in id order: an empty event queue; `runtime.player_joined(id)`;
   `players::joining(&mut runtime, id)`.

Players present before and after keep everything; their data is replaced by the new list's.

Tests: `players/tests.rs` `players_are_one_object_each_found_by_id_and_account_and_heard_joining_and_leaving`,
`a_player_kicked_leaves_as_kicked_and_one_whose_game_reconnected_stays_the_same_player`;
`resources/tests.rs` `the_presence_resources_set_is_handed_to_the_leases_per_player`;
`players/start_tests.rs`.

### 2.7 `Host::connection`

Records which connection holds player `source`'s seat. When a connection was recorded before and
this one differs, the player's game **reconnected**:

- `debug!("resource", "player {source}'s game reconnected: what waited for the old one is
  dropped")`;
- dropped: their pending spawn, their free-roam mark, the events waiting (the queue stays, empty),
  their `EVENT` rate, packets, push rate and report rate;
- their in-game functions' runs are void: `runtime.player_left(source)`;
  `players::reconnected(&self.book, source)`; the UI registry is told
  (`registry.reconnected(source)`);
- when the player is known, resources hear them leave with the reason `reconnected`
  (`players::leaving`), then join again (`runtime.player_joined(source)`,
  `players::joining(&mut runtime, source)`).

The first connection, or the same one again, is only recorded. The push stream is not touched
here: §2.13 drops a stream of an older connection.

Tests: `players/tests.rs` `a_player_kicked_leaves_as_kicked_and_one_whose_game_reconnected_stays_the_same_player`;
`resources/tests.rs` `after_a_refresh_a_connected_player_s_game_has_the_in_game_functions_before_their_runs`,
`a_run_a_game_lacks_the_function_of_is_sent_again_once`.

### 2.8 `Host::entered`

The world took player `source`'s confirmed spawn (§1.14). When the pending spawn confirms
(`entries.confirm(source, prepared)`, §4.10) and gives the event `romevi:playerSpawned`:

- `info!("player", "{name} spawned at {x:.1}, {y:.1}, {z:.1} · #{source}")` with the spawn's
  position and the player's name (`self.name(source)`);
- `players::spawned(&self.book, source)`;
- the event is queued for the player's game (`enqueue`) and resources hear it
  (§2.10 with that event).

A confirmation that does not match does nothing. Calling it again with the same `prepared`
repeats all of it (a game that confirms again, after the server reset its weapon and armour,
gets them again: `players/tests.rs` `players_are_spawned_moved_armed_and_heard_spawning`).

### 2.9 `Host::street_heard`

Whether a resource hears the streets' proposals: `players::street_heard(&self.runtime)`.

### 2.10 `Host::lifecycle`

What the server tells resources about `source` (`romevi:playerDamaged`, `romevi:playerSpawned`
...), as the API's hooks: `players::fire(&mut self.runtime, &self.book, event, source)`.

### 2.11 `Host::frame`

Answers a player's text request. The words are separated by whitespace.

| Request | Answer |
|---|---|
| `RESOURCES` (nothing after it) | `RESOURCES <n>` then, for each started bundle that is running, in bundle order, ` <name>:<version hash>`. Longer than `FRAME_LIMIT`: `Err(Error::Resource)` |
| `UI <name>` (exactly one word after) | the bundle (§2.12; its errors pass); `UI <size> <hash>` from its page (`Ui::frame`), or `UI 0 -` when it has none. A missing or extra word: `Err(Error::BadFrame)` |
| `EVENT <name> <payload>` | see below |
| anything else (also `FILES`, `FETCH`, `RESOURCES x`) | `Err(Error::BadFrame)` |

`EVENT <name> <payload>`: a missing word is `BadFrame`; the event is decoded with
`Event::from_request(name, payload)` (its error passes); an extra word, or a sender who is not a
known player, is `BadFrame`. Then the **rate**: at most `MAX_EVENTS_PER_SECOND` (20) events per
player in any 1-second window (a sliding window of the times accepted; times 1 second old or
more drop out); over it: `Err(Error::Rate)`, and that event is not counted. Every event within
the rate is counted, **also one refused afterwards** (a test relies on this: 20 refused names,
then the 21st is `Rate`). Then only the framework's own answer is taken: the event named
`romevi:spawned` (`entry::SPAWNED`): its arguments must match the player's sent spawn
(`entries.acknowledgement(source, &args, now)`, §4.9), else `Err(Error::Resource)`; when they do,
the action `Enter { player: source, connection: the connection recorded for the player (0 if
none), prepared }` is queued and the answer is `OK`. Any other event name: `Err(Error::BadFrame)`
(a resource's code never runs in a game; resources do not hear games' events).

Tests: `resources/tests.rs` `a_resource_s_scripts_and_files_stay_on_the_server`,
`a_resource_spawns_players_and_the_server_shows_them_once_their_game_confirms`,
`a_broken_resource_is_flagged_and_left_out_while_the_rest_run`; §9.7.

### 2.12 `Host::bundle`

The running bundle called `name`: the name must be well formed
(`resource::validate_name`, whose error is `BadFrame`); a name that is not running, or has no
bundle, is `Err(Error::Resource)`.

### 2.13 `Host::flush`

Hands every open push stream what waits for its player. For each listener: when a connection is
recorded for the player and it is not the one the stream was opened on, the stream is dropped
(the seat was taken back on another connection). Otherwise §2.14; when the stream is gone
(sending fails), it is dropped. Called after every turn's actions (§1.14) and when a stream opens
(the surviving `listen`).

### 2.14 `Host::flush_to`

Sends what waits for player `id` to its stream `to`; false when the stream is gone.

1. **Events**: every event in the player's queue leaves it, oldest first, as its token
   (`Event::token`; an event without one is dropped). The tokens go in `Outgoing::Events`
   batches. A batch is what a push frame `EVENTS <token> <token> ...` can carry: the word
   `EVENTS` plus, for each token, a space and the token, at most `FRAME_LIMIT` bytes, and at most
   `push::MAX_EVENTS` (64) tokens. An event whose token alone does not fit a frame is dropped:
   `warn!("event", "an event for player {id} is too large to send; it was dropped")`.
2. **Packets**: then, as long as packets wait, send the next frame's worth
   (`self.pull(id)`) as `Outgoing::Packets`.

Each event is sent once. Tests: §9.7 `events_are_rate_limited_queued_once_and_frame_bounded`.

### 2.15 `Host::outgoing`: the frame step

Runs what the resources produced since the last call, and returns the world actions for §1.14
(the actions queued meanwhile, by `frame` and `moderate`, come first).

**Bounded chains.** At most **16 passes** per call. Each pass: handle the UI registry's output
(`ui_outgoing()`), drain the runtime (`runtime.drain()`), take the players book's orders
(`players::orders(&self.book)`) and the balances that changed (`money_changes()`). When all three
are empty, stop. Otherwise, in this order: each change of money is told to resources
(`players::money_changed(&mut runtime, player, &changed)`); each order is queued for its
player's game (`enqueue`); then each drained item:

| Item (`romevi_script::Outbound`) | What happens |
|---|---|
| `Drop { player, reason }` | Needs a recorded, non-zero connection for the player, else `warn!("script", "DropPlayer({player}) did nothing: no player {player} is connected")`. The reason is `reason`, or `Removed by a server resource.` when empty, checked with `crate::accounts::moderation::Reason::parse`; a valid one: `players::kicked(&book, player)` and the action `Moderate` with a command from source 0, connection 0, action `Remove { target: player, connection, removal: Kick, reason }`. Invalid: `warn!("script", "a resource tried to drop a player with an invalid reason")` |
| `Teleport { player, coords }` | The event `romevi:teleport` (`TELEPORT`) with the argument `[x, y, z]` is queued for the player; when it could be (the player is known), the action `Teleport(player, coords)`; else `warn!("script", "SetEntityCoords({player}) did nothing: no player {player} is on the server")` |
| `Spawn { player, position, heading }` | Always first: the action `Despawn(player)` and `players::despawned(&book, player)`. The place must be a spawn (§4.5), else `warn!("script", "spawn refused: player {player} is not placed on the map")`; the player must have a queue, else `warn!("script", "spawn refused: no player {player} is on the server")`; the spawn is prepared (§4.7), an error logs `warn!("script", "spawn refused: {code}")` with the error's `code()`. When the player's game is in free roam (`in_world`) the spawn is sent now (§4.8): `info!("player", "{name} spawn ordered at {x:.1}, {y:.1}, {z:.1} · #{player}")` and the event is queued; otherwise it waits (the surviving `in_world` sends it later): `info!("player", "{name} spawn ordered at {x:.1}, {y:.1}, {z:.1} · sent once in free roam · #{player}")` |
| `Despawn { player }` | `players::despawned`, the pending spawn is dropped, the action `Despawn(player)` |
| `Fight { resource, rule }` | Only from a running resource (one that stopped, in its stop handler, is not taken): `players::rule(&book, &resource, &rule)` and the action `Fight` |
| `Blast { resource, blast }` | The action `Blast` when the blast is an order (`Blast::Explode` or `Blast::Ignite`) or the resource is running |
| `NuiMessage { target, resource, data }` | When the resource has a page (`has_page(&resource, "SendNUIMessage")`): `send(target, ToClient::NuiMessage { resource, data })` |
| `NuiFocus { target, resource, focus, cursor }` | When `has_page(&resource, "SetNuiFocus")`: `send(target, ToClient::NuiFocus { .. })` |
| `Native { target, id, hash, args, resource }` | `send(target, ToClient::Native { id, name, args, resource: Some(resource) })` with `name` = `0x` and the hash as 16 upper-case hex digits (the game looks a native up by hash) |
| `NuiReply { player, id, status, body }` | `send(player, ToClient::NuiReply { id, status, body })` (a player id that does not fit `i64` is dropped, here and below) |
| `Command { resource, line, player: None }` | `resource_command(&resource, &line)` |
| `Command { line, player: Some(p), .. }` | when `p` is a known player: `player_command(p, "/" + line)` (what a player typed into a page) |
| `Reply { player, text, .. }` | when `player` is 0 or known: `reply(player, &text)` |
| `Log { resource, message }` | `info!("script", "{resource} · {message}")`; in tests also pushed to `printed` |
| `Debug { resource, message }` | `debug!("script", "{resource} · {message}")` |
| `Define { target, resource, function }` | `send(target, ToClient::Define { resource, function })` |
| `Forget { resource }` | `send(-1, ToClient::Forget { resource })` (every player) |
| `Run { player, resource, task, function, args }` | `ToClient::Run { .. }`; when the player id fits and the packet encodes: `send`; else the run fails: `runtime.function_failed(player, task, "the arguments are too large: at most 256 KiB as JSON")` (the number is `packet::MAX_PACKET / 1024`) |
| `Send { player, resource, task, data }` | `send(player, ToClient::Send { resource, task, data })` |
| `Cancel { player, resource, task }` | `send(player, ToClient::Cancel { resource, task })` |
| `Profile { player, id, fields, .. }` | With a server: `shared.profile_call(player, id, fields)`; without one: answered at once with an empty map (`runtime.profile_result(player, id, &Map::new())`) |

After the passes: each runtime error is logged `error!("script", "{error}")` and cleared; each
hook the runtime registered is logged (`runtime.hooks()`; for a command:
`debug!("hook", "{resource} registered command {name}")`); the presence and the pages are
published (`publish_presence()`, `publish_pages()`). Then the actions are returned.

Tests: nearly every test of `resources/tests.rs`, `resources/players/*`, `resources/ui_tests.rs`,
`resources/entity_tests.rs`, `resources/storage/tests.rs`, `resources/examples_tests.rs`.

### 2.16 `Host::console`

Runs one console line (also what a resource forwards, §2.15 `resource_command`).

1. A moderation command (`crate::moderation::parse(line, 0, &connections)` gives one): a parse
   error becomes the error (its text); a command is queued with the surviving `moderate`.
2. `start`, `stop`, `restart` or `ensure` followed by exactly one word that is a category
   (`catalog::is_category`): the surviving `category(command, category)`.
3. `stop <name>`: §2.19. `start <name>`: §2.20. `restart <name>`: §2.19 then §2.20 (an error
   in the first ends it). `ensure <name>`: when running, §2.19; then §2.20.
4. `refresh`: `info!("resource", "refreshing: every resource restarts from its files")`; warn
   about duplicate folders; load the start list again (§5.3, with the assets); stop every running
   bundle, the last started first: `runtime.stop(name)` (an error ends the command), then the
   surviving `stopped(name)` and `debug!("resource", "{name} stopped")`; then start what loaded
   (`start_loaded`, which replaces `failed`). The players stay: for each known player
   `runtime.player_joined(id)`. `Player.OnJoining` is not fired again.
5. Anything else: a resource's command, run as the console with every right
   (`runtime.command(0, line, true)`; its error passes), then `info!("command", "console ran
   {line}")`.

Tests: `resources/tests.rs` `category_folders_hold_resources_and_start_together`,
`resources_run_commands_and_change_aces_only_as_their_aces_allow`,
`a_broken_resource_is_flagged_and_left_out_while_the_rest_run`;
`players/start_tests.rs` `a_resource_started_while_players_are_here_sees_them_at_its_top_level`;
§9.7.

### 2.17 `Host::player_command`

A command line (`/kick 3`) run by player `source`. The ACE object guarding it is
`command_object(command)` (`command.<first word without '/', lower case>`). The principals are
the player's (`ace::player_principals(player)`; none for an unknown player). The decision is
`self.decision(&principals, &object)`; the player is **authorised** when it is `Some(true)`.

1. `command.money`: the surviving `money_command(source, command, authorised)`; done.
2. A moderation command (`crate::moderation::parse(command, source, &connections)` gives one):
   not authorised → the player is told `NOT_PERMITTED` (`Command unavailable or not
   permitted.`); authorised → a command is queued (`moderate`), a parse error is told to the
   player as its text. Done.
3. An ACE that denies it (`Some(false)`): `debug!("command", "{who} · #{source} ran {command}:
   an ACE denies {object}")`, the player is told `NOT_PERMITTED`. Done. (`who` is the player's
   name, or `player {source}`.)
4. Otherwise `runtime.command(source, command, authorised)`: success →
   `info!("command", "{who} · #{source} ran {command}")`. An error with a usage text
   (`romevi_script::refusal`) → `debug!("command", "{who} · #{source} ran {command}: {usage}")`
   and the player is told the usage; any other error →
   `debug!("command", "{who} · #{source} ran {command}: refused ({error})")` and the player is
   told `NOT_PERMITTED`.

"Told" is §2.21. Tests: `resources/tests.rs`
`only_admins_run_restricted_commands_and_every_player_gets_an_answer`,
`what_a_command_returns_reaches_the_player_through_command_on_reply`,
`a_server_script_runs_a_command_as_the_player_who_typed_it`; `players/money_tests.rs`.

### 2.18 `Host::running`

Whether the runtime runs a resource called `name` (`runtime.names()`).

### 2.19 `Host::stop_one`

Stops one resource. Errors, with these texts:

- not running: `{name} is not running (`resources` lists what runs)`
- a running bundle depends on it (the first in bundle order): `{dependant} depends on {name};
  stop it first`
- the runtime's error stopping it passes.

Then `stopped(name)` (its entities leave the world, the UI and players book forget it) and
`info!("resource", "{name} stopped")`. The bundle stays in `bundles`.

### 2.20 `Host::start_one`

Loads one resource again from its files (or the portal's copy) and starts it. Errors:

- already running: `{name} is already running`
- loading it (§5.3 with only `name`) put it in the failures: `{name} did not load: {why}`
- no bundle of that name loaded: `{name} did not load`
- a dependency is not running (the first in manifest order): `{name} depends on `{missing}`,
  which is not running; start it first`
- the runtime cannot start it: `{name} did not start: {reason}` with the reason from
  `romevi_script::describe_failure(name, &error)`.

On success: the runtime gets the known players (`set_players`), `info!("resource", "{name}
started{describe(&bundle)}")`, it leaves `failed`, its bundle replaces any of the same name (at
the end of the list), and the name joins `starts` if it is not there.

### 2.21 `Host::reply`

The answer to a command. To the console (player 0): `info!("admin", "{text}")`. To a player:
`players::reply(&mut runtime, player, text)`, which resources show (`Command.OnReply`).

---

## 3. `resources/storage.rs`: the resources' database

The file `db/framework.sqlite`; what scripts reach through `Storage` and `Database`
(`docs/design/SCRIPT-API.md` §3.18-3.19, `docs/site/developers/storage.md`).

### 3.1 `open`

Opens (or makes) the database at `path` and returns it shared (`Arc<Mutex<Connection>>`).

- Waits up to **2 seconds** for a busy database.
- Journal mode WAL; foreign keys on.
- Makes, when missing, the table of `Storage` values. Its format is fixed (existing databases
  must keep working): `resource_kvp (resource TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT
  NULL, PRIMARY KEY(resource,key))`.
- Limits: a string or blob at most **1 MiB** (1,048,576 bytes; `SQLITE_LIMIT_LENGTH`); a
  statement's SQL at most **65,536** bytes (`SQLITE_LIMIT_SQL_LENGTH`).
- An authorizer for everything run afterwards: **denied** are `ATTACH`, `DETACH`, any `PRAGMA`,
  the function `load_extension` (in any case), and any action the binding reports as unknown
  (SQLite reports a parameterised `ATTACH` that way, without a file name). Everything else is
  allowed.
- Any SQLite error is returned.

### 3.2 `install`

Configures every resource the runtime starts (`runtime.configure`, per resource name and Lua
state): with a server, first the entity classes' primitives (`entity_api::install(name, lua,
world)`) and the routing buckets' (`buckets::primitives(lua, world)`); then always the storage
and database primitives (`primitives(name, lua, &db)`). An error of any of them fails that
resource's start.

### 3.3 `locked`

The database's lock; a poisoned lock becomes a Lua runtime error with the lock error's text.

### 3.4 `to_lua`

A JSON value as a Lua value, with JSON `null` (and unit) as `nil`, not as the binding's null
value: a missing column value reads as `nil` in Lua.

### 3.5 `parameter`

One `?` placeholder value from Lua: `nil` → NULL; a boolean → the integer 1 or 0; an integer →
integer; a float → real; a string → text (it must be UTF-8; otherwise the string's error); any
other value → the Lua runtime error `unsupported SQL parameter: {value}` with the value written
as JSON (if it cannot be, that error).

### 3.6 `query`

Runs one statement and returns its result as JSON, within the deadline (§3.7, set first).
`operation` is `query`, `scalar` or `insert` (§3.6 is called by the surviving `statement` for
`query` and `scalar`).

- A statement without result columns runs; the result is the new row's id for `insert`, else
  how many rows it changed.
- Otherwise the rows: each an object by column name, with NULL → `null`, integers and reals →
  numbers, text → string (not UTF-8: an error). A blob is the error **`SQL blobs are
  unsupported`**. More than **4096** rows: the error **`SQL row limit`** (on reading the 4097th).
- `scalar`: the first column of the first row, or `null` without rows. Otherwise an array of the
  row objects.
- Every error is returned; the surviving `primitives` hands its text to the script, which raises
  it. The two texts above are seen by scripts.

### 3.7 `deadline`

Gives the connection's next work **100 ms**: SQLite's progress callback, checked every **1000**
virtual-machine steps, interrupts it once 100 ms have passed since this call (the statement
fails with SQLite's "interrupted"). A transaction sets it once for all its statements
(`docs/site/developers/storage.md`: "A transaction's statements share one 100 ms").

Tests: `resources/storage/tests.rs` (all four: `storage_keeps_json_values_per_resource_across_restarts`,
`database_queries_return_at_once_and_errors_raise`,
`hook_handlers_wait_and_await_around_the_database`, `without_the_server_the_groups_say_so`);
`resources/tests.rs` `resources_open_set_and_delete_routing_buckets`; §9.7
`sqlite_parameters_kvp_isolation_and_sandbox_restrictions`. New tests: a query that returns
4097 rows raises `SQL row limit`; a blob column raises `SQL blobs are unsupported`; a recursive
query that runs for seconds is interrupted within well under a second; `PRAGMA` and
`load_extension` are refused on a connection from `open`.

---

## 4. `resources/entry.rs`: spawning a player

`docs/HOSTING.md` ("Spawning"), `docs/site/developers/players.md`. A resource names the place;
the server sends the player's game the place and a one-time token once the game is in free roam;
the game puts the player there and answers with the token; only then does the server show the
player.

The wire words stay in the file: `romevi:spawn` (`SPAWN`, to the game), `romevi:spawned`
(`SPAWNED`, the game's answer), `romevi:playerSpawned` (`PLAYER_SPAWNED`, to the game and to
resources once shown).

### 4.1 `PREPARE_TIME`

**120 seconds**: how long a game has to answer a spawn, from when it was sent.

### 4.2 `Prepared`

A spawn that a game answered correctly: enough to identify it (its token) and its pose
(`Transform`). Clone and Debug. Carried in `WorldAction::Enter` and handed back to `entered`.

### 4.3 `Pending`

A player's spawn in waiting: the prepared spawn, the event to send, its expiry, whether it was
sent and whether the server took it. The writer chooses the form.

### 4.4 `Entries`

The pending spawns, at most one per player. Built empty by the host.

### 4.5 `pose`

Whether `position` and `heading` (radians) are a place in the world: every coordinate finite
and within **30,000** of 0 (absolute value), the heading finite and at most **2π** in absolute
value, the height (`z`) within `crate::validate::HEIGHT` (-1000 to 10,000). Then the pose
(`Transform::new(position, heading)`, none if it refuses).

### 4.6 `Entries::remove`

Forgets player `id`'s spawn: its token is void from then on.

### 4.7 `Entries::prepare`

A new spawn at `spawn` for player `id`, replacing any earlier one (whose token is void). The
token is **16 random bytes** from the operating system, written as **32 lower-case hex
characters**; when no random bytes can be had: `Err(Error::Resource)`. The event to send is
`romevi:spawn` with two arguments: `{ "x": x, "y": y, "z": z, "heading": heading }` (numbers;
heading in radians) and the token (a string). Building the event may fail (its error passes).
The spawn waits until §4.8; it has not been sent.

### 4.8 `Entries::send`

The event of player `id`'s waiting spawn, **once**: the game is in free roam now. From now the
game has `PREPARE_TIME` to answer (the expiry starts at sending, not at preparing). None when no
spawn waits or it was sent already.

### 4.9 `Entries::acknowledgement`

Whether `args` (the arguments of the game's `romevi:spawned`) answer player `id`'s spawn at
`now`: a spawn exists for `id`, it was sent, `args` is exactly one value, the token string; and
either the server already took it (§4.10) or `now` is before the expiry (at the expiry itself it
is too late). Then a copy of the prepared spawn; otherwise none.

### 4.10 `Entries::confirm`

The server took player `id`'s spawn: when `prepared` is the one waiting (same token), it is
marked taken and the result is the event `romevi:playerSpawned` with one argument, the token.
Repeating it gives the same event again. Otherwise none.

### 4.11 Tests to write (they replace the removed module)

- A spawn prepared and sent: the event is `romevi:spawn`, its first argument's `z` is the
  height; its token answers for that player; not for another player; a wrong token does not;
  at `now + PREPARE_TIME` it no longer does. A second spawn for the player voids the first
  token; after `remove` the new token does not answer either.
- A prepared spawn that was not sent cannot be answered; sent long after it was prepared (twice
  `PREPARE_TIME`), the game still has its full time; `send` gives the event once and the same
  arguments as prepared; nothing is sent for a player without a spawn.
- Places off the map are not spawns: a NaN coordinate, a coordinate of 40,000, a heading of 7.
- A confirmation matches the answered spawn and gives `romevi:playerSpawned` with the token,
  twice in a row.

Also: `resources/tests.rs`
`a_resource_spawns_players_and_the_server_shows_them_once_their_game_confirms`;
`players/tests.rs` `players_are_spawned_moved_armed_and_heard_spawning`; `lobby_tests.rs`
`a_spawn_ordered_at_join_reaches_a_game_that_reaches_free_roam_later`.

---

## 5. `resources/catalog.rs`: loading resources

`docs/HOSTING.md` (the resources folder, categories, `manifest.lua`, "Resources never stop the
server"). The surviving `Index`, `Folders`, `Source`, `load_ui`, `LoadError` and `Loaded` are
the building blocks.

### 5.1 `Bundle`

A loaded resource: `info` (its name and version as players see it), `scripts` (its scripts,
data files and manifest: the server's alone), `manifest`, `ui` (its page, when it has one).

### 5.2 `load_selected` (tests)

`load_with_assets(root, names, no assets)`.

### 5.3 `load_with_assets`

Loads the resources `names` (server.cfg's `ensure` list, or one name from the console), their
dependencies first, from the portal's assets (a name in `assets` is used before a folder of the
same name) or the resources folder `root`. **Never fails**: what cannot load is reported in
`Loaded::failed` as `(name, reason)` and left out; the rest load.

1. The folder's index is read anew (`Index::scan(root)`).
2. **Names**: a category (`[core]`, `is_category`) stands for every resource in it, nested ones
   included, in the index's order; an unknown category is a failure for the category's name
   with `LoadError::NoCategory`'s text. A name given twice counts once (the first place).
3. **Each name** is loaded with its dependencies first (§5.4, §5.5); an error is the failure of
   that name (a failure recorded earlier for it is kept).
4. **After**, in load order (each dependency before what depends on it):
   - a bundle with a dependency that failed is a failure: `it depends on `{dependency}`, which
     did not load`;
   - **pages**: the pages of the bundles taken so far, together, may weigh at most
     `resource::ui::MAX_DOWNLOAD` (256 MiB); a bundle whose page would pass it is a failure:
     `players would download {page} for its page, after {before} for the pages before it; all
     pages together can be at most {max}` (sizes as `mebibytes`, e.g. `12.0 MiB`);
   - each note of its manifest is logged `warn!("resource", "{name}: {note}")`;
   - the bundle is taken.
5. The failures are given sorted by name.

### 5.4 `visit`

Loading one name within the depth-first walk:

- the name must be a resource name (`resource::check_name`; its problem becomes
  `LoadError::Name`);
- loaded already: nothing to do;
- failed already: that failure again (`LoadError::Again(reason)`);
- being loaded further up the chain: a **cycle**, `LoadError::Cycle` with the names from its
  first place in the chain to the end, and the name again (`a → b → a`);
- otherwise §5.5, and on an error the name is recorded as failed with the error's text.

### 5.5 `load_one`

- **Limit**: when the chain is deeper than `MAX_RESOURCES` (64) or 64 resources are loaded
  already: `LoadError::Limit`.
- **Where**: the asset of that name, else its folder (`Folders::locate`: `NoResources`,
  `Duplicate`, `NotFound`, `Escapes`).
- **Manifest**: read (`Source::manifest`: `NoManifest` for a folder without `manifest.lua`) and
  parsed (`Manifest::parse`; its error becomes `LoadError::Manifest`).
- **Dependencies**, in manifest order, each loaded first (§5.4): a cycle passes up as it is;
  any other error becomes `LoadError::Dependency { name: the dependency, reason: its text }`.
- **Files** (`files`), each read with `Source::read("files", path)`; `manifest.lua` named there:
  `LoadError::ManifestListed("files")`.
- **Page**: when the manifest has `ui_page`, `load_ui(&source, page, &ui_files, &ui_sites,
  &the scripts' paths)`.
- The manifest's own text is kept under `manifest.lua`.
- **Scripts** (`scripts`), each read with `Source::read("scripts", path)`; `manifest.lua` named
  there: `LoadError::ManifestListed("scripts")`.
- **Version**: players see a resource's page, so its version is `resource::hash` of the text
  `ui_page {page}\npage {page hash}\n` when it has a page, and of the empty text otherwise.
- The bundle: `info` = name and version; `scripts` = a `CachedResource` with the same info and
  every file read (files, manifest, scripts) by path; the manifest; the page. It is recorded,
  and its name added to the load order (after its dependencies).

### 5.6 `read`

A resource file named by the manifest's list `list` (`files`, `scripts`, `manifest`): §5.7
with the limit `resource::MAX_FILE` (1 MiB); a file over it is `LoadError::TooBig { path, size }`
instead of `PageFileTooBig`.

### 5.7 `read_limited`

Reads `path` inside the resource folder (`folder` on disk, already canonical; `shown` as the
owner knows it, for messages), **at most `limit` bytes**:

- not a file, or its real path cannot be found: `LoadError::Missing { list, path, folder:
  shown }`;
- its real path is outside the folder (a link): `LoadError::Escapes(shown joined with path)`;
- opening or reading fails: `LoadError::Unreadable { path, error }`;
- **bounded reading**: never read more than `limit + 1` bytes; more than `limit`:
  `LoadError::PageFileTooBig { path, size }` with the file's size on disk (the bytes read when
  the size cannot be had).

Tests: `resources/tests.rs` `a_resource_that_does_not_start_says_what_is_wrong_and_where`,
`category_folders_hold_resources_and_start_together`,
`two_folders_of_one_name_are_refused_naming_both`,
`a_broken_resource_is_flagged_and_left_out_while_the_rest_run`,
`the_nui_demo_example_starts_and_talks_to_its_page`; `resources/examples_tests.rs`;
`tests/nui_network.rs`; §9.7. New test: a script file of 1 MiB and one byte is refused with the
`TooBig` text (`... is 1024 KiB; a resource file can be at most 1024 KiB`), and a page file over
`ui::MAX_FILE` with the `PageFileTooBig` text, without reading the whole file.

---

## 6. `world.rs`: the world service

The world's identity, clock and weather, kept in `db/world.sqlite` (the same file as the money,
which opens it separately). Opened by `Server::set_world`.

### 6.1 `Service`

What `open` read: the world's id, the anchor (Unix seconds when the clock was set), the clock's
start (seconds into the day at the anchor), the weather (`weather: u32`, read by the surviving
`sky`). The writer chooses the other fields.

### 6.2 `now`

The wall clock in whole Unix seconds; 0 when the clock is before 1970.

### 6.3 `Service::open`

Opens the database at `path` (`:memory:` works) and reads the world's metadata. The format is
fixed (existing world files must open): table `world_metadata (key TEXT PRIMARY KEY, value TEXT
NOT NULL)`, keys `id`, `anchor`, `start`, `weather`, values as decimal text (the id as hex).
Journal mode WAL.

In one transaction:

1. When there is no `id`: a new world: `id` = 16 random bytes as 32 lower-case hex characters
   (no random bytes: the error `world identifier: {error}`), `anchor` = `now()`, `start` =
   `43200` (noon), `weather` = `0`.
2. When `weather` is given (server.cfg `set world_weather`), it replaces the stored one.
3. Read the four values; one that is missing or does not parse is an error. The id must be 32
   hex characters and `start` below 86,400, else the error `invalid stored world metadata`.
4. Commit.

### 6.4 `Service::seconds_at`

The world's time of day (seconds, 0 to 86,399) at the wall-clock second `wall`: the clock runs
**30 times** real time from `start` at the anchor, and wraps at midnight. A `wall` before the
anchor counts as the anchor. No overflow for any `wall`.

### 6.5 `Service::event_in`

The event `romevi:world` for a game in `place` (its routing bucket's clock, weather and
population), with the owner's `settings`: one argument, an object with

| Key | Value |
|---|---|
| `schema` | 2 |
| `id` | the world's id |
| `seconds` | `place.sky.seconds` |
| `weather` | `place.sky.weather` |
| `revision` | `now()` |
| `crowd`, `traffic` | `settings.crowd`, `settings.traffic` when `place.population`; else 0.0 and 0.0 |
| `telemetry` | `settings.telemetry` |
| `bucket` | only for a bucket other than 0: its number |
| `frozen` | only when `place.sky.frozen`: `true` |

`romevi_session::shared_world::Environment::parse` reads it in games. An error building the
event passes.

### 6.6 Tests to write

- The clock: with the anchor at 100 and the start at 86,390, second 101 is 20 (wrapped) and
  second 99 (before the anchor) is 86,390.
- A world file opened twice (the second time without a weather) keeps its id; a weather given
  the first time (12) is still there the second time. Use a unique file in the temp folder and
  remove it.

Owner test that stays: `world.rs` `the_owner_s_settings_come_from_convars_within_bounds` (uses
`Service::open(":memory:")` and `event`). Also `buckets/tests.rs`
`every_game_is_told_what_exists_and_again_when_the_owner_changes_it`,
`a_bucket_starts_with_bucket_0_s_sky_and_keeps_its_own`; `resources/players/tests.rs`
`the_shared_world_s_settings_read_as_the_server_uses_them`.

---

## 7. `discovery.rs`: what the server says about itself

### 7.1 `Shared::public_info`

The public facts (`romevi_session::discovery::Info`), answered to `PUBLIC 1` and used by the
launcher and the portal lease:

| Field | Value |
|---|---|
| `name` | `self.name()` |
| `protocol` | `romevi_session::VERSION` |
| `mode` | `romevi_session::MODE` |
| `players` | seats that have not left and have a connection (number not 0) |
| `capacity` | the server's capacity now (atomic) |
| `password` | a key is set and the server is not account-only |
| `sign_in` | the accounts are configured |
| `launcher` | the launcher is required |
| `public_key` | the accounts' public key, when configured |
| `id` | the portal id, when set (a poisoned lock is taken over) |

A poisoned lobby lock: `Err(Error::BadFrame)`.

### 7.2 `Server::set_name`

Sets the name players see. Refused with `Err(Error::BadFrame)` when empty, longer than **64**
characters (counted as characters, not bytes), or containing a control character. May be called
again; the last name wins.

Tests: `discovery.rs` `the_public_answer_comes_over_quic_from_the_pinned_key_only`,
`the_public_answer_names_the_portal_id_once_the_lease_gave_one`; `launcher.rs` and `portal.rs`
tests that read it. New test: `set_name` refuses `""`, 65 characters and a name with a line
break, and takes 64 characters of a non-ASCII letter; `public_info().name` shows it.

---

## 8. `datagrams.rs`: players' state as datagrams

`docs/design/GAME-NETWORK.md`; the module comment of `datagrams.rs` and of
`romevi_session::datagram` (the header layout: lane, flags, sequence, part, count).

### 8.1 `Peer`

Per seat: the newest sync sequence taken, and the earliest time the next sync may be taken. A
new `Peer` (`Default`, made at `JOIN` and `RESUME`) has taken none, and the next may come at
once.

### 8.2 `start`

Starts the thread **`romevi-state`** (a spawn failure is returned). It holds the server weakly
and ends when the endpoint closes or the server is gone. Loop:

- receive the next datagram from the endpoint, waiting at most **1 second**; a time-out (the
  error kind is a time-out and `romevi_quic::Reason::of(&error)` is none) only checks whether the
  server is still there; any other error ends the thread;
- the datagram's connection must hold a seat (`server.seat_of(&connection)` gives the player id
  and the connection's number); else it is dropped;
- answer it (§8.3, now) as that seat; send each part of the answer on the same connection as a
  datagram, stopping at the first that cannot be sent. Errors are dropped silently.

### 8.3 `Shared::datagram_answer`

A datagram of `member`'s connection: a sync, answered with the member's view in parts.

1. Decode it (`datagram::decode`; its error passes). It must be a sync: not an answer, one part
   (`count` 1, `part` 0), a payload of 1 to `crate::MAX_SYNC` bytes; else `Err(Error::BadFrame)`.
2. Under the lobby lock (poisoned: `BadFrame`): the seat must exist, be held by
   `member.connection` and not have left: else `Err(Error::Key)`. When the launcher is required,
   the seat's launcher lease must be present and valid (`self.launchers.valid(lease,
   seat.profile)`): else `Err(Error::Launcher)`.
3. **Order and rate**: a sync whose sequence is not greater than the last taken, or that comes
   sooner than `GAP` (**50 ms**) after the last taken, is `Err(Error::Rate)`. Otherwise its
   sequence and time are recorded (next allowed = now + 50 ms).
4. The view: `self.sync(member, payload)` (its error passes). Longer than `FRAME_LIMIT`:
   `BadFrame`.
5. Split into parts of `datagram::CHUNK` (1000) bytes; each part a datagram with the sync's lane
   and sequence, the answer flag, its index as `part` and the number of parts as `count`
   (encoding refuses more than `MAX_PARTS`, 9; that error passes).

### 8.4 Tests to write (`datagrams/tests.rs`)

The owner helpers that stay: `server()` (a server on loopback, serving), `WAIT` (5 s), `sync(n)`
(a sync's bytes, no pose), `member(&server, &game)` (the seat a game holds, as the state thread
names it). Write again: `pose(x)` (a pose at `x` on the first axis, heading 0), `pair(&server)`
(two games joined, in free roam, at x 0 and x 2, each with its first view), `packet(sequence,
payload)` (a sync datagram on the motion lane, one part).

- Movement over datagrams: two games; the first moves to x 0.25; the second keeps syncing until
  its view shows the first at 0.25 (within 5 s); the first's view shows the second.
- One newer sync at a time, only syncs: past the state thread's own syncs (1 s later), a sync
  with sequence 1000 is answered with at least one part; the same datagram again, and an older
  one, 100 ms later: `Rate`; a newer one only 20 ms later: `Rate`; a datagram whose payload is
  not a sync (`EVENT money anything`): an error; an answer (flag byte set), a part of something
  (count byte 2), another lane (lane byte 1), an empty payload: errors; after
  `require_launcher()` with no lease: `Launcher`.
- A view in parts: the answer to one sync has 1 to `MAX_PARTS` parts, each at most
  `MAX_DATAGRAM` bytes, each an answer with the sync's sequence, its index and the count.

Also: `lobby_tests.rs`, `quic_tests.rs` (games sync over datagrams throughout).

---

## 9. `resources/tests.rs`: the shared fixture and the rewritten tests

### 9.1 `Fixture`

`pub(super) struct Fixture(pub(super) PathBuf)`: a folder of resources for one test, removed
when the fixture is dropped (a failure to remove is printed, not a panic). The writer chooses
how the folder is made unique (tests run in parallel, in one process and across processes; the
removed code used a process-wide counter).

### 9.2 `Fixture::new`

Makes a new, empty, unique folder under the system's temporary folder.

### 9.3 `Fixture::resource`

`resource(name, manifest, server)`: the folder `<root>/<name>` with `manifest.lua` = `manifest`
and `server.lua` = `SEEN` followed directly by `server` (no line break between: `SEEN` ends
without one so the script's lines keep their numbers). Writing again replaces the files.

### 9.4 `Fixture::host`

A host on this folder with the start list `starts`, its database `framework.sqlite` in the
folder, no server: `Host::with_starts(...)`, which must succeed.

### 9.5 `Drop for Fixture`

Removes the folder and everything in it.

### 9.6 `player`

`player(id)`: `ScriptPlayer { id, name: "p{id}", identifier: Some("romevi:{id}"), coords:
Some([0.0, 0.0, 10.0]), admin: false, account: None, dead: Some(false), health: Some(200.0) }`.
Owner tests depend on these values (`hello p1`, `Player 1 (p1)`).

### 9.7 Tests to write

- **Dependency order, cycles and server file privacy.** Resource `base` exports `ready`;
  `consumer` depends on `base` and asserts the import. A host started with `consumer` has the
  bundles `base`, `consumer` in that order; `RESOURCES` answers `RESOURCES 2 base:...`; `FILES
  base` and `FETCH base server.lua 0` are `BadFrame`; `stop base` fails (a dependant runs);
  `restart consumer` works. Then `base` is rewritten to depend on `consumer`; a new host (another
  database) has no bundles, and `consumer` is in `failed` with a reason that mentions the cycle.
- **No resources folder.** A host on a folder that does not exist, start list `anything`: built,
  no bundles, one failure.
- **The start list decides.** `base`, `consumer` (depends on `base`), `unused` (errors when it
  starts); a host started with `consumer` runs `base` and `consumer` only; after `refresh` there
  are two bundles and no runtime errors.
- **Events: rate, once, frame bounds.** One resource, player 1. A well-formed `EVENT ping`
  request is `BadFrame` 20 times, then `Rate`. 20 events queued for player 1; a push stream
  opened (`listen`) receives all 20 tokens, in `Events` batches; `flush` again sends nothing; two
  events of 4000 characters each come as two batches, each fitting a frame `EVENTS ...` of at
  most `FRAME_LIMIT` and at most `push::MAX_EVENTS` tokens; after the receiver is dropped, one
  more event and a `flush` remove the stream (`listeners` empty).
- **SQLite: parameters, isolation, sandbox.** A connection from `open` refuses `ATTACH`, also
  parameterised. Resource `a`: `Database.Scalar` of a missing `resource_kvp` key is nil;
  `Storage.Set`/`Get` round-trips; a table made, a row inserted with a parameter containing a
  quote, read back by id; `Database.Query` of `ATTACH` and `Database.Execute` of a `PRAGMA` raise;
  a `Database.Transaction` whose second statement fails raises and keeps nothing (the count stays
  1). Resource `b` does not see `a`'s value. After the host is gone, a fresh runtime with only the
  storage primitives (no server) starts `a`'s files with a script that finds `a`'s value still
  saved.

---

## 10. Helpers elsewhere

### 10.1 `distance` (`blasts.rs`, `entities.rs`, `views.rs`)

The straight-line (Euclidean) distance between two points: `[f32; 3]` in `blasts.rs` and
`entities.rs` (`pub(crate)`), two `Transform`s' positions in `views.rs`. The writer may share one
implementation.

### 10.2 Pose helpers in tests

- `views.rs` `mod tests` `at(x)`: `Some` pose at `x` on the first axis, 0 on the others, heading 0.
- `npcs/tests.rs` `pose(x)`: the same pose (not wrapped in `Option`).
- `blasts/tests.rs` `pose(x)`: the same pose, with a default action and a combat state: weapon
  `LAUNCHER`, health 200, maximum health 200, no aim.

### 10.3 Test-folder constructors

Each makes a new, empty, unique folder under the system's temporary folder (unique across
parallel tests and processes; the writer chooses how, and may write one shared helper for all of
them), then:

| File | Constructor | Then |
|---|---|---|
| `money/tests.rs` | `Folder::new()` | nothing more |
| `resources/buckets/tests.rs` | `Folder::new()` | nothing more |
| `resources/buckets/tests.rs` | `Folder::resource(name, script)` | `<root>/<name>/manifest.lua` = `script 'main.lua'`, `<root>/<name>/main.lua` = `script` |
| `resources/storage/tests.rs` | `Folder::new()`, `Folder::resource(name, script)` | as in `buckets/tests.rs` |
| `resources/players/start_tests.rs` | `Fixture::new()` | a resource `late`: `manifest.lua` = `script 'server.lua'`, `server.lua` = `SCRIPT` |
| `resources/players/tests.rs` | `Fixture::new(script)` | a resource `mode`: `manifest.lua` = `script 'server.lua'`, `server.lua` = `resources::tests::SEEN`, a line break, then `script` |
| `resources/players/money_tests.rs` | `Fixture::new(script)` | a resource `bank` as in `players/tests.rs`; and a server bound on `127.0.0.1:0` with capacity 4 and no key (`Fixture { folder, server }`) |
| `resources/entity_tests.rs` | `World::new()` | a server bound on `127.0.0.1:0`, capacity 4, no key; a runtime with the storage primitives (`framework.sqlite` in the folder) and that server (`World { root, server, runtime }`) |
| `resources/players/seat_tests.rs` | `World::new()` | a server bound on `127.0.0.1:0`, capacity 4, no key, serving in the background; a runtime with the storage primitives (`framework.sqlite` in the folder) and the players primitives (`players::install` with a new book), both with that server |

The files' other helpers (`database`, `kept`, `host`, `start`, `Drop`...) stay and use these.

### 10.4 `ScriptPlayer` helpers in tests

- `resources/entity_tests.rs` `player(id)`: as §9.6.
- `resources/players/seat_tests.rs` `listed(id)`: as §9.6 but at `[0.0, 0.0, 0.0]`.

Tests: every test of those files must pass unchanged.
