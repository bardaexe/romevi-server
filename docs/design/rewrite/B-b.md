# B-b: the server's lobby and connections (behaviour specification)

Phase B of the licensing plan, package **B-b**. This document and the surviving tree are all the
writer works from. Stubs in the tree say `todo!("B-b §<n> <item>")`; the section numbers below are
those tags. Everything quoted in `code` that goes over the wire, or that a test compares, is an
interface: keep it byte for byte. Everything else (internal structure, helper functions, names of
private things not listed under "interfaces", wording of log lines and of local error messages) is
the writer's choice.

## 0. Overview

### 0.1 Files

| File | What is removed |
|---|---|
| `crates/romevi-server/src/lib.rs` | the server's options, records, binding and running, the connection and stream loops, the lobby, joining and resuming, the control/push/files streams, the roster, the sync answer, key comparison; some crate doc lines, imports and `mod` lines are retyped |
| `crates/romevi-server/src/lobby_tests.rs` | three helpers (`bind`, `join`, `sync`) and five tests |
| `crates/romevi-server/src/quic_tests.rs` | the helper `pose` |
| `crates/romevi-server/src/surface.rs` | `check_config_line` |

### 0.2 Items removed

| § | Item |
|---|---|
| 1.1 | `const MIN_REQUEST_GAP` |
| 1.2 | `const GRACE` |
| 1.3 | `pub struct ServerOptions` |
| 2.1 | `struct Seat` |
| 2.2 | `struct Lobby` |
| 2.3 | `pub struct Server` |
| 2.4 | `struct Shared` |
| 2.5 | `struct Member<'a>` |
| 2.6 | `struct Requester` |
| 2.7 | `struct StreamSlot` and its `Drop` |
| 3.1 - 3.11 | `Server::bind`, `bind_accounts`, `bind_accounts_as`, `bind_access`, `on`, `set_accounts`, `require_launcher`, `set_world`, `local_addr`, `closer`, `run` |
| 4.1 | `fn accept` |
| 4.2 | `fn serve_connection` |
| 4.3 | `Shared::serve_wire` |
| 4.4 | `Shared::serve_stream` |
| 4.5 | `fn authenticate` (`INSPECT`) |
| 4.6 | `fn key_matches` |
| 4.7 | `fn invalid` |
| 5.1 - 5.5 | `Lobby::connect`, `pose`, `remove`, `expire`, `rewind_departures` (test only) |
| 5.6 | `Shared::expire_lobby` |
| 5.7 | `Shared::requires_spawn` |
| 6.1 | `Shared::signed_in` |
| 6.2 | `Shared::join` (`JOIN`) |
| 6.3 | `Shared::resume` (`RESUME`) |
| 6.4 | `impl Drop for Member` |
| 7.1 | `Shared::serve_session` (the control stream) |
| 7.2 | `Shared::holds_seat` |
| 7.3 | `Shared::request` |
| 7.4 | `Shared::acts_for` |
| 7.5 | `Shared::request_for` |
| 7.6 | `Shared::state` |
| 7.7 | `Shared::encode_state` (`STATE`) |
| 8.1 | `Shared::serve_pushes` (the push stream's loop) |
| 8.2 | `Shared::serve_files` (the files stream) |
| 8.3 | `Shared::blob` (`BLOB`) |
| 9 | `Shared::answer_sync` |
| 10 | crate documentation lines |
| 11.1 - 11.5 | test helpers `lobby_tests::bind`, `join`, `sync`; `quic_tests::pose`; `surface::check_config_line` |
| 11.6 | five tests of `lobby_tests.rs` |

### 0.3 Interfaces that stay (callers outside the removed set use these)

| Name | Signature | Used by |
|---|---|---|
| `MIN_REQUEST_GAP` | `const MIN_REQUEST_GAP: Duration` (25 ms) | `quic_tests.rs`, `stream_tests.rs` |
| `GRACE` | `const GRACE: Duration` (= `romevi_session::RECONNECT_WINDOW`) | `lobby_tests.rs` |
| `ServerOptions` | `pub struct ServerOptions { pub listen: SocketAddr, pub capacity: usize, pub key: String }` | the binary, every test that makes a server |
| `Server` | `pub struct Server { shared: Arc<Shared> }` (field named `shared`) | every module and test (`server.shared`) |
| `Server::bind` | `pub fn bind(options: ServerOptions) -> io::Result<Self>` | tests |
| `Server::bind_accounts` | `pub fn bind_accounts(options: ServerOptions) -> io::Result<Self>` | `discovery.rs`, `launcher.rs` tests |
| `Server::bind_accounts_as` | `pub fn bind_accounts_as(options: ServerOptions, identity: &Identity) -> io::Result<Self>` | `bin/romevi-server.rs` |
| `Server::on` | `fn on(options: ServerOptions, account_only: bool, endpoint: Endpoint, server_key: Fingerprint) -> Self` | `Server::bind_on` (test) |
| `Server::set_accounts` | `pub fn set_accounts(&self, accounts: auth::Auth)` | binary, tests |
| `Server::require_launcher` | `pub fn require_launcher(&self)` | tests |
| `Server::set_world` | `pub fn set_world(&self, path: &std::path::Path, weather: Option<u32>) -> anyhow::Result<()>` | binary, tests |
| `Server::local_addr` | `pub fn local_addr(&self) -> io::Result<SocketAddr>` | binary, tests |
| `Server::closer` | `pub fn closer(&self) -> Closer` | binary, `quic_tests.rs` |
| `Server::run` | `pub fn run(&self) -> io::Result<()>` | binary, tests |
| `accept` | `fn accept(shared: &Arc<Shared>) -> io::Result<()>` | `Server::serve_in_background` |
| `Seat` | fields in §2.1 | many modules |
| `Lobby` | fields `players`, `seats`, `world_epoch`, `entities` (§2.2) | many modules |
| `Shared` | every field of §2.4 | every module |
| `Member<'a>` | `struct Member<'a>` with fields `id: PlayerId`, `connection: u64` (and a `&'a Shared`) | tests |
| `Requester` | `struct Requester { id: PlayerId, connection: u64 }`, built as a literal | `datagrams.rs`, `referee.rs`, `driving.rs`, `npcs.rs`, `props.rs`, `streets.rs`, `blasts/orders.rs`, tests |
| `Lobby::pose` | `fn pose(&self, id: PlayerId) -> Option<romevi_session::Transform>` | `driving.rs`, `referee.rs`, `blasts/orders.rs` |
| `Lobby::remove` | `fn remove(&mut self, id: PlayerId)` | `moderation.rs` |
| `Lobby::expire` | `fn expire(&mut self, now: Instant)` | `resources.rs`, tests |
| `Lobby::rewind_departures` | `#[cfg(test)] fn rewind_departures(&mut self, by: Duration)` | `quic_tests.rs` |
| `Shared::requires_spawn` | `fn requires_spawn(&self) -> bool` | `blasts/orders.rs`, `driving.rs`, `referee.rs` |
| `Shared::expire_lobby` | `fn expire_lobby(&self, lobby: &mut Lobby)` | `lobby_tests.rs` |
| `Shared::serve_wire` | `fn serve_wire<S: Duplex>(&self, wire: Wire<S>, link: &Link) -> Result<(), Error>` | `stream_tests.rs` |
| `Shared::serve_pushes` | `fn serve_pushes<S: Duplex>(&self, wire: &mut Wire<S>, id: PlayerId, connection: u64, pushed: &std::sync::mpsc::Receiver<resources::Outgoing>) -> Result<(), Error>` | `Shared::serve_listen` |
| `Shared::signed_in` | `fn signed_in(&self, ticket: Option<&str>) -> Result<Option<(u64, String, String)>, Error>` | `launcher.rs` |
| `Shared::join` | `fn join(&self, frame: &str) -> Result<(Member<'_>, String), Error>` | tests in several modules |
| `Shared::resume` | `fn resume(&self, frame: &str) -> Result<(Member<'_>, String), Error>` | `launcher.rs` tests |
| `Shared::request` | `fn request(&self, member: &Member<'_>, frame: &str) -> Result<String, Error>` | tests |
| `Shared::state` | `fn state(&self, viewer: Option<PlayerId>) -> Result<String, Error>` | tests |
| `Shared::answer_sync` | `fn answer_sync(&self, member: &Requester, bytes: &[u8]) -> Result<Vec<u8>, Error>` | `Shared::sync` |
| `key_matches` | `fn key_matches(expected: &str, supplied: &str) -> bool` at the crate root | `launcher.rs` (`use crate::key_matches`) |
| `check_config_line` | `pub fn check_config_line(line: &str) -> anyhow::Result<()>` in `surface.rs` | `romevi-api` (`build.rs`) |

Visibility: the private items are private to the crate root; child modules (`launcher.rs`,
`datagrams.rs`, tests) reach them as they do now. Keep `pub` exactly where it is listed.

### 0.4 Surrounding code the writer builds on (it survives)

In `lib.rs`:

- `Link` (one per QUIC connection, or one per test "connection" of in-memory streams): `quic`
  (the QUIC connection, `None` in tests), `seat` (the `(PlayerId, connection number)` bound once
  `JOIN`/`RESUME` succeeded on the connection; read with `Link::seat()`), `control` (a control
  stream was opened on it), `files` (a files stream is open on it). `Link::new(Option<Connection>)`.
- `Links` and `Shared::links`: the QUIC connections that hold seats, by connection number and by
  QUIC connection id. `Shared::bind(link, id, connection)` binds a seat to a link (and its QUIC
  connection, for datagrams and closing); `Shared::unbind(connection)` forgets the binding;
  `Shared::hang_up(connection, close)` closes the QUIC connection numbered `connection` with a
  `romevi_quic::Close` code and the word `word(close)`, and forgets it (nothing happens for a
  number no connection has, such as 0); `Shared::seat_of(quic)` is what the datagram thread uses.
- `word(Close) -> &'static str`, `Closer` (closes the endpoint with `Close::Stopping`),
  `fresh_identity()` (a new random server key), `Load` (sync cost counters: `Load::held(since)`),
  `FilesOpen<'a>(&'a Link)` (clears `link.files` when dropped), `MAX_STREAM_WORKERS`
  (`5 * PLAYER_CEILING + 64` = 704 streams served at once), `MAX_SYNC`, `CLOCK_EVERY` (60 s).
- `Shared::serve_listen` (opens the push stream, registers its channel in `Shared::streams` and with
  the resources, then calls `serve_pushes`), `Shared::own_packet`, `Shared::world_settings`,
  `Shared::features`, `Shared::clock` (server milliseconds, wrapping `u32`), `Shared::sync` (calls
  `answer_sync` and counts its cost), `Lobby::name(id)` (the player's name for logs).

Other packages' items, used by this package only through these contracts (do not describe or
change their insides):

| Owner | Call | Contract |
|---|---|---|
| B-c `launcher.rs` | `launchers.valid(lease, profile) -> bool` | the lease is live, not banned, and was opened for that profile (`None` for no profile) |
| B-c | `launchers.bind(lease, id) -> Result<(), Error>` | ties the lease to the new player; fails with `Error::Launcher` when the lease is unknown, expired, banned or already bound |
| B-c | `Shared::authorize_profile(profile) -> Result<(), Error>` | `Banned` for a banned profile; on an account server, `Ticket` when there is no profile |
| B-c | `Shared::serve_launcher(wire, hello)`, `Shared::lease_ended(token)` | the launcher's lease stream |
| B-c `auth.rs` | `Auth::answer(line) -> String`, `Auth::set_server_key(&str)`, `Auth::store()` | `AUTH` answers; the store gives `ticket_key()?.check(ticket, now_unix_seconds) -> Result<u64>` (the profile id), `profile(id) -> Result<Option<Profile>>` (with `name` and `account`), `is_banned(id) -> Result<bool>` |
| B-c `token.rs` | `token::issue() -> String`, `token::validate(&str) -> Result<(), Error>` | a new resume token (32 lowercase hex digits); `validate` refuses any other shape with `Error::BadFrame` |
| B-c `moderation.rs` | `removals.take(connection) -> Option<Error>`, `removals.remove(connection, Removal)`, `removals.forget(connection)`, `moderation::Removal::Story` | why a connection's seat was taken away, told on its next request |
| B-h `voice.rs` | `Shared::serve_voice(wire, hello, link)` | the voice stream |
| B-f `discovery.rs` | `Shared::public_info() -> Result<Info, Error>`; `romevi_session::discovery::encode(&Info)` | the public facts |
| B-f `resources` | `resources.get()` (an `Option<&resources::Service>`): `frame(id, connection, frame) -> Result<String, Error>`, `push(id, connection, packet) -> Result<(), Error>`; `resources::Outgoing::{Events(Vec<String>), Packets(Vec<u8>), World}` | requests and packets for resources; what the push stream carries |
| B-f `datagrams.rs` | `datagrams::start(&Arc<Shared>) -> io::Result<()>`, `datagrams::Peer::default()` | the state thread; a seat's datagram sequence state |
| B-f `world.rs`, `money.rs` | `world::Service::open(path, weather)`, `world.event_in(settings, &place)`, `world::now()`, `money::Store::open(path)`, `Shared::money_seen(account)` | the world database, its event, the money store, start amounts for a new account |
| B-f `buckets.rs` | `Shared::place_of(id) -> (Place, (u32, u64))`, `lobby.entities.routing.bucket_of(id)`, `lobby.entities.routing.forget(id)` | the player's routing bucket |
| B-f `npcs.rs` | `Shared::relations_event() -> Option<Event>`, `npcs::credited(&life, now)` | relationship groups; kill credit |
| B-f `entities.rs`, `views.rs`, `driving.rs`, `referee.rs`, `blasts` | see §9 | the sync answer |
| B-e `validate.rs`, `fights.rs` | `MotionCheck::default()`, `accept(pose, now) -> bool`, `restart()`; `validate::sanitize(pose)`; `Standing::default()`, `observe(pose, now, clock) -> Option<Death>`, `apply(pose)` | motion checks and health |

Locks (callers rely on these):

- The lobby lock (`Shared::lobby`) may be held while taking the links lock (`Shared::links`, e.g. by
  `hang_up`), the launcher registry's lock, a seat's viewer lock and the removals' lock. Never take
  the lobby lock while holding the links lock, and never take the lobby lock while holding a
  viewer's lock.
- A poisoned lock is recovered (its data used as it is), not a panic; where this specification
  names an error for a lock failure it is noted.

### 0.5 The wire: stream openers and answers (interfaces)

Every conversation is one bidirectional stream of a QUIC connection; its first line says what it
is. Lines are ASCII frames ended by a newline (`romevi_session::Wire`). The protocol version is
`romevi_session::VERSION` (`"18"`); every other version is refused.

| First line | Answer | Section |
|---|---|---|
| exactly `PUBLIC 1` | `SERVER 1 <encoded public facts>` | §4.4 |
| `LAUNCHER ...` | the launcher's lease stream (B-c) | §4.4 |
| `VOICEJOIN ...` | the voice stream (B-h) | §4.4 |
| `LISTEN <version>` | `LISTENING`, then pushes | §4.4, §8.1 |
| `FILES <version>` | `FILES`, then `UI`/`BLOB` requests | §8.2 |
| `INSPECT <version> <key>` | `STATE ...` or `ERROR <code>` | §4.5 |
| `AUTH ...` | the accounts' answer line, or `ERROR accounts-off` | §4.4 |
| `JOIN <version> guest <name> <key> [ticket] [lease]` | `JOINED <id> <token>` or `ERROR <code>` | §6.2, §7.1 |
| `RESUME <version> <token>` | `JOINED <id> <token>` or `ERROR <code>` | §6.3, §7.1 |

Control stream requests after `JOINED`: `POLL` → `STATE ...`; `LOADED <epoch> free-roam` → `OK`;
`RESOURCES` → the resources' answer (`RESOURCES 0` with no resources); `EVENT ...` → the resources'
answer; `PUSH <length>` + bytes → `OK`. Anything else → `ERROR frame`.

`ERROR <code>` uses `romevi_session::Error::code()`: `frame` (bad frame and I/O), `version`, `name`,
`key`, `launcher`, `kicked`, `banned`, `full`, `ticket`, `rate`, `resource`, `story`, `identity`.
Besides those, these literal lines are written and must stay exactly so (tests read them):
`ERROR bad-frame` (note: not `ERROR frame`), `ERROR accounts-off`, and the literal `ERROR version`,
`ERROR key`, `ERROR launcher` where §7 and §8 say so.

QUIC close codes (`romevi_quic::Close`, with `word(close)` as reason) this package uses:
`Close::Story` (3), `Close::Launcher` (4), `Close::Replaced` (5).

### 0.6 Logging

The crate's macros `info!`, `warn!`, `error!`, `debug!` take a topic from `log::TOPICS`. Nothing
reads these lines; word them freely, but log these events with these topics and levels:

| Event | Topic, level | Facts to include |
|---|---|---|
| a player took a seat (§6.2) | `player`, info | name, id, players now / capacity, the portal account if signed in |
| a seat was taken back (§6.3) | `player`, info | name, id |
| a seat's connection dropped and the seat is kept (§6.4) | `player`, debug | name, id, how many seconds it is kept |
| a seat freed at once because its launcher's lease is gone (§6.4) | `player`, info | name, id, that the launcher closed |
| a seat freed after the grace time (§5.4) | `player`, info | name, id |
| a game removed for not reaching free roam (§5.6) | `player`, warn | name, the limit in minutes, id |
| a game first reported free roam (§7.5) | `player`, info | name, id |
| a `LOADED` without free roam refused (§7.5) | `player`, debug | the player id |
| a stream ended with an unexpected error (§4.2) | `player`, debug | the error |
| a worker thread could not be started (§4.1, §4.2) | `server`, error | the error |

Never log a resume token.

## 1. Constants and options

### 1.1 MIN_REQUEST_GAP

`const MIN_REQUEST_GAP: Duration`, **25 ms**: the least time between two requests the server takes
on one control stream, and between two on one files stream. A request that arrives sooner waits
until the gap has passed; it is not refused. Owner tests check that five `POLL`s take at least four
gaps and that a run of `BLOB` requests keeps the gap.

### 1.2 GRACE

`const GRACE: Duration`, equal to `romevi_session::RECONNECT_WINDOW` (60 s): how long a seat whose
connection ended is kept so that the game can take it back with `RESUME`. It is the game's own
reconnect window, so the game never gives up while its seat is kept and never finds it freed
before it gives up. A seat whose launcher lease is no longer live, on a server that requires the
launcher, is not kept: it is freed at once (§6.4, §5.6).

### 1.3 ServerOptions

`pub struct ServerOptions { pub listen: SocketAddr, pub capacity: usize, pub key: String }`.

| Field | Meaning |
|---|---|
| `listen` | the UDP address the server's QUIC endpoint binds |
| `capacity` | player slots, 2 to `PLAYER_CEILING` (128) |
| `key` | the join key of a server without player accounts: empty (an open server, only allowed on loopback) or 16 to 64 characters as `romevi_session::validate_key` allows; ignored (cleared) on an account server |

No derives are needed.

## 2. Records

### 2.1 Seat

The server's own record of one player's seat, beside the `romevi_session::Player` every game sees.
Fields that surviving code reads or builds (keep names and types):

| Field | Type | Meaning; at `JOIN`; at `RESUME` |
|---|---|---|
| `datagram` | `datagrams::Peer` | the sequence and spacing of this seat's syncs; `Peer::default()`; reset to default |
| `spawned` | `bool` | a resource spawned the player and the game confirmed it; `false`; `false` |
| `launcher` | `Option<String>` | the launcher lease the game joined with; the lease or none; unchanged |
| `connection` | `u64` | the number of the connection holding the seat, 0 while none does; a new number; a new number |
| `left` | `Option<Instant>` | when the holding connection ended; none; none |
| `loaded` | `Option<u64>` | the world epoch the game last reported in free roam; none; none |
| `waiting` | `Instant` | since when the server waits for the game to reach free roam; now; now |
| `motion` | `MotionCheck` | the motion checker (B-e); default; `restart()` |
| `viewer` | `Arc<Mutex<views::Viewer>>` | this player's view state; a new one; a new one (a view still being made for the old connection goes to the old viewer) |
| `standing` | `Standing` | health as the server keeps it (B-e); default; unchanged |
| `heard` | `Option<Instant>` | when a sync of this seat was last decoded; none; none |
| `profile` | `Option<u64>` | the profile a sign-in ticket proved; it or none; unchanged |
| `account` | `Option<String>` | that profile's portal account; it or none; unchanged |

The seat also holds its current resume token (the writer chooses how; it is compared only as §6.3
says and never logged). Other modules write `spawned`, `standing`, `left` (tests), `account`
(tests), `launcher` (tests), `waiting` (tests), so these stay plain fields.

### 2.2 Lobby

Fields surviving code reads (keep names and types):

| Field | Type | Meaning |
|---|---|---|
| `players` | `BTreeMap<PlayerId, Player>` | every seated player (connected or in grace), ordered by id, which is join order |
| `seats` | `BTreeMap<PlayerId, Seat>` | the seats, same keys as `players` |
| `world_epoch` | `u64` | the current world; starts at 0; this package never changes it |
| `entities` | `entities::Registry` | the shared entities and the routing buckets; `Registry::default()` at start |

The writer adds what the lobby needs besides: the next player id (first is 1), the next connection
number (first is 1), and the roster revision (starts at 0; goes up by one at every change to the
roster or a seat's holding connection, as the sections below say; it is sent in `STATE` and in
every view header).

A player is in `players` exactly when it has a seat: both are added at `JOIN`, both removed by
`Lobby::remove`.

### 2.3 Server

`pub struct Server { shared: Arc<Shared> }`. The handle the binary and tests hold. Dropping it closes
every connection (the surviving `impl Drop for Server`).

### 2.4 Shared

Everything the server's threads share. Every field is used by surviving code: keep names and types
exactly; write new doc comments.

| Field | Type | Meaning |
|---|---|---|
| `public_name` | `RwLock<Option<String>>` | the name players see (console may change it) |
| `portal_id` | `RwLock<Option<String>>` | the server's id on the portal, from its license lease |
| `account_only` | `AtomicBool` | players sign in with portal accounts; no join key |
| `world` | `OnceLock<world::Service>` | the world database service, once set |
| `money` | `OnceLock<money::Store>` | the players' money, once set |
| `require_launcher` | `AtomicBool` | every seat needs a live launcher lease |
| `launchers` | `launcher::Registry` | the launchers' leases |
| `removals` | `moderation::Pending` | why a connection's seat was taken (told on its next request) |
| `capacity` | `AtomicUsize` | player slots now (the console may change it) |
| `slot_limit` | `AtomicUsize` | the most slots the license allows |
| `load` | `Load` | what syncs cost |
| `key` | `String` | the join key (empty on account servers and open servers) |
| `endpoint` | `Endpoint` | the QUIC endpoint |
| `server_key` | `Fingerprint` | the server's key (its certificate's fingerprint) |
| `links` | `Mutex<Links>` | connections holding seats |
| `stream_workers` | `AtomicUsize` | streams being served now |
| `lobby` | `Mutex<Lobby>` | the lobby |
| `accounts` | `OnceLock<auth::Auth>` | profiles and sign-in, once set |
| `resources` | `OnceLock<resources::Service>` | the resource service, once set |
| `voice` | `OnceLock<Mutex<voice::Relay>>` | the voice relay, once set |
| `permissions` | `romevi_script::ace::Aces` | ACEs, principals, the owner |
| `console` | `RwLock<console::Catalog>` | what the console lists and completes |
| `convars` | `romevi_script::Convars` | server variables |
| `config_directory` | `OnceLock<PathBuf>` | server.cfg's folder |
| `presence` | `Mutex<BTreeMap<u64, serde_json::Value>>` | Discord presence by player |
| `profiles` | `profiles::Broker` | scripts' profile calls |
| `blobs` | `RwLock<Arc<BTreeMap<String, Arc<Vec<u8>>>>>` | the running pages' files by hash (what `BLOB` serves) |
| `rules` | `Mutex<fights::Rules>` | resources' fight rules |
| `blasts` | `Mutex<blasts::Book>` | explosions, projectiles, fires |
| `relations` | `Mutex<npcs::Relations>` | relationship groups |
| `street_models` | `Mutex<BTreeMap<u64, BTreeSet<String>>>` | models kept out of the streets |
| `streams` | `Mutex<BTreeMap<PlayerId, (u64, Sender<resources::Outgoing>)>>` | each player's push stream channel, with its connection number |
| `started` | `Instant` | when the server started (its clock) |
| `address` | `SocketAddr` | the address the endpoint is bound to |

(Types abbreviated: `RwLock`, `OnceLock` are `std::sync::...`; `Sender` is `std::sync::mpsc::Sender`.)

### 2.5 Member

`struct Member<'a>`: a seat held by one control stream, made by `join` or `resume`. Fields `id:
PlayerId` and `connection: u64` (the connection number holding the seat) are read by tests; it
borrows the `Shared` it belongs to (`&'a Shared`). Dropping it means that control stream ended
(§6.4); it must be dropped whenever the control stream ends, whatever the reason.

### 2.6 Requester

`struct Requester { id: PlayerId, connection: u64 }`: who is asking, without owning anything (a
datagram, a packet, a files request). Built as a struct literal by many modules; no behaviour.

### 2.7 StreamSlot

The count of streams being served (`Shared::stream_workers`) goes up when a stream is accepted for
serving and down when serving it ends, however it ends: normally, by error, refused for being over
the limit, or because its thread could not be started. The writer chooses how (a guard is
natural). With no stream being served the count is 0 (an owner test reads it after a failed
connection).

## 3. Building and running the server

### 3.1 bind

`pub fn bind(options: ServerOptions) -> io::Result<Self>`: a server without player accounts, with a
new random server key each time (`fresh_identity()`), through §3.4 with `account_only` false.

### 3.2 bind_accounts

`pub fn bind_accounts(options: ServerOptions) -> io::Result<Self>`: an account server with a new
random key: §3.3 with `fresh_identity()`.

### 3.3 bind_accounts_as

`pub fn bind_accounts_as(options: ServerOptions, identity: &Identity) -> io::Result<Self>`: an
account server with the given key (the binary's, kept in `db/profiles.redb`). The options' key is
cleared (an account server has no join key), then §3.4 with `account_only` true.

### 3.4 bind_access

Common binding, checks in this order:

| Check | Error (`io::ErrorKind::InvalidInput`, the writer words the message) |
|---|---|
| `capacity` within 2 ..= `PLAYER_CEILING` | capacity out of range |
| `validate_key(key)` passes | invalid server key |
| a server without accounts on an address that is not loopback has a key (an IPv4 address mapped into IPv6 counts as itself: `::ffff:127.0.0.1` is loopback) | a server without accounts needs a key of 16 to 64 characters |

Then the QUIC endpoint: `Endpoint::server(listen, identity, romevi_quic::Config::server())`; its
error is returned as it is. Then §3.5 with the identity's fingerprint as the server key.

### 3.5 on

`fn on(options: ServerOptions, account_only: bool, endpoint: Endpoint, server_key: Fingerprint) ->
Self`: the server's initial state.

| Field | Initial value |
|---|---|
| `account_only` | as given |
| `require_launcher` | equal to `account_only` (account servers require the launcher from the start) |
| `capacity` | `options.capacity` |
| `slot_limit` | `romevi_session::MAX_PLAYERS` (8) |
| `key` | `options.key` |
| `address` | the endpoint's local address, or `options.listen` if it cannot be read |
| `server_key`, `endpoint` | as given |
| `started` | now |
| lobby | empty; next player id 1; next connection number 1; revision 0; world epoch 0; default entity registry |
| `rules`, `blasts`, `relations`, `profiles`, `launchers`, `removals`, `load`, `permissions`, `console`, `convars`, `presence`, `blobs`, `street_models`, `streams`, `links`, `public_name`, `portal_id` | default / empty |
| `stream_workers` | 0 |
| every `OnceLock` | unset |

### 3.6 set_accounts

`pub fn set_accounts(&self, accounts: auth::Auth)`: first tells the accounts the server's key, as
its text form (`accounts.set_server_key(&server_key.to_string())`, so a join ticket made for
another server key is refused), then keeps them. A second call keeps the first accounts and
ignores the new ones silently.

### 3.7 require_launcher

`pub fn require_launcher(&self)`: from now on every seat needs a live launcher lease. There is no
way to turn it off.

### 3.8 set_world

`pub fn set_world(&self, path: &Path, weather: Option<u32>) -> anyhow::Result<()>`: opens the world
service on the database at `path` with the configured weather, and the money store on the same
file. Errors: an opening error is returned; a world already set is an error ("shared world already
configured" in meaning); a money store already set is an error.

### 3.9 local_addr

`pub fn local_addr(&self) -> io::Result<SocketAddr>`: the endpoint's local UDP address (the real
port when `listen` had port 0).

### 3.10 closer

`pub fn closer(&self) -> Closer`: a `Closer` holding a clone of the endpoint.

### 3.11 run

`pub fn run(&self) -> io::Result<()>`: serve until the endpoint is closed.

1. An account server whose accounts were never set: error `InvalidInput` (account access needs an
   accounts database), before anything starts.
2. Start the state thread: `datagrams::start(&self.shared)`; its error is returned.
3. Serve connections (§4.1) and return what that returns.

## 4. Connections and streams

### 4.1 accept

`fn accept(shared: &Arc<Shared>) -> io::Result<()>`: accept QUIC connections from the endpoint, with
no deadline, one after another. Each accepted connection is served (§4.2) on a thread of its own;
if that thread cannot be started, log it (§0.6) and keep accepting. When the endpoint has stopped
(`romevi_quic::Reason::of(&error) == Some(&Reason::Stopped)`) return `Ok(())`. A timed-out accept
(`ErrorKind::TimedOut`) is not an end: keep accepting. Any other error is returned.

### 4.2 serve_connection

One accepted QUIC connection: make one `Link` for it (`Link::new(Some(connection))`) and accept its
bidirectional streams, with no deadline, until accepting fails (the connection ended). For each
stream:

- If `MAX_STREAM_WORKERS` streams are already being served (server-wide), drop the stream at once
  (it ends) and keep the connection.
- Otherwise serve it on a thread of its own: put a `Wire` over it (`Wire::over`) and serve it
  (§4.3) with this connection's `Link`. If serving ends with an error that is not an I/O error of
  kind `UnexpectedEof`, `TimedOut` or `ConnectionReset`, log it (§0.6). If the thread cannot be
  started, log it.
- §2.7 holds for every stream.

Thread names (for connections and streams) are the writer's choice; nothing reads them.

### 4.3 serve_wire

`fn serve_wire<S: Duplex>(&self, wire: Wire<S>, link: &Link) -> Result<(), Error>`: read the first
line with `Wire::read` (which allows 5 s), then handle the stream by that line (§4.4). A read error
is returned. Tests serve in-memory streams through this with a `Link::new(None)`.

### 4.4 serve_stream

The first line decides the stream. "First word" is the first whitespace-separated field.

| First line | What happens |
|---|---|
| exactly `PUBLIC 1` | write `SERVER 1 ` followed by `romevi_session::discovery::encode(&self.public_info()?)`; if either fails, the error is returned (no answer) |
| first word `LAUNCHER` | `serve_launcher(wire, hello)` |
| first word `VOICEJOIN` | `serve_voice(wire, hello, link)` |
| first word `LISTEN` | `serve_listen(wire, hello, link)` (survives; it calls §8.1) |
| first word `FILES` | §8.2 |
| first word `INSPECT` | check it (§4.5), then answer the whole roster (`state(None)`, §7.6); on any error answer `ERROR <code>`; the stream ends |
| first word `AUTH` | with accounts set, write `accounts.answer(hello)`; without, write `ERROR accounts-off`; the stream ends |
| anything else | a control stream (§7.1) |

A one-line stream (`PUBLIC`, `INSPECT`, `AUTH`) returns after its one answer.

### 4.5 authenticate (INSPECT)

`INSPECT <version> <key>`: a look at the roster that takes no seat and changes nothing. Checks in
order: first word `INSPECT` (else `BadFrame`); version equal to `VERSION` (else `Version`); a key
field present (else `BadFrame`); nothing after it (else `BadFrame`); the key `-` stands for the
empty key; the key must equal the server's `key` by §4.6 (else `Key`). An account server's key is
empty, so `INSPECT <version> -` works there.

### 4.6 key_matches

`fn key_matches(expected: &str, supplied: &str) -> bool`: true when the two are equal byte for byte.
When the lengths are equal, the time taken must not depend on where (or whether) they differ:
every byte pair is looked at, with no early exit. Different lengths may return false at once (the
length is not secret). Used for join keys, inspection keys, the launcher's key (B-c) and resume
tokens (§6.3).

### 4.7 invalid

A helper making an `io::Error` of kind `InvalidInput` with a message, for §3.4 and §3.11. The writer
may keep a helper or not.

## 5. The lobby

### 5.1 connect (Lobby)

A new connection number for a seat: numbers start at 1, go up by one, wrap around, and are never 0
(0 means "no connection"). The writer chooses the method's shape (no outside caller).

### 5.2 pose

`fn pose(&self, id: PlayerId) -> Option<romevi_session::Transform>`: the player's last accepted
transform (the `transform` of the player's stored `motion`), or none (no such player, no motion
yet, or motion without a transform).

### 5.3 remove

`fn remove(&mut self, id: PlayerId)`: free a seat. The seat is removed, the player is forgotten by
the routing buckets (`entities.routing.forget(id)`), and the player is removed from `players`. The
revision goes up by one only if a player was removed. Calling it for an unknown id changes nothing
else.

### 5.4 expire

`fn expire(&mut self, now: Instant)`: free (§5.3) every seat whose connection ended at least `GRACE`
before `now` (`left` set and `now - left >= GRACE`, saturating), logging each (§0.6). Seats that
are held, or ended less than `GRACE` ago, stay. The resource thread calls it every tick.

### 5.5 rewind_departures (test only)

`#[cfg(test)] fn rewind_departures(&mut self, by: Duration)`: move every seat's `left` instant `by`
into the past (where that instant can be represented; otherwise leave it), so tests need not sleep
through the grace time.

### 5.6 expire_lobby

`fn expire_lobby(&self, lobby: &mut Lobby)`, called with the lobby lock held. In this order:

1. `lobby.expire(now)` (§5.4).
2. Every seat that is held (`left` none), has not reported free roam (`loaded` none) and has waited
   at least `romevi_session::FREE_ROAM_WITHIN` (300 s) since `waiting`: log it (§0.6); record the
   removal for its connection (`removals.remove(connection, Removal::Story)`) so that its next
   request is answered `ERROR story`; close its connection with `Close::Story` (`hang_up`); free the
   seat (§5.3).
3. When the server requires the launcher: every seat (held or in grace) without a live lease
   (no lease, or `launchers.valid(lease, seat.profile)` false): close its connection with
   `Close::Launcher` (`hang_up`; nothing happens for a seat in grace, whose number is 0) and free the
   seat.

`join`, `resume`, `request_for` and `answer_sync` call it before they look at seats, so a seat whose
lease ended, or that expired, is gone before a duplicate-profile check or a token lookup.

### 5.7 requires_spawn

`fn requires_spawn(&self) -> bool`: whether a player enters the world only after a resource spawned
them: true on an account server, and on any server once the resource service is set.

## 6. Taking a seat

### 6.1 signed_in

`fn signed_in(&self, ticket: Option<&str>) -> Result<Option<(u64, String, String)>, Error>`: what a
launcher sign-in ticket proves: `(profile id, profile name, portal account)`.

- No ticket, or no accounts set: `Ok(None)`. (Without accounts a ticket is not checked at all.)
- Otherwise the ticket is checked by the accounts store's ticket key against the current Unix time
  in seconds; the profile it names must exist. Any failure (no key, bad, foreign, expired or
  changed ticket, unknown profile, a store error) is `Error::Ticket`.
- A banned profile (`is_banned`; a store error here is also `Ticket`) is `Error::Banned`.

### 6.2 join

`fn join(&self, frame: &str) -> Result<(Member<'_>, String), Error>`:
`JOIN <version> guest <name> <key> [ticket] [lease]`. On success: the new seat's member and its
resume token.

Fields, and checks in this order (each failing check returns its error and changes nothing):

| # | Check | Error |
|---|---|---|
| 1 | first word `JOIN` | `BadFrame` |
| 2 | version equals `VERSION` (any other, older or newer, is refused) | `Version` |
| 3 | the role word equals `PLAYER_ROLE` (`guest`); `host` or anything else | `BadFrame` |
| 4 | a name field, valid by `validate_name` (1 to 20 letters, digits, `-`, `_`) | `BadFrame` if missing, `Name` if invalid |
| 5 | a key field | `BadFrame` |
| 6 | optional fields: if the next field starts with `l1.` it is the lease and there is no ticket; otherwise it is the ticket and the field after it (if any) is the lease; any further field | `BadFrame` |
| 7 | the key `-` stands for empty; on a server without accounts the key must match `key` (§4.6) | `Key` |
| 8 | the ticket, if any: §6.1 | `Ticket`, `Banned` |
| 9 | `authorize_profile(profile)` (B-c): a banned profile; on an account server, no profile | `Banned`; `Ticket` |
| 10 | when the server requires the launcher: a lease given and `launchers.valid(lease, profile)` | `Launcher` |

The name shown: the profile's name when signed in and that name is a valid name; otherwise the name
from the frame.

Then, under the lobby lock:

| # | Step | Error |
|---|---|---|
| 11 | `expire_lobby` (§5.6) | |
| 12 | a signed-in profile already has a seat (held or in grace) | `Ticket` |
| 13 | the players number `capacity` or more | `Full` |
| 14 | the next player id has reached `romevi_session::entity::ENTITY_BASE` (2^20): player ids stay below entity ids | `Full` |
| 15 | with a lease: `launchers.bind(lease, id)` (fails if the lease is already bound, expired or banned) | `Launcher` |
| 16 | the player id is taken (ids are never reused; overflow of the counter is `Full`) | `Full` |

Then the player is added (`Player { id, name, motion: None }`), a token issued (`token::issue()`), a
new connection number taken (§5.1), and the seat added as §2.1 says for `JOIN` (lease, profile and
account as found), the revision goes up by one, and the join is logged (§0.6). After the lobby lock
is let go, a signed-in account is told to the money store (`money_seen(account)`: start amounts for
an account seen the first time). Return the member and the token.

Behaviour the owner's tests rely on: a ticket on a server without accounts proves nothing and is
not checked (`JOIN ... - t1.1.1.00` succeeds); on an account server with a lease bound to a player
whose game then dropped, a later `JOIN` with a new lease for the same profile succeeds once the old
lease is gone (step 11 frees the old seat first).

### 6.3 resume

`fn resume(&self, frame: &str) -> Result<(Member<'_>, String), Error>`: `RESUME <version> <token>`
takes a seat back on a new connection, within `GRACE` of losing the old one, or while the old one
is still open (it is then let go). The player id stays; the token is replaced.

| # | Check | Error |
|---|---|---|
| 1 | first word `RESUME` | `BadFrame` |
| 2 | version equals `VERSION` | `Version` |
| 3 | a token field of the shape `token::validate` accepts (32 lowercase hex digits) | `BadFrame` |
| 4 | nothing after it | `BadFrame` |
| 5 | under the lobby lock: `expire_lobby` (§5.6) | |
| 6 | the seat whose current token equals it. Compare the supplied token with **every** seat's token, each in constant time (§4.6), without stopping at a match, so the time taken does not tell which seat (if any) matched | `Key` if none |
| 7 | when the server requires the launcher: that seat's lease is live | `Launcher` |

Then: take a new connection number and a new token. If another connection still held the seat
(its number is not 0), close it with `Close::Replaced` (`hang_up`). Reset the seat as §2.1 says for
`RESUME` (new token and number, `left` none, `spawned` false, `loaded` none, `waiting` now, motion
checker restarted, new viewer, `heard` none, new datagram state); clear the player's stored motion;
the revision goes up by one; log it (§0.6). The world epoch, the player id, standing, profile,
account and lease are unchanged. The old token no longer works. Return the member and the new
token.

### 6.4 Member drop

When a control stream's member is dropped (the stream ended, for any reason):

1. Its connection number no longer acts for a seat: `unbind(connection)` (before taking the lobby
   lock).
2. Under the lobby lock: forget any pending removal for that connection (`removals.forget`).
3. If the server requires the launcher and this connection still holds the seat and the seat's
   lease is not live: log it (§0.6) and free the seat at once (§5.3). Done.
4. If the seat is gone, or held by another connection (it was resumed elsewhere): nothing more.
5. Otherwise keep the seat for `GRACE`: `left` = now, `connection` = 0, clear the player's stored
   motion, the revision goes up by one, log it (§0.6).

## 7. The control stream

### 7.1 serve_session

A game's control stream (first line not one of the others in §4.4).

1. One control stream per connection: if the link already had one (`link.control` set), answer
   `ERROR bad-frame` and end the stream. Otherwise mark it.
2. First word `RESUME`: §6.3; anything else: §6.2.
3. On failure: clear the link's mark (another attempt may come on the same connection), answer
   `ERROR <code>`, end the stream.
4. On success: bind the seat to the link (`Shared::bind(link, id, connection)`) **before** answering,
   then answer `JOINED <id> <token>` (the id as its number). From here the member lives until the
   stream ends.
5. Then serve requests until the stream ends. Wait for each next frame without a time limit
   (`Wire::read_next`). For each frame, in this order:
   1. A pending removal for this connection (`removals.take(connection)`): answer `ERROR <code>` of
      it (`kicked`, `banned`, `story`) and end the stream.
   2. Keep the gap (§1.1) since the previous request was taken (the first is measured from the
      `JOINED` answer).
   3. When the server requires the launcher: the seat's lease must be live; if not, answer the
      literal `ERROR launcher`, close the connection with `Close::Launcher` (`hang_up`), end the
      stream. (A failed lobby lock here ends the stream with `Error::Launcher`.)
   4. If this connection no longer holds the seat (it was taken back elsewhere; §7.2): end the
      stream without an answer.
   5. A frame whose first word is `PUSH`: `PUSH <length>` followed by `length` raw bytes of packets
      (`romevi_session::packet::ToServer`).
      - A missing or non-numeric length ends the stream (the writer may first answer
        `ERROR bad-frame`).
      - A field after the length, a length of 0, or a length over `packet::MAX_PACKET` (256 KiB):
        answer `ERROR bad-frame` and end the stream (the bytes that follow are not frames).
      - Read the bytes (`Wire::read_bytes`; an error ends the stream).
      - If the packet is one of the server's own (`own_packet(&Requester { id, connection },
        &packet)` returns an answer): answer `OK` or `ERROR <code>`.
      - Otherwise hand it to the resources (`push(id, connection, packet)`): `OK`, or
        `ERROR <code>`; with no resource service, `ERROR resource`.
   6. Any other frame: §7.3; answer the returned line, or `ERROR <code>`.

   A write error ends the stream. Whenever the stream ends, the member is dropped (§6.4).

Page files (`UI`, `BLOB`) are not control-stream requests: they are answered `ERROR frame` here
(§7.5), as an owner test checks.

### 7.2 holds_seat

Whether a member's connection still holds its seat: the seat exists and its connection number is
the member's. (No outside caller; the writer may fold it into §7.1.)

### 7.3 request

`fn request(&self, member: &Member<'_>, frame: &str) -> Result<String, Error>`: §7.5 for the
member's id and connection.

### 7.4 acts_for

Whether a requester's connection still acts for its seat: the seat exists, is held by this
connection number and has not ended (`left` none), else `Key`; and when the server requires the
launcher, the seat's lease is live, else `Launcher`. (A failed lobby lock: `Key` for the first,
`Launcher` for the second.) No outside caller.

### 7.5 request_for

One control-stream request of a requester:

1. §7.4 must pass (its error is the answer).
2. First word `RESOURCES` or `EVENT`: the resource service's answer to the frame
   (`frame(id, connection, frame)`). With no resource service: the exact frame `RESOURCES` is
   answered `RESOURCES 0`; anything else is `Error::Resource`.
3. Otherwise run `expire_lobby` (§5.6) under the lobby lock, then:
   - `POLL` with no further field: the roster for this player (§7.6).
   - `LOADED <epoch> free-roam`: the game is in world `epoch` in free roam.
     - The epoch must be a number (else `BadFrame`).
     - The next field must be exactly `romevi_session::FREE_ROAM` (`free-roam`); missing or anything
       else is `Error::Story` (log it, §0.6). (`LOADED 0` and `LOADED 0 story` are `Story`.)
     - A field after that is `BadFrame` (`LOADED 0 free-roam extra`).
     - If the epoch is the current world epoch and the seat exists: if the seat had not reported
       free roam before, log it (§0.6); set `loaded` to the epoch. A report for another epoch (an
       older world) changes nothing.
     - Answer `OK` in both cases.
   - Anything else (including `KEEPALIVE`, `DATAGRAM`, `SYNC ...`, `STORY ...`, `OBSERVE ...`,
     `PROGRESS ...`, `UI ...`, `BLOB ...`, `POLL x`): `BadFrame`, changing nothing.

### 7.6 state

`fn state(&self, viewer: Option<PlayerId>) -> Result<String, Error>`: the roster line (§7.7) under
the lobby lock. The viewer (`Some` for a member's `POLL`, `None` for `INSPECT` and tests) does not
change the answer.

### 7.7 encode_state (STATE)

The roster: `STATE <mode> <revision> <world epoch> <capacity>` followed, for every player in id
order, by ` <id>:<role>:<name>`, where `<mode>` is `romevi_session::MODE` (`free-roam`), `<role>` is
`PLAYER_ROLE` (`guest`), `<capacity>` the current slots. Single spaces; nothing else; no player
state (that travels in views). Players whose seat is in grace are listed too. The client reads it
with `romevi_session::parse_snapshot`. Example: `STATE free-roam 3 0 4 1:guest:alpha 2:guest:beta`.

## 8. The push and files streams

### 8.1 serve_pushes

`fn serve_pushes<S: Duplex>(&self, wire: &mut Wire<S>, id: PlayerId, connection: u64, pushed:
&Receiver<resources::Outgoing>) -> Result<(), Error>`: the push stream's frames for the seat
`(id, connection)` until it ends. `serve_listen` (surviving) has checked the request, found the
seat held by this connection and registered `pushed`'s sender.

1. Answer `LISTENING`.
2. If the relationship groups event exists (`relations_event()`), send `EVENTS <its token>`
   (`Event::token()`).
3. Then repeatedly:
   - Read the owner's settings (`world_settings()`), the features (`features()`) and the player's
     place (`place_of(id)`, giving a place and a stamp that changes when the bucket or its settings
     change).
   - Send the world's event when any of these holds: it was never sent on this stream; `CLOCK_EVERY`
     (60 s) passed since it was last sent; a `World` message came (below); the settings, the
     features or the stamp differ from those last sent. Sending it: with a world service, one frame
     `EVENTS <world event token> <features event token>`, the world event from
     `world.event_in(settings, &place)` and the features event from `features.event(world::now())`
     (an error from either ends the stream with it); without a world service nothing is written.
     Either way remember the time and the triple.
   - Wait for the next message on `pushed` for at most `romevi_session::push::SEAT_CHECK_EVERY`
     (2 s):

     | Message | Frame |
     |---|---|
     | `Events(tokens)` | `EVENTS ` followed by the tokens joined by single spaces |
     | `Packets(bytes)` | `DATA <byte count>` followed by the bytes (`Wire::write_with_bytes`) |
     | `World` | nothing now; the world's event is sent at the top of the loop |
     | none within the wait | if the seat is no longer held by this connection, or has ended (`left` set), end the stream (`Ok`) |
     | the channel is closed | end the stream (`Ok`) |

   A write error ends the stream with the error.

So a setting or bucket change reaches the game within one seat check (2 s), and a `World` message
at once.

### 8.2 serve_files (FILES)

`FILES <version>`: the files stream of the seat its connection holds; one per connection at a
time. In order:

| # | Check | Answer, then the stream ends |
|---|---|---|
| 1 | version equals `VERSION` | `ERROR version` |
| 2 | nothing after the version | `ERROR bad-frame` |
| 3 | the link holds a seat (`link.seat()`) | `ERROR key` |
| 4 | that seat is still this connection's (§7.4) | `ERROR <code>` (`key` or `launcher`) |
| 5 | no other files stream is open on the link (`link.files`); mark it open, and clear the mark when this stream ends, however it ends (`FilesOpen`) | `ERROR bad-frame` |

Then set the stream's send priority to `romevi_session::files::PRIORITY` (below every other stream,
so a page download never delays a request, a push or a view), answer `FILES`, and serve requests,
one at a time, each read without a time limit (`read_next`), keeping the gap (§1.1) measured as in
§7.1 (the first from the `FILES` answer):

| Request | Answer |
|---|---|
| first word `BLOB` | §7.4 must pass; then `DATA <length>` and the piece's bytes (§8.3) |
| first word `UI` | §7.4 must pass; then the resource service's answer line to the frame (`frame(id, connection, frame)`; with no service, `Error::Resource`) |
| anything else | `Error::BadFrame` |

Errors: an I/O error ends the stream with it; `Key` or `Launcher` (the seat was taken back on
another connection, or the lease ended) is answered `ERROR <code>` and ends the stream; any other
error is answered `ERROR <code>` and the stream goes on.

### 8.3 blob (BLOB)

`BLOB <hash> <offset>`: a piece of one of the running pages' files.

| Check | Error |
|---|---|
| a hash field | `BadFrame` |
| an offset that is a non-negative number | `BadFrame` |
| the hash is well formed (`romevi_session::resource::validate_hash`: 64 lowercase hex) | its error (`BadFrame`) |
| nothing after the offset | `BadFrame` |
| a file with that hash is in `blobs` (now; a failed read lock is `Resource`) | `Resource` |
| the offset is at most the file's length | `BadFrame` |

The piece: the file's bytes from the offset, at most `romevi_session::resource::ui::BLOB_CHUNK`
(256 KiB) of them (an offset equal to the length gives an empty piece). A file no running page has
is not served whatever its hash.

## 9. The sync answer (answer_sync)

`fn answer_sync(&self, member: &Requester, bytes: &[u8]) -> Result<Vec<u8>, Error>`: a game's sync
(its datagram's payload, `romevi_session::state::Sync` bytes) checked and kept, answered with its
view (`romevi_session::state::View` bytes). `Shared::sync` (surviving) calls it and counts its cost;
the datagram thread (B-f) calls `sync` after its own sequence and rate checks.

Requirements:

1. **Launcher.** When the server requires the launcher, the seat's lease must be live, else
   `Error::Launcher` (also when the seat does not exist or the lock fails).
2. **Seat.** Under the lobby lock, after `expire_lobby` (§5.6): the seat must exist, be held by this
   connection number and not have ended, else `Error::Key`.
3. **Decode.** Read the bytes with the seat's viewer (`viewer.lock().read(bytes)`, which keeps the
   sample as a delta baseline); its error is returned. Then the seat was heard now (`heard`).
4. **In the world.** The game is in the world when the seat reported free roam in the current epoch
   (`loaded == Some(world_epoch)`) and, if the server requires a spawn (§5.7), the seat is
   `spawned`.
5. **The transform.** The sync's sample, if any, is unpacked (`Packed::unpack`; its error is
   returned) and passed through `validate::sanitize`. The motion is `Motion { sequence: the sync's
   sequence, transform }`.
6. **Acceptance.** The motion is accepted only when all hold: it is newer than the player's stored
   motion (`Motion::is_newer_than`, or there is none; a missing player is `BadFrame`); the sync's
   epoch is the current world epoch; the game is in the world (4); and the seat's motion checker
   accepts it (`motion.accept(transform, now)`). The checker has side effects, so ask it only when
   the other three hold.
7. **When accepted:** store the motion on the player. If it has a transform, give it to the seat's
   standing (`standing.observe(pose, now, clock)`, with `clock` = `Shared::clock()`); a returned
   death is reported after the lock is let go (10). Tell the entity registry whether the player is
   in a vehicle now (in a vehicle = the transform has a ride, or its action has
   `romevi_session::action::IN_VEHICLE`; no transform = not in one): `entities.observe(id,
   in_vehicle, now)`; a returned `(entity, seat)` is a happening `Happening::Left { player, entity,
   seat }`.
8. **Entity reports.** Only from a game in the world whose sync is for the current epoch: for each
   of the sync's reports, note whether the entity was destroyed before; give the report to the
   registry (`entities.report(id, sync.sequence, report)`; skip it if refused); have the registry
   remember it at `clock` (`entities.remember`). If the entity was not destroyed before and is now:
   a ped gives `Happening::Died { entity, killer, weapon }` with `(killer, weapon)` from
   `npcs::credited(&entity.life, now)`; anything else gives `Happening::Destroyed { entity }`.
9. **Upkeep.** Add the happenings of `maintain_entities(&mut lobby, now)` (driving.rs).
10. **The view.** The viewer's position is the player's accepted pose (§5.2), but only for a game in
    the world whose sync is for the current epoch; otherwise none (it sees nobody). The others are
    every other player in the same routing bucket (`entities.routing.bucket_of`), each with its
    stored transform passed through its seat's `standing.apply` (health as the server keeps it;
    as stored when it has no seat); players without a transform are listed with none. The header
    is `views::Header { time: clock, revision: the lobby's revision, epoch: the world epoch }`.
    Take the entity candidates under the lobby lock (`views::candidates(id, at, &lobby.entities)`)
    and the seat's viewer (a clone of the `Arc`; a missing seat is `Key`); then let the lobby lock
    go, count the time it was held (`load.held(since)`, `since` = when the lock was taken), and
    make the view under the viewer's own lock only: `viewer.view_of(at, (&others, &candidates),
    header, sync.ack)`.
11. **After the lock.** If there were happenings, turn them into decisions
    (`referee::Decisions::default()`, `driving::told(happenings, &mut decisions)`) and send them
    (`Shared::send`). If the standing returned a death, `reported_death(id, death)`. Then
    `exposure(id)` (fire near the player). Return the view's bytes.

What the owner's tests check through this: a member that has not reported the current world sees
nobody; others are seen only within the view's radius and never oneself; an impossible jump is not
stored; health shown to others is the server's, risen only slowly after the game claims full health;
datagram syncs reach the other player; a server requiring the launcher refuses a seat whose lease
is gone (`Launcher`).

## 10. Crate documentation

The crate doc lines 6-10 and 14 are removed. They were the start and the end of the doc's second
paragraph, whose middle survives (the sentences "It keeps every player's health (`fights`) ...
(`LISTEN`, `push`)."). Write anew, in your own words: before those sentences (after a blank `//!`
line following line 5), that the client crate (`romevi-session`) knows only the wire format and
reports what the game observes, that this crate makes the decisions (who may join, which motion is
accepted, who sees whom), and that it speaks only its own protocol version
(`romevi_session::VERSION`) and refuses every other; after them, that nothing in the client may
depend on this crate.

## 11. Tests

### 11.1 lobby_tests::bind

`fn bind(capacity: usize) -> Server`: a server without accounts on loopback port 0 with the given
capacity and an empty key (`Server::bind`), panicking with a message if it fails.

### 11.2 lobby_tests::join

`fn join<'a>(shared: &'a Shared, frame: &str) -> Result<Member<'a>, Error>`: `shared.join(frame)`,
keeping only the member (tests that need the token call `Shared::join` themselves).

### 11.3 lobby_tests::sync

`fn sync(epoch: u64, sequence: u32, x: f32) -> Vec<u8>`: the bytes of a full sync with a pose at
`x` along the first axis and no combat: the surviving `sync_with(epoch, sequence, x, None)`.

### 11.4 quic_tests::pose

`fn pose(x: f32) -> Option<Transform>`: a transform at `x` along the first axis (other coordinates
and heading 0), always present.

### 11.5 surface::check_config_line

`pub fn check_config_line(line: &str) -> anyhow::Result<()>`: whether the server would start with a
server.cfg holding only `line`. Write the line, followed by a newline, as `server.cfg` in a new
temporary folder unique to this call (two calls at once, in one process or two, must not share
it); load it with `config::Settings::load` (the settings themselves are dropped); put the log's
level back as it was before loading (a `set verbosity ...` line changes it while it is read:
`log::level()` / `log::set_level`); remove the folder (an error removing it is returned); return
`Ok(())` when it loaded, else the load's error. `romevi-api`'s docs build calls it for every
documented directive and setting example.

New test (in `surface.rs` or its tests): a known good line (e.g. `sv_maxclients 8`) is `Ok`; a line
the reader refuses (e.g. `sv_maxclients 1000`) is `Err`; after checking `set verbosity debug` the
log level is the one before; no temporary folder is left behind.

### 11.6 Tests removed from lobby_tests.rs (write them anew from these descriptions)

a. **Other versions and roles are refused** (`other_protocol_versions_roles_and_story_frames_are_refused`):
   a server of 4 with one member. `JOIN` with each of the versions 3 to 17 and 19 (every one but
   18) is `Version`; `RESUME 4 <a well-formed token>` is `Version`; `JOIN <version> host ...` is
   `BadFrame`; the old story requests `STORY duo 32 4`, `OBSERVE 1 jason`, `PROGRESS 1 1` from the
   member are `BadFrame`; the inspection roster starts with `STATE free-roam ` and parses with
   capacity 4.

b. **A seat survives a dropped connection for the grace time**
   (`a_seat_survives_a_dropped_connection_for_the_grace_time`): a server of 4; two members, the
   first's token kept; a roster taken. Drop the first member: it is still listed. A well-formed
   unknown token is `Key`; `not-a-token` is `BadFrame`; the right token with version 4 is
   `Version`; the right token resumes the same id with a new token; the world epoch is unchanged;
   the old token is now `Key`. Resuming again with the new token while the previous member is
   still alive takes the seat over: the previous member no longer holds the seat, the new one
   does; dropping the previous member leaves the player listed. Drop the newest member, rewind
   departures by `GRACE`, make any request as the other member (`POLL`): the first player is gone.
   Drop the other member: still listed; rewind by `GRACE` and `expire(now)` under the lock: gone.

c. **The seat is kept for the whole reconnect window**
   (`a_dropped_seat_is_kept_for_the_whole_reconnect_window`): `GRACE` equals `RECONNECT_WINDOW`. A
   server of 2; a member joins and drops; rewind by the window less one second: `RESUME` with the
   token succeeds with the same id. Drop again; rewind by the whole window: `RESUME` with the
   (new) token is `Key`.

d. **Checked motion and only nearby players** (`members_get_checked_motion_and_only_nearby_players`):
   a server of 4; members `near`, `far`, `other` report `LOADED <epoch> free-roam` and sync at x 0,
   500 and 50. Each syncs again at the same place (sequence 2) and reads its view: `near` sees
   exactly `other`, `far` sees nobody, `other` sees exactly `near` (by name, players with a pose).
   A sync from `near` at x 5000 (sequence 3) is not stored: the kept positions stay 0, 500, 50 (the
   surviving `positions` helper). A new member that has not reported the world sees nobody in its
   view. The inspection roster lists 4 players and carries no player state.

e. **A sign-in ticket puts the profile's name on the player**
   (`a_sign_in_ticket_puts_the_profile_name_on_the_player`): a server of 4 without accounts:
   `JOIN ... early - t1.1.1.00` succeeds (not checked). Set accounts (in-memory store, the portal's
   test keys); sign in an account with display name `Autumn Leaf`; issue a ticket valid far into
   the future. A join with it shows the name `Autumn_Leaf` and records the profile id on the seat.
   An expired ticket, `t1.4d.ffffffff.00` and `nonsense` are each `Ticket`. A plain join without a
   ticket still succeeds. (Pick a different display name if you like; the point is the profile's
   name replacing the frame's.)

### 11.7 New tests to add

- `key_matches`: equal strings true; one byte different (first, middle, last) false; different
  lengths false; two empty strings true.
- `Member` drop on a server that requires the launcher: a member whose lease is no longer live is
  freed at once when dropped (no grace); with a live lease the seat is kept with `left` set and
  connection 0.
- `JOIN` field handling: a lease alone after the key (starting `l1.`) is taken as the lease; a
  ticket and a lease; a third optional field is `BadFrame`; the key `-` on a server with a key is
  `Key`, the right key succeeds; a duplicate signed-in profile is `Ticket`; a full server is `Full`
  before any id is used.
- `LOADED` for an older epoch is `OK` and leaves `loaded` unset.
- `STATE` lists players in id order, includes a player in grace, and shows the current capacity.
- `BLOB` with an offset past the end is `ERROR frame`; at the end, `DATA 0`.

### 11.8 Owner tests that stay and must pass unchanged

- `lobby_tests.rs`: `the_server_fills_to_its_capacity`, `the_upkeep_frames_of_the_old_protocol_are_gone`,
  `the_server_keeps_health_and_shows_its_own` (§9), `the_owner_and_listed_accounts_are_admins_and_no_one_else`
  (§6.2 with tickets), `only_games_in_free_roam_enter_the_world_and_stuck_ones_are_removed` (§7.5,
  §5.6), `a_spawn_ordered_at_join_reaches_a_game_that_reaches_free_roam_later` (§3.11, §6.2, push
  stream).
- `stream_tests.rs`: `a_look_at_the_server_works_over_any_stream` (§4.3-4.5, §7.7),
  `a_game_plays_over_in_memory_streams` (§7.1, §6.3, §6.4, §8.1: `ERROR key` before a seat, a
  second control stream `ERROR bad-frame`, `LISTEN` with a token `ERROR bad-frame`, `LISTENING`,
  old frames refused), `voice_attaches_over_any_stream` (§4.4),
  `an_oversized_push_or_line_ends_the_stream_and_requests_keep_their_gap` (§7.1, §1.1).
- `quic_tests.rs`: every test (§3, §4.1, §4.2, §6.3 `Close::Replaced`, §5.5, §8.2 including
  `ERROR frame` for `BLOB`/`UI` on the control stream, `ERROR version` and `ERROR bad-frame` on
  `FILES`, one files stream at a time, the gap, `ERROR resource`).
- `launcher.rs` tests: `account_access_needs_a_real_profile_and_a_live_lease`,
  `a_game_whose_lease_ended_joins_again_with_a_new_one` (resume after the lease is gone is `Key`),
  `every_player_joins_alike_and_no_one_hosts`, `a_launcher_that_shows_prompts_hears_its_players_profile_asks`.
- `datagrams/tests.rs` (all three), `discovery.rs` tests, `money/tests.rs`, `resources/tests.rs`,
  `resources/players/*`, `referee.rs`, `driving/tests.rs`, `blasts/tests.rs`, `buckets/tests.rs`,
  `npcs/tests.rs`, `streets/tests.rs` and `tests/*_network.rs`: they join, request, sync and run
  servers through these interfaces.
