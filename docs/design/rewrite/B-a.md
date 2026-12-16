# B-a: Session protocol, client side (rewrite specification)

Package B-a of phase B (`licensing/PLAN.md`, section 7). This is everything the writer gets
besides the tree with the listed items removed. Stubs in the tree say `todo!("B-a §<n> <item>")`
(or, for a type or constant, a `// B-a §<n> <item>` comment) with the section numbers used here.

Nothing in this package may change what travels on the network. Protocol 18, the portal, the
launcher and every game and server already shipped must keep working with the rewritten crate.
Every wire word, line format, error word, size bound and version number below is an interface:
keep it exactly as written here.

## 0. Overview

### 0.1 Files

All in `crates/romevi-session/` unless said otherwise.

| File | What is removed |
|---|---|
| `Cargo.toml` | the whole manifest (§17) |
| `src/lib.rs` | the crate doc, the first paragraph of `VERSION`'s doc, five constants, `PlayerId`, `Player`, `Snapshot`, `Error` with `code`/`from_code`, the form checks, `Connection` (struct) and its joining, resuming, roster and `LOADED` methods, `parse_snapshot`, `parse_field`, one test |
| `src/motion.rs` | everything except `Gait::from_u8`, the action flags `MELEE`, `RELOADING`, `CLIMBING`, `KNOWN`, `Transform::with_model`, `Transform::model` and the test `sequences_wrap` |
| `src/resource.rs` | the module doc line, six limits, `ResourceInfo`, `validate_name`, `validate_path`, `check_path`, `validate_hash`, `hash`, `encode`, `decode`, `Event` and its methods, one test |
| `src/resource/requests.rs` | everything after the module doc |
| `src/resource/cache.rs` | `CachedResource`, `version_hash` |
| `src/resource/ui.rs` | `check_path`, `UiIndex::encode` |
| `src/resource/ui_cache.rs` | `UiCache::new` |
| `src/shared_world.rs` | `Environment` (struct), `Environment::parse`, the held environment, `clear`, `current`, `receive`, the contention test |
| `src/features.rs` | `Features::parse`, `clear`, `current`, `receive` |
| `src/datagram.rs` | `CHUNK`, `MAX_PARTS`, `MOTION`, `Packet`, `encode`, `decode`, the reassembly, `Lane`, one test |
| `src/discovery.rs` | the module doc, `TIMEOUT`, `Info`, `Info::valid`, `encode`, `decode`, `exchange`, one test |
| `src/inspect.rs` | the module doc, `inspect` |
| `src/wire.rs` | `Wire`'s doc, `Wire::into_inner`, `Wire::read`, `Wire::write`, `Wire::read_data` |
| `src/files.rs` | `Files::ui` |
| `src/packet.rs` | the private `encode` helper |
| `src/entity.rs` | one doc line of `Body`, `Body::valid` |
| `src/state.rs` | the test fixture `full` |

Nothing in `crates/romevi-client/` is part of the rewrite (see the removal manifest for why the
flagged items there stay).

### 0.2 Items removed (one line each)

- §1 `lib.rs`: crate doc; `DEFAULT_ADDRESS`, `FRAME_LIMIT`, `MAX_PLAYERS`, `CONNECT_TIMEOUT`, `FRAME_TIMEOUT`; `PlayerId` (`new`, `get`, `Display`); `Player`; `Snapshot`; `Error`; `Error::code`; `Error::from_code`; `word`; `validate_name`; `validate_ticket`; `validate_key`; `check_token`; `parse_joined`; `Connection` (struct); `Connection::join`, `join_as`, `join_with_launcher`, `resume`, `join_over`, `snapshot`, `report_loaded`, `acknowledged`; `parse_snapshot`; `parse_field`; test `joined_carries_an_opaque_token`.
- §2 `motion.rs`: `Gait`; action flags `JUMPING` to `IN_VEHICLE`; `Action`, `Action::has`; `DRIVER`; `MAX_SEAT`; `Ride`, `Ride::valid`, `Ride::drives`; `Combat`, `Combat::valid`; `Transform` (struct); `Transform::new`, `with_action`, `with_ride`, `with_combat`, `action`, `ride`, `combat`, `position`, `heading`; `Motion`; `Motion::is_newer_than`; `newer`; test `rides_and_combat_out_of_range_are_refused`.
- §3 `resource.rs`: module doc line; `MAX_PAYLOAD`, `MAX_PENDING`, `MAX_EVENTS_PER_SECOND`, `MAX_FILE`, `MAX_RESOURCES`, `MAX_FILES`; `ResourceInfo`; `validate_name`; `validate_path`; `check_path`; `validate_hash`; `hash`; `encode`; `decode`; `Event`; `Event::new`, `token`, `parse`, `request`, `from_request`; test `paths_names_events_are_bounded`.
- §4 `resource/requests.rs`: `fields`; `Connection::resources`; `Connection::send_event`.
- §5 `resource/cache.rs`: `CachedResource`; `version_hash`.
- §6 `resource/ui.rs`: `check_path`; `UiIndex::encode`.
- §7 `resource/ui_cache.rs`: `UiCache::new`.
- §8 `shared_world.rs`: `Environment`; `Environment::parse`; the held environment; `clear`; `current`; `receive`; `contention_tests`.
- §9 `features.rs`: `Features::parse`; `clear`; `current`; `receive`.
- §10 `datagram.rs`: `CHUNK`; `MAX_PARTS`; `MOTION`; `Packet` (and its private check); `encode`; `decode`; `Partial`/`Reassembly`; `Lane` and its methods; test `loss_reordering_and_replay_cannot_replace_newer_complete_state`.
- §11 `discovery.rs`: module doc; `TIMEOUT`; `Info`; `Info::valid`; `encode`; `decode`; `exchange`; test `metadata_is_bounded_and_contains_no_session_secrets`.
- §12 `inspect.rs`: module doc; `inspect`.
- §13 `wire.rs`: doc of `Wire`; `Wire::into_inner`; `Wire::read`; `Wire::write`; `Wire::read_data`.
- §14 `files.rs`: `Files::ui`.
- §15 `packet.rs`: private `encode`.
- §16 `entity.rs`: doc line of `Body::rotation`; `Body::valid`. `state.rs`: test fixture `full`.
- §17 `Cargo.toml`.

### 0.3 Names and signatures that must stay

The stubs carry these; keep visibility, names, parameters, return types, derives and field lists
exactly. "Callers" are surviving code in this crate, `romevi-server`, `romevi-client`,
`romevi-script`, `romevi-api`, `romevi-nui` and their tests.

| Item | Signature |
|---|---|
| `DEFAULT_ADDRESS` | `pub const DEFAULT_ADDRESS: &str = "127.0.0.1:46060";` |
| `FRAME_LIMIT` | `pub const FRAME_LIMIT: usize = 8192;` |
| `MAX_PLAYERS` | `pub const MAX_PLAYERS: usize = 8;` |
| `CONNECT_TIMEOUT` | `const CONNECT_TIMEOUT: Duration` = 3 seconds (crate-private; used by `files.rs`, `push.rs`, `inspect.rs`) |
| `FRAME_TIMEOUT` | `const FRAME_TIMEOUT: Duration` = 5 seconds (crate-private; used by `wire.rs`) |
| `PlayerId` | `#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)] pub struct PlayerId(u64);` with `pub const fn new(value: u64) -> Self`, `pub const fn get(self) -> u64`, `impl Display` |
| `Player` | `#[derive(Clone, Debug, PartialEq)] pub struct Player { pub id: PlayerId, pub name: String, pub motion: Option<Motion> }` |
| `Snapshot` | `#[derive(Clone, Debug, PartialEq)] pub struct Snapshot { pub revision: u64, pub world_epoch: u64, pub capacity: usize, pub players: Vec<Player> }` |
| `Error` | `#[derive(Debug, thiserror::Error)] pub enum Error` with the 14 variants of §1.6 (`Io(io::Error)` and 13 unit variants) |
| `Error::code` | `pub const fn code(&self) -> &'static str` |
| `Error::from_code` | `pub fn from_code(value: &str) -> Self` |
| `validate_name` | `pub fn validate_name(value: &str) -> Result<(), Error>` |
| `validate_ticket` | `pub fn validate_ticket(value: &str) -> Result<(), Error>` |
| `validate_key` | `pub fn validate_key(value: &str) -> Result<(), Error>` |
| `Connection` | `pub struct Connection { quic: romevi_quic::Connection, wire: Wire, lane: datagram::Lane, deltas: Deltas, pub player_id: PlayerId, address: SocketAddr, trust: Trust, token: String }` (the surviving methods use every field) |
| `Connection::join` | `pub fn join(address: SocketAddr, name: &str, key: &str) -> Result<Self, Error>` |
| `Connection::join_as` | `pub fn join_as(address: SocketAddr, name: &str, key: &str, ticket: Option<&str>) -> Result<Self, Error>` |
| `Connection::join_with_launcher` | `pub fn join_with_launcher(address: SocketAddr, trust: Trust, name: &str, key: &str, ticket: Option<&str>, launcher: Option<&str>) -> Result<Self, Error>` |
| `Connection::resume` | `pub fn resume(&mut self) -> Result<(), Error>` |
| `Connection::join_over` | `pub fn join_over(quic: romevi_quic::Connection, name: &str, key: &str) -> Result<Self, Error>` |
| `Connection::snapshot` | `pub fn snapshot(&mut self) -> Result<Snapshot, Error>` |
| `Connection::report_loaded` | `pub fn report_loaded(&mut self, world_epoch: u64) -> Result<(), Error>` |
| `Connection::acknowledged` | `fn acknowledged(&mut self) -> Result<(), Error>` (private; `push_all`, `report_loaded`, `send_event` call it) |
| `parse_snapshot` | `pub fn parse_snapshot(frame: &str) -> Result<Snapshot, Error>` |
| `parse_field` | `pub fn parse_field<T: FromStr>(field: Option<&str>) -> Result<T, Error>` |
| `Gait` | `#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)] pub enum Gait { #[default] Still, Walk, Run, Sprint }` with discriminants 0, 1, 2, 3 (packed with `as u8`) |
| `action::JUMPING` .. `action::IN_VEHICLE` | `pub const NAME: u16 = <bit>` (§2.2) |
| `Action` | `#[derive(Clone, Copy, Debug, Default, PartialEq)] pub struct Action { pub velocity: [f32; 3], pub gait: Gait, pub flags: u16 }`; `pub const fn has(&self, flag: u16) -> bool` |
| `DRIVER`, `MAX_SEAT` | `pub const DRIVER: i8 = -1;`, `pub const MAX_SEAT: i8 = 15;` |
| `Ride` | `#[derive(Clone, Copy, Debug, PartialEq)] pub struct Ride { pub model: u64, pub seat: i8, pub position: [f32; 3], pub rotation: [f32; 3], pub velocity: [f32; 3] }`; `pub const fn drives(&self) -> bool` |
| `Combat` | `#[derive(Clone, Copy, Debug, Default, PartialEq)] pub struct Combat { pub weapon: u32, pub health: u16, pub max_health: u16, pub aim: Option<[f32; 3]> }` |
| `Transform` | `#[derive(Clone, Copy, Debug, PartialEq)] pub struct Transform { position: [f32; 3], heading: f32, action: Action, model: u64, ride: Option<Ride>, combat: Option<Combat> }` (`with_model`/`model` stay and use `model`) |
| `Transform` methods | `pub fn new(position: [f32; 3], heading: f32) -> Result<Self, Error>`; `pub fn with_action(self, action: Action) -> Result<Self, Error>`; `pub fn with_ride(self, ride: Option<Ride>) -> Result<Self, Error>`; `pub fn with_combat(self, combat: Option<Combat>) -> Result<Self, Error>`; `pub const fn action(self) -> Action`; `pub const fn ride(self) -> Option<Ride>`; `pub const fn combat(self) -> Option<Combat>`; `pub const fn position(self) -> [f32; 3]`; `pub const fn heading(self) -> f32` |
| `Motion` | `#[derive(Clone, Copy, Debug, PartialEq)] pub struct Motion { pub sequence: u32, pub transform: Option<Transform> }`; `pub const fn is_newer_than(self, old: Self) -> bool` |
| `motion::newer` | `pub(crate) const fn newer(a: u32, b: u32) -> bool` (used by `lib.rs` `Deltas`) |
| `resource` limits | `pub const MAX_PAYLOAD: usize = 4096;` `MAX_PENDING = 32`, `MAX_EVENTS_PER_SECOND = 20`, `MAX_FILE = 1024 * 1024`, `MAX_RESOURCES = 64`, `MAX_FILES = 64` (all `pub const …: usize`) |
| `ResourceInfo` | `#[derive(Clone, Debug, PartialEq, Eq)] pub struct ResourceInfo { pub name: String, pub version_hash: String }` |
| `resource::validate_name` / `validate_path` / `validate_hash` | `pub fn …(x: &str) -> Result<(), Error>` |
| `resource::check_path` | `pub fn check_path(path: &str) -> Result<(), PathProblem>` |
| `resource::hash` | `pub fn hash(bytes: &[u8]) -> String` |
| `resource::encode` / `decode` | `pub fn encode(bytes: &[u8]) -> String`; `pub fn decode(text: &str) -> Result<Vec<u8>, Error>` |
| `Event` | `#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] pub struct Event { pub name: String, pub args: Vec<serde_json::Value> }` |
| `Event` methods | `pub fn new(name: &str, args: Vec<serde_json::Value>) -> Result<Self, Error>`; `pub fn token(&self) -> Result<String, Error>`; `pub fn parse(token: &str) -> Result<Self, Error>`; `pub fn request(&self) -> Result<String, Error>`; `pub fn from_request(name: &str, payload: &str) -> Result<Self, Error>` |
| `Connection::resources` / `send_event` | `pub fn resources(&mut self) -> Result<Vec<ResourceInfo>, Error>`; `pub fn send_event(&mut self, event: &Event) -> Result<(), Error>` |
| `cache::CachedResource` | `pub struct CachedResource { pub info: ResourceInfo, pub files: BTreeMap<String, Vec<u8>> }` (no derives) |
| `cache::version_hash` | `pub fn version_hash(files: &BTreeMap<String, Vec<u8>>) -> String` |
| `ui::check_path` | `pub fn check_path(path: &str) -> Result<(), PathProblem>` |
| `UiIndex::encode` | `pub fn encode(&self) -> Result<Vec<u8>, Error>` |
| `UiCache::new` | `pub fn new(home: &Path, server: &str) -> Result<Self, Error>` |
| `shared_world::Environment` | see §8.1 (fields and serde attributes are the wire format) |
| `Environment::parse` | `pub fn parse(value: &serde_json::Value) -> Result<Self, Error>` |
| `shared_world::clear` / `current` / `receive` | `pub fn clear()`; `pub fn current() -> Option<Environment>`; `pub fn receive(events: &[Event]) -> Result<(), Error>` |
| `Features::parse` | `pub fn parse(value: &serde_json::Value) -> Result<Self, Error>` |
| `features::clear` / `current` / `receive` | `pub fn clear()`; `pub fn current() -> Option<Features>`; `pub fn receive(events: &[Event]) -> Result<(), Error>` |
| `datagram` constants | `pub const CHUNK: usize = 1000;` `pub const MAX_PARTS: u8 = 9;` `pub const MOTION: u8 = 0;` |
| `datagram::Packet` | `#[derive(Debug, PartialEq, Eq)] pub struct Packet<'a> { pub lane: u8, pub response: bool, pub sequence: u32, pub part: u8, pub count: u8, pub payload: &'a [u8] }` |
| `datagram::encode` / `decode` | `pub fn encode(packet: &Packet<'_>) -> Result<Vec<u8>, Error>`; `pub fn decode(bytes: &[u8]) -> Result<Packet<'_>, Error>` |
| `datagram::Lane` | `pub(crate) struct Lane` with `pub(crate) fn new(now: Instant) -> Self`, `pub(crate) fn take(&mut self) -> Vec<Vec<u8>>`, `pub(crate) fn outgoing(&mut self, lane: u8, frame: &[u8], now: Instant) -> Result<Option<(u32, Vec<u8>)>, Error>`, `pub(crate) fn sent(&mut self, lane: u8, sequence: u32, delivered: bool, now: Instant)`, `pub(crate) fn incoming(&mut self, bytes: &[u8], now: Instant) -> Result<(), Error>` |
| `discovery::TIMEOUT` | `pub const TIMEOUT: Duration` = 2 seconds |
| `discovery::Info` | see §11.2 |
| `Info::valid` | `pub fn valid(&self) -> bool` |
| `discovery::encode` / `decode` / `exchange` | `pub fn encode<T: Serialize>(value: &T) -> Result<String, Error>`; `pub fn decode<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, Error>`; `pub fn exchange(address: SocketAddr, trust: Trust, line: &str) -> Result<String, Error>` |
| `inspect` | `pub fn inspect(address: SocketAddr, trust: romevi_quic::Trust, key: &str) -> Result<Snapshot, Error>` (re-exported at the crate root) |
| `Wire` methods | `pub fn into_inner(self) -> S`; `pub fn read(&mut self) -> Result<String, Error>`; `pub fn write(&mut self, frame: &str) -> Result<(), Error>`; `pub fn read_data(&mut self) -> Result<Vec<u8>, Error>` (in `impl<S: Duplex> Wire<S>`) |
| `Files::ui` | `pub fn ui(&mut self, name: &str) -> Result<Option<ui::UiEntry>, Error>` (in `impl<S: Duplex> Files<S>`) |
| `packet::encode` | `fn encode<T: Serialize>(packet: &T) -> Result<Vec<u8>, Error>` (private) |
| `Body::valid` | `pub fn valid(&self) -> bool` |
| `state::tests::full` | `fn full() -> Transform` (test helper) |

### 0.4 What the writer must know about the surrounding code

- **The crate.** `romevi-session` is the client half of the session protocol and the home of its
  formats; `romevi-server` uses the same types and parsers for the server half. The server is not
  part of this package, but every server test that talks to a game (`src/quic_tests.rs`,
  `src/stream_tests.rs`, `src/lobby_tests.rs`, `src/datagrams/tests.rs`, `src/discovery.rs`,
  `src/launcher.rs` tests, `src/resources/tests.rs`, the `tests/*_network.rs` files) goes through
  the items here and must keep passing.
- **The transport** is `romevi-quic` (a crate of the owner's, not changed). The items here use:
  `romevi_quic::Endpoint::client_for(address, config)`, `Endpoint::connect(address, trust)`,
  `Config::game()` and its public `connect_timeout` field, `Connection::open_bi(deadline)`,
  `Connection::remote_address()`, `Connection::server_key()`, `Stream::write_all(bytes, deadline)`,
  `Stream::read(buffer, deadline)`, `Trust::{Loopback, Key}`, `Reason`, `Close`. The crate root
  already has `connect(address, trust)` (a new QUIC connection on its own endpoint) and
  `control(address, trust)` (a connection plus its first stream wrapped in a `Wire`, opened within
  `CONNECT_TIMEOUT`); both stay.
- **Errors from I/O.** The crate root keeps `impl From<io::Error> for Error` and
  `impl From<Reason> for Error`. Any `io::Error` converted to `Error` goes through it: a connection
  the server closed with one of ROME VI's close codes reads as that error (QUIC application close
  code 1 → `Kicked`, 2 → `Banned`, 3 → `Story`, 4 → `Launcher`, 7 or a refused connection →
  `Full`; 0 left, 5 replaced and 6 stopping stay `Io`), a server whose key is not the pinned one
  reads as `Identity`, no common ALPN reads as `Version`, anything else stays `Io`. So the items
  below report transport failures simply by converting their `io::Error`s; they need no mapping of
  their own.
- **`Wire`** (`wire.rs`) is a tuple struct over a `BufReader<S>` of a `Duplex` stream
  (`pub struct Wire<S = romevi_quic::Stream>(BufReader<S>)`). `Wire::over`, `read_next`,
  `read_bytes`, `write_with_bytes` and `set_priority` stay and share the buffered reader with the
  removed `read`, `write`, `read_data` and `into_inner`: bytes a read has buffered past a frame's
  newline belong to the next read, whichever method makes it.
- **Deltas.** `Connection`'s surviving methods (`synchronize*`, `send_sync`, `receive`, `views`,
  `files`, `listen`, `push`, `push_all`, `rebind`, `server_key`, `closed`, `open_stream`) and the
  private `Deltas` stay. `resume` must reset `deltas` with `Deltas::clear` and give the connection
  a new `Lane`.
- **Owner docs** that describe the same behaviour: `docs/framework/README.md` ("How a game session
  starts", "Push stream", "Losing the connection", "The server's world", "Pages (NUI)"), the
  protocol history in the doc of `VERSION` in `lib.rs` (from its second paragraph on, which stays),
  the module docs of `datagram.rs`, `shared_world.rs`, `features.rs`, `files.rs`, `push.rs`, and the
  player- and owner-facing message tables in `docs/site/players/joining.md` and
  `docs/site/owners/troubleshooting.md`, which quote the error messages of §1.6.

---

## 1. `src/lib.rs`

### 1.1 Crate documentation

The removed crate doc (top of the file) and the first paragraph of the doc of `VERSION` are
written anew. Facts to state: the crate is ROME VI's private session protocol, client side only;
it holds the message types and their formats and the game's `Connection`; the client reports what
its game observes and applies what the server decides, deciding nothing itself; the dedicated
server and all its rules live in `romevi-server`, which depends on this crate (never the other
way round); the format functions are public so the server can share them, and they only check that
a message is well formed. The remaining paragraphs of `VERSION`'s doc (the transport, the streams,
the protocol history) are the owner's and stay below the new first paragraph.

### 1.2 Constants

| Name | Value | Meaning |
|---|---|---|
| `DEFAULT_ADDRESS` | `"127.0.0.1:46060"` | where a server listens when its owner sets nothing (`romevi-server`'s config and binary, `romevi-api`) |
| `FRAME_LIMIT` | `8192` | the most bytes of one text frame, newline not counted |
| `MAX_PLAYERS` | `8` | the players a server holds unless its owner raises `max_players` (up to `PLAYER_CEILING`) |
| `CONNECT_TIMEOUT` | 3 seconds | deadline for opening a stream on a connection (control, files, push, voice, inspect) |
| `FRAME_TIMEOUT` | 5 seconds | the time one whole frame may take to arrive, and the write timeout of a `Wire` |

`VERSION` (`"18"`), `PLAYER_CEILING` (128), `MODE` (`"free-roam"`), `PLAYER_ROLE` (`"guest"`),
`FREE_ROAM` (`"free-roam"`), `FREE_ROAM_WITHIN`, `RECONNECT_WINDOW` and `MAX_DATA` stay as they
are and are used below.

### 1.3 `PlayerId`

A player's number, issued by the server; a game only reads it. A newtype over `u64` with the
derives of §0.3. `new` wraps a number, `get` returns it (both `const`). `Display` writes the number
in decimal, nothing else (it is how ids appear on the wire, e.g. in `STATE` and `JOINED`).

### 1.4 `Player`

One roster entry: `id`, `name`, and `motion` (the player's latest motion as the server keeps it;
always `None` in a roster read from `STATE`, because players' state travels in views).

### 1.5 `Snapshot`

The roster as `STATE` carries it: `revision` (the roster's revision), `world_epoch`, `capacity`
(the server's seats) and `players` in the order the frame lists them.

### 1.6 `Error`

The session's error kinds. Each unit variant has a fixed message (its `Display`), which players and
owners see and which the owner's docs quote; `Io` shows the I/O error's own text (transparent).

| Variant | Message (exact) |
|---|---|
| `Io(io::Error)` | the inner error's text |
| `BadFrame` | `invalid session message` |
| `Version` | `incompatible session protocol` |
| `Name` | `invalid player name (1–20 letters, digits, hyphens or underscores)` (the dash is U+2013) |
| `Key` | `invalid session key` |
| `Launcher` | `Keep launcher open to play online.` |
| `Kicked` | `You were removed from this server by an administrator.` |
| `Banned` | `This account is banned from this server.` |
| `Full` | `the server is full` |
| `Ticket` | `the sign-in ticket is not valid or has expired` |
| `Rate` | `script event rate exceeded` |
| `Resource` | `script resource is unavailable` |
| `Story` | `Your game did not leave the story for free roam. Restart it from the launcher.` |
| `Identity` | `This server's identity does not match what the ROME VI portal lists. You were not connected. Try again in a minute; if it stays, tell the server's owner.` |

`Io` has no automatic `From` conversion: the crate root's own `From<io::Error>` (§0.4) is the only
one. The order in which the variants are declared is the writer's choice.

### 1.7 `Error::code`

The word that follows `ERROR` on the wire for each kind (a `const fn`):

| Variant | Word |
|---|---|
| `Io`, `BadFrame` | `frame` |
| `Version` | `version` |
| `Name` | `name` |
| `Key` | `key` |
| `Launcher` | `launcher` |
| `Kicked` | `kicked` |
| `Banned` | `banned` |
| `Full` | `full` |
| `Ticket` | `ticket` |
| `Rate` | `rate` |
| `Resource` | `resource` |
| `Story` | `story` |
| `Identity` | `identity` |

### 1.8 `Error::from_code`

The reverse: each word of the table above but `frame` gives its variant; every other word
(`frame`, `bad-frame`, `accounts-off`, `host-present`, an empty string, a word in another case)
gives `BadFrame`. Exact, case-sensitive match.

### 1.9 `validate_name`

A player name is 1 to 20 bytes, each an ASCII letter, digit, `-` or `_`. Anything else is
`Err(Error::Name)`.

### 1.10 `validate_ticket`

A launcher sign-in ticket as the game forwards it (its text form is `t1.<id>.<expiry>.<mac>`, which
only the server checks): 1 to 128 bytes, each an ASCII letter, digit or `.`. Otherwise
`Err(Error::Ticket)`.

### 1.11 `validate_key`

A server's guest key: either empty (an open server) or 16 to 64 bytes, each an ASCII letter,
digit, `-` or `_`. Otherwise `Err(Error::Key)`.

### 1.12 `check_token` (private) and the shared word check

A session token as a game holds it is opaque: one word of 1 to 64 bytes, each an ASCII letter,
digit, `-` or `_`; it is sent back exactly as received. A token of another form is
`Err(Error::BadFrame)`. Whether the three checks of §1.9, §1.11 and this one share a helper (the
removed private `word`) is the writer's choice.

### 1.13 `parse_joined` (private)

Reads the server's answer to `JOIN` or `RESUME`. Fields are separated by runs of whitespace.

- First field `ERROR`: the result is `Err(Error::from_code(second field))`; no second field is
  `BadFrame`. Fields after the code are ignored.
- First field `JOINED`: then exactly two more fields, the player id (decimal `u64`, as
  `parse_field` reads it) and the token (§1.12). A missing or bad id, a missing or bad token, or
  any field after the token is `BadFrame`. The result is the id and the token.
- Any other first field, or an empty frame: `BadFrame`.

### 1.14 `Connection` (struct)

A game's connection to one server: the QUIC connection, the control stream's `Wire`, the `MOTION`
lane of its datagrams (§10.6), the deltas state, the seat's `player_id` (public), the server's
address, how the server is trusted (kept so that `resume` trusts the same key again), and the
session token. The token is secret: never logged, shown or sent anywhere but to this server in
`RESUME`.

### 1.15 `Connection::join`

Joins a server on this PC (a test, a tool beside the server): the same as `join_as` with no ticket.

### 1.16 `Connection::join_as`

The same as `join_with_launcher` with `Trust::Loopback` (whatever key the server has; the
transport refuses a non-loopback address with this trust) and no launcher lease.

### 1.17 `Connection::join_with_launcher`

Joins the server at `address`, trusted as `trust` says, with an optional sign-in ticket and an
optional launcher lease.

1. Checks, in this order, before anything is connected or sent: `name` with `validate_name`
   (`Name`), `key` with `validate_key` (`Key`), the ticket if given with `validate_ticket`
   (`Ticket`), the lease if given: exactly 67 bytes, starting with `l1.`, the other 64 bytes ASCII
   hex digits of either case; any other lease is `Err(Error::Launcher)`.
2. Opens the connection and its control stream (`control`, the crate root's helper). A wrong
   server key fails here with `Identity` and nothing is sent; an unreachable server is `Io`.
3. Writes one frame:
   `JOIN 18 guest <name> <key> [<ticket>] [<lease>]`, that is the word `JOIN`, `VERSION`,
   `PLAYER_ROLE`, the name, the key or `-` when the key is empty, then the ticket if given, then
   the lease if given, single spaces between fields. (The server tells a lease from a ticket by
   its `l1.` prefix.)
4. Reads one frame and reads it with `parse_joined`. An `ERROR` answer is that error (e.g.
   `version`, `key`, `full`, `ticket`, `launcher`, `banned`, `name`).
5. Returns the `Connection`: the QUIC connection, the control `Wire`, a new `Lane` started now, empty
   deltas (`Deltas::default()`), the id and token from the answer, `address` and `trust`.

### 1.18 `Connection::resume`

Takes the same seat back on a new connection after this one failed (the server keeps a dropped
seat for its grace time, `RECONNECT_WINDOW`; after that this fails and the game must join again).

1. Opens a new connection and control stream to the same address with the same trust (`control`).
2. Writes `RESUME 18 <token>` (the word, `VERSION`, the current token).
3. Reads the answer with `parse_joined`. An `ERROR` answer is that error. A `JOINED` answer whose
   id is not this connection's `player_id` is `BadFrame`.
4. Only on success: the connection, the control `Wire` and the token are replaced by the new ones
   (the server issues a new token each time), the lane starts anew (`Lane::new(now)`) and the
   deltas are cleared (`Deltas::clear`). On any failure the `Connection` is left as it was.

Streams opened on the old connection (push, files) are not reopened here; their owners reopen
them.

### 1.19 `Connection::join_over`

Joins on a QUIC connection the caller already made (a tool's own endpoint, a test's lossy link).

1. Checks `name` (`Name`) and `key` (`Key`) as in §1.17.
2. The address is the connection's remote address; a connection without one is
   `Err(Error::Identity)`. The trust kept for `resume` is `Trust::Key` of the key the connection
   proved, or `Trust::Loopback` when it proved none.
3. Opens a bidirectional stream within `CONNECT_TIMEOUT`, wraps it with `Wire::over`.
4. Writes `JOIN 18 guest <name> <key or ->` (no ticket, no lease), reads the answer with
   `parse_joined`, and returns the `Connection` as in §1.17 step 5.

### 1.20 `Connection::snapshot`

Writes `POLL` on the control stream, reads one frame and returns `parse_snapshot` of it.

### 1.21 `Connection::report_loaded`

Tells the server the game is in the world of `world_epoch` in free roam (its story ended): writes
`LOADED <world_epoch> free-roam` (the epoch in decimal, then `FREE_ROAM`), then waits for the
acknowledgement (§1.22). The server refuses a `LOADED` without `free-roam` with `ERROR story`;
until a game has said this, the server sends it no other player and ignores its state.

### 1.22 `Connection::acknowledged` (private)

Reads one frame from the control stream. Exactly `OK` is success. A frame that starts with
`ERROR ` (with the space) is `Err(Error::from_code(everything after "ERROR "))`, so a code followed
by more words reads as an unknown code (`BadFrame`). Anything else is `BadFrame`. A read failure is
its own error (§0.4).

### 1.23 `parse_snapshot`

Reads a `STATE` frame (the answer to `POLL` and `INSPECT`), or the `ERROR` sent instead:

`STATE free-roam <revision> <world_epoch> <capacity> [<id>:guest:<name>]...`

Fields are separated by runs of whitespace.

- First field `ERROR`: `Err(Error::from_code(second field))`, `BadFrame` without one.
- First field not `STATE`, or an empty frame: `BadFrame`.
- The second field must be exactly `MODE` (`free-roam`); anything else (e.g. `story`) is
  `BadFrame`.
- `revision` (`u64`), `world_epoch` (`u64`) and `capacity` (`usize`) are read with `parse_field`;
  missing or unreadable is `BadFrame`.
- Every remaining field is one player, `<id>:<role>:<name>` split on `:`: the id read with
  `parse_field` as `u64` (`BadFrame` if not), the role exactly `guest` (`PLAYER_ROLE`; else
  `BadFrame`), the name present (else `BadFrame`) and valid by `validate_name` (else **`Name`**).
  A fourth `:` part, a player id already listed, or a player beyond `PLAYER_CEILING` (128) is
  `BadFrame`. Each player's `motion` is `None`.
- After the players: `capacity` must be within 2 to `PLAYER_CEILING` inclusive, and the number of
  players at most `capacity`; else `BadFrame`.
- Tokens protocol 11 and older appended after the players (`+n`, `~event`, `^id`, `*id:amount`)
  are not part of the format and make the frame fail (they fail as players).

The result keeps the players in frame order.

### 1.24 `parse_field`

Reads one field: `None` is `Err(BadFrame)`; a field that does not parse as `T` (`FromStr`) is
`Err(BadFrame)`; otherwise the value. Used by the server for its own frames too.

### 1.25 Tests

Owner tests in `lib.rs` that stay and must pass unchanged: `state_carries_only_the_players`,
`a_closed_connection_reads_as_what_closed_it`, `state_has_one_mode_and_one_role`.

Tests the writer adds (in the module's own tests):

- The join answer: `JOINED 7 ` followed by a 32-hex-digit token gives id 7 and that token; a token
  that is any word of letters, digits, `_` and `-` is taken as it is; `JOINED 7` with no token, a
  token with `/`, a token of 65 characters and a trailing extra field are each `BadFrame`;
  `ERROR full` is `Full`; an unknown code (`ERROR host-present`) is `BadFrame`.
- Form checks at their bounds: a name of 20 characters passes and 21 fails, an empty name and one
  with a space fail (`Name`); a key is accepted empty, at 16 and at 64 characters and refused at 15
  and 65 characters and with `.` (`Key`); a ticket of 128 characters passes, 129 fails, a ticket with
  `-` fails (`Ticket`).
- Error words both ways: for every variant except `Io` and `BadFrame`, `from_code(code())` gives the
  same variant; `from_code("frame")` and an unknown word give `BadFrame`; `Io` and `BadFrame` both
  give `frame`.
- `parse_snapshot` bounds: a capacity of 1 or 129 fails, 128 passes; more players than the capacity
  fails; a repeated id fails; a player with an invalid name gives `Name`; `ERROR banned` gives
  `Banned`.
- A join with a malformed lease (for example `l1.` and 63 hex digits, or 64 non-hex characters)
  gives `Launcher` without connecting: call `join_with_launcher` with a loopback address where
  nothing listens and check the error is `Launcher`, not `Io`.

The server's tests cover joining, resuming, `POLL` and `LOADED` end to end
(`romevi-server/src/quic_tests.rs`, `stream_tests.rs`, `lobby_tests.rs`, `launcher.rs`).

---

## 2. `src/motion.rs`

The values of one sample of a player's character as their own game has it. How they travel is
`state.rs` (packed binary with deltas), which stays and uses everything here.

### 2.1 `Gait`

How a player on foot moves: `Still` (the default), `Walk`, `Run`, `Sprint`, with the numeric
values 0, 1, 2, 3 in that order (the packed sample stores `gait as u8`; the surviving
`Gait::from_u8` reads it back).

### 2.2 Action flags (`pub mod action`)

The module `action` stays; its constants `MELEE` (bit 8), `RELOADING` (bit 9), `CLIMBING` (bit 10)
and `KNOWN` (bits 0 to 10) stay. The removed ones, all `pub const …: u16`, are wire bits:

| Name | Value | Meaning |
|---|---|---|
| `JUMPING` | `1 << 0` | jumping |
| `IN_AIR` | `1 << 1` | off the ground and not swimming (falling, thrown) |
| `SWIMMING` | `1 << 2` | swimming |
| `RAGDOLL` | `1 << 3` | ragdoll |
| `DEAD` | `1 << 4` | dead |
| `AIMING` | `1 << 5` | aiming |
| `SHOOTING` | `1 << 6` | shooting |
| `IN_VEHICLE` | `1 << 7` | in a vehicle |

### 2.3 `Action` and `Action::has`

Movement beside the pose: `velocity` (world velocity, metres per second), `gait`, and `flags` (bits
of §2.2). `has(flag)` is true when any bit of `flag` is set in `flags` (a `const fn`).

### 2.4 `DRIVER`, `MAX_SEAT`

`DRIVER` is the seat number of the driver, `-1`; passengers are `0` and up. `MAX_SEAT` is the
highest seat a ride may name, `15`.

### 2.5 `Ride`, its validity, `Ride::drives`

The vehicle a player sits in, as their game has it: `model` (the game's 64-bit model key),
`seat` (`DRIVER` or a passenger seat), `position`, `rotation` (degrees, pitch, roll, yaw, rotation
order 2, as the game's script commands use them), `velocity` (metres per second).

A ride is valid when its `model` is not 0, its `seat` is within `DRIVER` to `MAX_SEAT` inclusive,
and all nine numbers of position, rotation and velocity are finite. (Used only by `with_ride`;
whether it is a method is the writer's choice.) `drives()` is true when the seat is `DRIVER`
(`const fn`).

### 2.6 `Combat` and its validity

A player's fighting state: `weapon` (the game's 32-bit weapon key, 0 for none or unknown),
`health` and `max_health` (the game's values), `aim` (the world point aimed at, while aiming or
shooting). Valid when `aim` is absent or all three of its numbers are finite. Weapon and health are
not limited.

### 2.7 `Transform` (struct)

Position (metres, the game's world), heading (radians about the world up axis), the `Action`, the
character's model key (0 when the game did not say), the optional `Ride` and the optional `Combat`.
The fields are private; values are built with the constructors below and read with the accessors.

### 2.8 `Transform::new`

Builds a pose at `position` turned `heading`, with the default action, model 0, no ride and no
combat. `Err(Error::BadFrame)` when any coordinate or the heading is not finite, or the heading's
absolute value is greater than 2π (`TAU`); exactly ±2π is accepted.

### 2.9 `Transform::with_action`

The same pose with `action`, `Err(BadFrame)` when a velocity component is not finite. Gait and
flags are taken as given (masking unknown flags is `state.rs`'s job).

### 2.10 `Transform::with_ride`

The same pose with `ride` (`None`: on foot). `Err(BadFrame)` when a ride is given and is not valid
(§2.5).

### 2.11 `Transform::with_combat`

The same pose with `combat` (`None`: none). `Err(BadFrame)` when a combat is given and is not valid
(§2.6).

### 2.12 Accessors

`action()`, `ride()`, `combat()`, `position()`, `heading()`: `const fn`s taking `self` by value
(the type is `Copy`) and returning the field. (`model()` and `with_model()` stay as they are.)

### 2.13 `Motion`

A player's latest sample, numbered by their game: `sequence` and `transform` (`None` while the
character is still loading or after it left the world).

### 2.14 `Motion::is_newer_than`

True when `self.sequence` is newer than `old.sequence` by §2.15 (`const fn`).

### 2.15 `newer`

Whether wrapping counter `a` is ahead of `b`: true exactly when `a − b`, computed modulo 2³², is
greater than 0 and less than 2³¹. So `newer(1, 0)` and `newer(0, u32::MAX)` are true; `newer(0, 0)`
and `newer(0, 1)` are false. `const fn`, crate-visible.

### 2.16 Tests

Stays: `sequences_wrap`. Also exercising these items and staying: every test of `state.rs`,
`remote.rs`, `entity.rs`, and the server's `validate.rs` and `fights.rs` tests.

The writer adds: a ride with seat 16, seat -2, model 0 or an infinite velocity is refused by
`with_ride`, and seats -1 and 15 are accepted; a combat whose aim has a NaN is refused and one with
no aim is accepted; `Transform::new` refuses a NaN coordinate and a heading of 7.0 and accepts 2π;
`with_action` refuses a NaN velocity; `Action::has` is true for a set bit and false for a clear one;
`Ride::drives` is true only for `DRIVER`.

---

## 3. `src/resource.rs`

Resource metadata, path and name rules, and the framework's events. Pages are in `ui.rs`.

### 3.1 Module doc

One line is removed; the writer writes the module's doc anew: bounded resource metadata, the name
and path rules for resources' scripts, and the framework's events; pages are in `ui`.

### 3.2 Limits

| Name | Value | Meaning (where it is used) |
|---|---|---|
| `MAX_PAYLOAD` | 4096 | the most bytes of an event's arguments as JSON |
| `MAX_PENDING` | 32 | the most events queued for one player on the server; a full queue drops its oldest (`romevi-server/src/resources/host.rs`) |
| `MAX_EVENTS_PER_SECOND` | 20 | the most `EVENT` requests one player may make in any second (server, `host.rs`, and its tests) |
| `MAX_FILE` | 1 MiB (1024 × 1024) | the most a resource's script or data file may weigh (server `catalog.rs`, `portal.rs`) |
| `MAX_RESOURCES` | 64 | the most resources a server starts (server `config.rs`, `catalog.rs`) |
| `MAX_FILES` | 64 | the most names one `RESOURCES` answer lists (§4.1) |

### 3.3 `ResourceInfo`

A running resource as `RESOURCES` names it: `name` and `version_hash` (64 lowercase hex digits).

### 3.4 `validate_name`

`Ok` when the surviving `check_name` accepts the name; any refusal becomes `Err(Error::BadFrame)`.

### 3.5 `validate_path`

`Ok` when `check_path` (§3.6) accepts the path; any refusal becomes `Err(Error::BadFrame)`.

### 3.6 `check_path`

Whether a file path inside a resource may be a script or its data, saying what is wrong with the
surviving `PathProblem` enum (its variants and messages stay; the owner's test
`refusals_say_what_is_wrong` checks the messages). The checks, and the problem each gives; the first
that fails decides:

1. Longer than 192 bytes: `TooLong`.
2. Starts with `@` (another resource's file): `OtherResource`.
3. Contains `*` or `?`: `Wildcard`.
4. Then each part between `/`, from the left; for one part, in this order: empty (a leading,
   trailing or doubled `/`): `Empty`; exactly `.` or `..`: `Dots`; a character other than an
   ASCII letter, digit, `.`, `_` or `-`: `Character` with the path and the first such character of
   that part; ends with `.`: `TrailingDot`.
5. Does not end with one of `EXTENSIONS` (`.lua`, `.json`, `.txt`, case-sensitive): `Extension`.
6. Any part whose stem (the text before its first `.`, compared without regard to ASCII case) is a
   Windows device name: `CON`, `PRN`, `AUX`, `NUL`, or `COM` or `LPT` followed by one digit 1 to 9
   (four characters in all): `Device`. (Paths are also stored on Windows.)

Every `PathProblem` carries the whole path as given.

### 3.7 `validate_hash`

A BLAKE3 hash as text: exactly 64 bytes, each `0`-`9` or `a`-`f` (lowercase only). Else
`Err(Error::BadFrame)`.

### 3.8 `hash`

The BLAKE3 hash of `bytes`, as 64 lowercase hex digits.

### 3.9 `encode` and `decode`

`encode`: base64 with the standard alphabet and `=` padding. `decode`: refuses a text longer than
`FRAME_LIMIT` (8192) bytes, and anything that is not valid padded standard base64, with
`Err(Error::BadFrame)`; otherwise the bytes.

### 3.10 `Event` (struct)

One of the framework's events: `name` and `args` (JSON values). Its JSON form (serde) is an object
with exactly the keys `name` (a string) and `args` (an array), in that order when written; extra keys
are ignored when read.

### 3.11 `Event::new`

Builds an event, refusing with `Err(Error::BadFrame)`: an empty name, a name longer than 128 bytes,
a name with a byte other than an ASCII letter, digit, `:`, `_`, `-` or `.`, and arguments whose
compact JSON (the array) is longer than `MAX_PAYLOAD` (4096) bytes (4096 itself is accepted).

### 3.12 `Event::token`

The event as one word of the push stream's `EVENTS` frame: checks it again with the rules of
`new` (`BadFrame` if they fail), then `encode` (§3.9) of its compact JSON form (§3.10).

### 3.13 `Event::parse`

The reverse of `token`: `decode`, then the JSON form, then the rules of `new`. Any failure is
`BadFrame`.

### 3.14 `Event::request`

The control-stream request that sends this event to the server:
`EVENT <name> <encode of the compact JSON of args>` (single spaces). Checks with the rules of `new`
first (`BadFrame`).

### 3.15 `Event::from_request`

What the server reads from `EVENT <name> <payload>`: `decode(payload)` (`BadFrame` if it fails),
`BadFrame` if the bytes are more than `MAX_PAYLOAD`, then the bytes as a JSON array of values
(`BadFrame` if they are not an array, e.g. `{}`), then `new(name, args)`.

### 3.16 Tests

Stays: `refusals_say_what_is_wrong`. Also exercising these: the server's resources tests
(`romevi-server/src/resources/tests.rs`: `RESOURCES`, `EVENT`, the rate limit, `EVENTS`), the
push-stream tests of `push.rs`, the script crate's manifest tests.

The writer adds: paths refused for each rule of §3.6 (a part `..`, a leading `/`, a `\`, a `:`, a
doubled `/`, a device name such as `con.lua` or `lpt3.json`, another extension such as `.exe`, a
part ending in `.`) and an ordinary `lib/main.lua` accepted; names refused when empty, uppercase,
with `:` or `/`, or 65 characters long; an event's token reads back as the same event; an event
whose arguments are a 4096-character string is refused; `from_request` of the encoded bytes `{}` is
refused; `request` gives `EVENT <name> ` followed by base64 that `from_request` reads back;
`validate_hash` refuses uppercase hex and 63 digits; `hash(b"")` is 64 lowercase hex digits.

---

## 4. `src/resource/requests.rs`

What a game asks of the server's resources on the control stream. The module doc stays.

### 4.1 Reading a counted answer (private helper, the writer's choice)

`RESOURCES` is answered `RESOURCES <count> <word>...`. Rules: first field `ERROR`:
`Err(from_code(second field))` (`BadFrame` without one); first field other than the expected word:
`BadFrame`; `count` read with `parse_field` as `usize`; `count` more than `MAX_FILES` (64), or not
equal to the number of words that follow: `BadFrame`.

### 4.2 `Connection::resources`

Writes `RESOURCES`, reads one frame, and reads it by §4.1. Each word is `<name>:<version>`, split at
its first `:` (no `:` is `BadFrame`); the name must pass `validate_name` (§3.4) and the version
`validate_hash` (§3.7); a name already listed is `BadFrame`. Returns the `ResourceInfo`s in frame
order. `RESOURCES 0` is an empty list.

### 4.3 `Connection::send_event`

Writes `event.request()` (§3.14; a bad event fails with `BadFrame` and nothing is sent) and waits
for the acknowledgement (§1.22): `OK`, or `ERROR <code>` (`rate`, `resource`, ...). Only
`romevi:spawned` is accepted by today's servers; that is the server's rule, not this method's.

### 4.4 Tests

Covered end to end by the server's tests (`romevi-server/src/lobby_tests.rs` sends events,
`romevi-server/tests/nui_network.rs` lists resources). The writer adds, over an in-memory pipe
(`crate::memory::pipe`, as `files.rs` tests do) or a test server: a well-formed `RESOURCES 2 a:<hash>
b:<hash>` read in order; a count that does not match, a count of 65, a duplicate name, a word
without `:`, an uppercase name and a short hash each `BadFrame`; `ERROR resource` read as `Resource`.
(If the writer factors the reading into a function over a frame, that function can be tested
directly instead.)

---

## 5. `src/resource/cache.rs`

### 5.1 `CachedResource`

A resource's files as the server holds them: its `info` (`ResourceInfo`) and `files`, path to bytes
(a `BTreeMap`, so in path order). No derives.

### 5.2 `version_hash`

A digest naming one version of a set of files, used to fill `ResourceInfo::version_hash` in the
script crate's and server's tests. Requirements: deterministic; 64 lowercase hex digits (it must
pass `validate_hash`); different when any path, any file's length or any file's bytes differ. No
other program computes it (the server names a running resource's version by the hash of its page,
`romevi-server/src/resources/catalog.rs`). The construction is the writer's choice; a BLAKE3 hash
over every file's path, length and content hash in path order, each entry clearly delimited, meets
the requirements.

Test to add: the same map gives the same digest; changing one byte, renaming one file, or adding an
empty file each change it; the digest passes `validate_hash`.

---

## 6. `src/resource/ui.rs`

### 6.1 `ui::check_path`

Whether a page's file path may be listed (looser than §3.6: pages come from web tooling, with
capitals, spaces and punctuation). The first failing check decides:

1. Longer than 192 bytes: `TooLong`.
2. Starts with `@`: `OtherResource`.
3. The first character that is a control character or one of `\ : " < > | * ?`: `Wildcard` when it
   is `*` or `?`, otherwise `Character` with that character.
4. Then each part between `/`, from the left, in this order: empty: `Empty`; `.` or `..`: `Dots`;
   ends with `.` or with a space: `TrailingDot`; its stem (text before the first `.`, ASCII case
   ignored) is a Windows device name as in §3.6 step 6: `Device`.

No extension rule. Every problem carries the whole path.

Stays and must pass: `page_paths_allow_web_names_but_stay_inside_the_resource`,
`an_index_out_of_bounds_is_refused`, `an_index_round_trips_and_names_its_page`; the script crate's
manifest tests (`romevi-script/src/manifest.rs`), the server's `catalog.rs`.

Writer adds: a path with `"`, `<`, `>` or `|` gives `Character`; `ui/x?.js` gives `Wildcard`; a part
ending in a space gives `TrailingDot`; `ui/com9.png` gives `Device`, `ui/com0.png` and
`ui/console.js` are accepted.

### 6.2 `UiIndex::encode`

The bytes sent to players for an index (their hash names the page's version, so the same index must
always give the same bytes): the index's compact JSON (its serde form, as `UiIndex::parse` reads it
back). More than `MAX_INDEX` (1 MiB) is `Err(Error::BadFrame)`; a serialisation failure is
`BadFrame`.

Stays and must pass: `an_index_round_trips_and_names_its_page`; the server's catalog builds the index
and serves its bytes.

---

## 7. `src/resource/ui_cache.rs`

### 7.1 `UiCache::new`

The pages cache of one server on the player's disk: the folder `<home>/server-pages/<hash>`, where
`<hash>` is `resource::hash` of the `server` string's bytes (the layout `docs/framework/README.md`
documents). Creates the folder and its parents if missing (an I/O failure is returned as `Error`
through the crate's conversion) and returns the cache rooted there. It lives beside, not inside, any
other cache folder.

Test to add: with a temporary home, `new` creates `server-pages/<hash of the server text>` and two
different server texts give two different folders; `new` again on the same folder succeeds.

---

## 8. `src/shared_world.rs`

The server's world settings as a game holds them (the module doc, `MAX_POPULATION`, `is_zero` and
`Environment::population` stay).

### 8.1 `Environment` (struct)

The argument of the event `romevi:world`, schema 2. Its JSON form is the wire format: serde, unknown
keys refused (`deny_unknown_fields`), field names as below.

| Field | Type | JSON | Meaning |
|---|---|---|---|
| `schema` | `u32` | required | 2 |
| `id` | `String` | required | the world's id, 32 hex digits |
| `seconds` | `u32` | required | time of day, seconds after midnight |
| `weather` | `u32` | required | the game's weather key, 0 keeps the game's own |
| `revision` | `u64` | required | grows with each change of this world |
| `crowd` | `f32` | required | pedestrians, 0 to `MAX_POPULATION`, 1 the game's own density |
| `traffic` | `f32` | required | vehicles, as `crowd` |
| `telemetry` | `bool` | required | whether the game sends telemetry |
| `bucket` | `u32` | default 0; omitted when 0 (`skip_serializing_if` the existing `is_zero`) | the player's routing bucket |
| `frozen` | `bool` | default false; omitted when false | the bucket's clock stands still |

Derives: `Clone, Debug, Deserialize, Serialize, PartialEq`. The server builds and sends it
(`romevi-server/src/world.rs`), `romevi-client` builds one in its tests.

### 8.2 `Environment::parse`

Reads one event argument (a JSON value) into an `Environment`: anything serde refuses is
`BadFrame`; then `BadFrame` unless `schema` is 2, `id` is exactly 32 ASCII hex digits (either case),
`seconds` is less than 86400, and `crowd` and `traffic` are finite. Out-of-range populations are not
refused here (`population()` clamps them).

### 8.3 The held environment: `clear`, `current`, `receive`

The game holds at most one `Environment`, process-wide, shared between the session thread (which
receives) and the game's frame (which reads).

- `clear()`: forget it (the session ended). Never fails; a poisoned lock is still cleared.
- `current()`: a copy of the one held, or `None`. Contention must never read as `None`: when an
  update holds the lock, `current` waits for it and then returns the value (an update only replaces
  values; it never calls into the game). Only a poisoned lock may give `None`.
- `receive(events)`: for each event named `romevi:world`, in order: its first argument read with
  `Environment::parse` (no argument, or a bad one: return `Err(BadFrame)` at once; ones already
  applied stay applied); then it replaces the held one when none is held, when the held one has
  another `id` (another server world), or when its `revision` is not lower than the held one's;
  an older revision of the same world is ignored. Other events are not looked at. A poisoned lock is
  `BadFrame`.

### 8.4 Tests

Stays: `tests::rejects_old_or_malformed_world_data_and_clamps_population`. Callers that must keep
working: `romevi-client/src/session.rs` (and its tests), `telemetry.rs`, `world.rs`.

The writer adds:
- Contention: while a test holds the lock of the held environment (set to a valid world), a reader
  thread calls `current()`; it does not return `None` early: once the test releases the lock, the
  reader returns exactly that world (wait with timeouts so a failure does not hang). The test leaves
  nothing held afterwards.
- `receive` keeps the newest revision of one world and ignores an older one, takes a different `id`
  whatever its revision, ignores events with other names, and fails on a `romevi:world` event
  without arguments.

(Tests that touch the process-wide value must not run in parallel with each other in a way that
breaks them; the writer may serialise them with a test lock.)

---

## 9. `src/features.rs`

What exists in this game (the module doc, `EVENT` = `romevi:features`, `SCHEMA` = 1, `MAX_PLACES`
= 256, `MAX_NAME` = 64, the `Features` struct, `place`, `same_settings` and the tests stay).

### 9.1 `Features::parse`

Reads the event's first argument: anything serde refuses (wrong types, a missing required field,
not an object) is `BadFrame`; unknown fields are ignored (the struct is read tolerantly). Then
`BadFrame` unless `schema` equals `SCHEMA`, there are at most `MAX_PLACES` place entries, and every
place name is 1 to `MAX_NAME` bytes.

### 9.2 `clear`, `current`, `receive`

The game holds at most one `Features`, process-wide.

- `clear()`: forget it; a poisoned lock is recovered, never a failure.
- `current()`: a copy of the one held, or `None`; a poisoned lock is recovered (the value is still
  returned).
- `receive(events)`: for each event named `EVENT`, in order: its first argument read with
  `Features::parse` (none, or bad: `Err(BadFrame)` at once); it replaces the held one when none is
  held or when its `revision` is not lower than the held one's; an older one is dropped. Other
  events are not looked at. A poisoned lock is recovered.

Stay and must pass: all four tests in `features.rs` (`reads_the_server_s_features`,
`unknown_fields_and_places_are_ignored`, `wrong_types_and_schemas_are_refused`,
`the_newest_revision_is_kept_and_a_change_is_seen`); callers in `romevi-client` and
`romevi-server/src/features.rs`.

---

## 10. `src/datagram.rs`

Players' state as QUIC datagrams, the `MOTION` lane. The module doc (with the header layout),
`HEADER` (8), `MAX_DATAGRAM` (`HEADER + CHUNK`), the private `RESPONSE` (1) and the owner's tests
stay.

### 10.1 Constants

`CHUNK` = 1000 (the most payload bytes in one datagram), `MAX_PARTS` = 9 (the most datagrams one
answer is split into), `MOTION` = 0 (the lane of players' state, the only lane).

### 10.2 `Packet`

One datagram of the lane: `lane`, `response` (true for an answer, server to game), `sequence`
(`u32`), `part`, `count`, `payload` (borrowed bytes). A packet is well formed when: `lane` is
`MOTION`, `sequence` is not 0, `count` is 1 to `MAX_PARTS`, `part` is less than `count`, and the
payload is at most `CHUNK` bytes.

### 10.3 `encode`

`Err(BadFrame)` for a packet that is not well formed. Otherwise the 8-byte header then the payload:

| Byte | Field |
|---|---|
| 0 | lane |
| 1 | flags: 1 for a response, 0 otherwise |
| 2-5 | sequence, little-endian |
| 6 | part |
| 7 | count |
| 8.. | payload |

### 10.4 `decode`

Reads the layout above. `Err(BadFrame)` when the datagram is shorter than `HEADER` or longer than
`MAX_DATAGRAM`, the flags byte is greater than 1, or the packet is not well formed (another lane,
sequence 0, count 0 or above 9, part not below count). The payload is everything after the header
(it may be empty).

### 10.5 Putting answers together (the writer's choice of types)

The removed `Partial` and `Reassembly` were only used by `Lane`; the writer may structure this as
they like. The behaviour `Lane::incoming` must have:

- Parts of one answer are matched by (lane, sequence). An answer is complete when every part from 0
  to `count − 1` has arrived; its bytes are the parts' payloads in part order. A part that arrives
  again replaces the earlier copy.
- A part whose `count` differs from the count of the parts already held for the same sequence is
  an error (`BadFrame`) returned by `incoming`.
- An incomplete answer is dropped 1 second after its first part arrived (by the `now` given). At
  most 8 incomplete answers are held: a part of a new one when 8 are held drops the one with the
  lowest sequence first.
- A completed answer longer than `FRAME_LIMIT` (8192) bytes is an error (`BadFrame`) and is dropped.
- Once an answer with sequence `n` is complete, nothing with sequence `n` or lower is ever delivered
  again: such parts are ignored, and incomplete answers at or below `n` are dropped. So loss,
  reordering and replay never deliver an answer older than one already delivered.

### 10.6 `Lane`

The game's side of the lane: numbering and spacing what it sends, matching answers to what it sent,
putting answers together, and keeping complete answers until taken. Fields are the writer's choice.

- `new(now)`: no datagram sent yet (the first sequence will be 1); a sync may go at once; the
  spacing between syncs starts at 50 ms; "last heard" is `now`.
- `outgoing(lane, frame, now)`: `Err(BadFrame)` when `lane` is not `MOTION` or `frame` is longer than
  `CHUNK`. `Ok(None)` while it is too soon (`now` before the time the spacing allows). Otherwise: if
  nothing was heard for more than 500 ms, the spacing becomes 500 ms; the next send is allowed at
  `now` plus the spacing; the sequence goes up by one (overflow past `u32::MAX` is `BadFrame`); the
  result is the new sequence and the encoded packet: not a response, part 0, count 1, the frame as
  payload.
- `sent(lane, sequence, delivered, now)`: when `delivered` is true the packet went out and from now
  on waits for its answer; when false nothing waits for it. Either way, every send waiting longer
  than 3 seconds (by `now`) stops waiting.
- `incoming(bytes, now)`: a datagram that does not decode, is not a response, or answers no send that
  is waiting, is ignored (`Ok`). Otherwise its part is put together (§10.5; errors from that are
  returned). When an answer completes: its send stops waiting, "last heard" becomes `now`, the
  spacing becomes twice the round trip (from that send's time to `now`) held within 50 ms to
  500 ms, and the answer's bytes are kept; at most 64 are kept, the oldest dropped first.
- `take()`: the kept answers, oldest first, and none kept after.

### 10.7 Tests

Stay and must pass: `the_header_is_eight_bytes_and_every_field_is_checked`,
`the_lane_matches_answers_to_what_it_sent`,
`a_nine_part_view_over_a_lossy_link_is_whole_or_skipped_and_never_older`; the server's
`src/datagrams/tests.rs` and `src/stream_tests.rs` (they build and read packets with `encode`,
`decode`, `CHUNK`, `MAX_PARTS`, `MAX_DATAGRAM`).

The writer adds (through `Lane` or their own reassembly type): with two-part answers, part 1 of
sequence 1 and part 1 of sequence 2 arrive; part 0 of sequence 2 completes it with the two payloads
in order; part 0 of sequence 1 then delivers nothing, and part 0 of sequence 2 again delivers
nothing. Also: a part with a different count than the held parts of its sequence is an error; an
incomplete answer older than 1 second is gone (its late part alone does not complete it); a ninth
incomplete answer drops the lowest; a completed answer over 8192 bytes is an error.

---

## 11. `src/discovery.rs`

Public facts about a server, for the server list and the launcher: `PUBLIC 1` on a stream of a new
connection, answered `SERVER 1 <base64 JSON>`. The surviving `portal_id` and the test
`the_portal_id_is_sent_only_once_known` stay.

### 11.1 Module doc and `TIMEOUT`

The writer writes the module doc anew. Facts: public metadata only; no key, ticket or roster is ever
in it; the server's key is not in it either, because a key learned from the server itself proves
nothing (the portal vouches for keys). `TIMEOUT` = 2 seconds: the whole of one `exchange`,
connecting included.

### 11.2 `Info`

The JSON object a server answers with. Serde, unknown keys refused (`deny_unknown_fields`),
derives `Clone, Debug, Serialize, Deserialize, PartialEq, Eq`. Fields in this order:

| Field | Type | Notes |
|---|---|---|
| `name` | `String` | the server's name |
| `protocol` | `String` | the protocol version in digits (`"18"`) |
| `mode` | `String` | `free-roam` |
| `players` | `usize` | players on now |
| `capacity` | `usize` | seats |
| `password` | `bool` | a guest key is needed |
| `sign_in` | `bool` | players sign in (profiles) |
| `launcher` | `bool` | the launcher must stay open |
| `public_key` | `Option<String>` | written as `null` when absent; may be absent or `null` when read |
| `id` | `Option<String>` | the server's portal id; `#[serde(default, skip_serializing_if = "Option::is_none")]`: absent until known, and from older servers |

### 11.3 `Info::valid`

True only when all hold: `name` is not empty, has at most 64 characters (Unicode scalar values) and
no control character; `protocol` is 1 to 8 ASCII digits; `mode` equals `MODE`; `capacity` is 2 to
`PLAYER_CEILING` (128) inclusive; `players` is at most `capacity`; when `sign_in` is true,
`public_key` is present and exactly 64 ASCII hex digits (either case); `id`, when present, passes
`portal_id`.

### 11.4 `encode`

Any serialisable value to text: compact JSON, then base64 with the standard alphabet and **no**
padding. `BadFrame` when serialisation fails or the text is longer than `FRAME_LIMIT − 32` (8160)
bytes (so `SERVER 1 ` and the text fit one frame).

### 11.5 `decode`

The reverse: `BadFrame` when the text is longer than `FRAME_LIMIT` bytes, is not unpadded standard
base64 (padded text is refused), or the JSON does not read as `T`.

### 11.6 `exchange`

One question and its one-line answer on a new connection, all within `TIMEOUT`:

1. `line` must be at most `FRAME_LIMIT` bytes, ASCII, without `\n` or `\r`; else `BadFrame` and
   nothing is connected.
2. A deadline `TIMEOUT` from now covers everything after.
3. A new client endpoint for `address` with the game's QUIC configuration whose connect timeout is
   `TIMEOUT`; connect with `trust` (a wrong key fails with `Identity`, an unreachable server with
   `Io`); open one bidirectional stream by the deadline; write `line` and `\n` by the deadline.
4. Read until the first `\n`, every read bounded by the deadline: the stream ending first is
   `Io(UnexpectedEof)`; a non-ASCII byte or more than `FRAME_LIMIT` bytes before the newline is
   `BadFrame`; anything after the newline is ignored. The answer is the line without its newline.

The caller strips `SERVER 1 ` and calls `decode` (`romevi-server` tests, the launcher's own client).

### 11.7 Tests

Stay: `the_portal_id_is_sent_only_once_known`; the server's `discovery.rs` tests,
`quic_tests.rs` (`PUBLIC 1` over QUIC with the right and a wrong key), `stream_tests.rs`.

The writer adds: an `Info` with a non-ASCII name (e.g. with `№`) encodes to ASCII text and decodes
to the same value; more players than capacity, a name with a newline, a name of 65 characters, a
protocol with a letter, `mode` `story`, capacity 1 and capacity 129, and `sign_in` without a
64-hex-digit key are each invalid; `decode::<Info>` refuses an object with an unknown key; `decode`
refuses padded base64; `exchange` refuses a line with `\r` without connecting (to an address where
nothing listens, the error must be `BadFrame`).

---

## 12. `src/inspect.rs`

### 12.1 Module doc and `inspect`

Module doc, written anew: reading a server's roster without taking a seat, with the guest key; the
server checks the request (`romevi-server`).

`inspect(address, trust, key)` reads the roster without joining or changing its revision:

1. `validate_key(key)` (`Key`), before connecting.
2. A new connection (`crate::connect(address, trust)`), one bidirectional stream opened within
   `CONNECT_TIMEOUT`, wrapped with `Wire::over`.
3. Writes `INSPECT 18 <key or ->` (the word, `VERSION`, the key or `-` when empty).
4. Reads one frame and returns `parse_snapshot` of it (`STATE`, or the `ERROR` sent instead, e.g.
   `ERROR key`, `ERROR version`).

Callers: `romevi-server`'s binary (`status`), `romevi-client/src/compose.rs`, `quic_tests.rs`.
The server tests cover it (`stream_tests.rs` sends `INSPECT` by hand; `quic_tests.rs` calls it).

---

## 13. `src/wire.rs`

The text frames both ends speak over any `Duplex` stream. `Duplex`, its implementations, the
struct `Wire`, `over`, `set_priority`, `read_next`, `read_bytes`, `write_with_bytes` and all four
tests stay.

### 13.1 Doc of `Wire`

Written anew, in the writer's own words. Facts it should give: the same type serves the game
and the server; frames are ASCII lines ended by a newline and bounded by `FRAME_LIMIT`; reading a
frame, reading the raw bytes that follow a `DATA` head, and writing are each bounded by
`FRAME_TIMEOUT`; only `read_next` may wait without end (for a push that has not come yet).

### 13.2 `Wire::into_inner`

Returns the stream the `Wire` was made over. Anything already read into the `Wire`'s buffer and not
yet returned is dropped, so the stream is only fit for uses that do not continue the frame protocol
(the server uses it to pass on a stream after reading its first request line). The method's doc
is the writer's own.

### 13.3 `Wire::read`

The next frame, which must arrive whole within `FRAME_TIMEOUT` (5 s) from the call:

- Reads through the shared buffered reader; before each wait for more bytes it sets the stream's read
  timeout to the time left (at least 1 ms). When no time is left: `Io` with kind `TimedOut`. A read
  error of the stream (its own `TimedOut`, `WouldBlock`, a closed connection) is returned converted
  (§0.4).
- The stream ending (a read of zero bytes) before the newline: `Io` with kind `UnexpectedEof`.
- The frame is the bytes before the first `\n`; the `\n` is consumed; bytes after it stay buffered.
- As soon as the frame so far holds a non-ASCII byte, or would exceed `FRAME_LIMIT` (8192) bytes, the
  result is `BadFrame` (it does not wait for the newline). A frame of exactly 8192 bytes is fine. `\r`
  is an ordinary byte.

The owner's tests check: a 70 000-byte `DATA` payload and frames around it cross an in-memory pipe; a
frame of 8193 bytes is `BadFrame`; a silent stream gives `TimedOut` after at least 5 s and before
10 s; a closed one gives `UnexpectedEof`; `read_next` hands over to `read`.

### 13.4 `Wire::write`

Writes one frame: `BadFrame` and nothing written when the frame is longer than `FRAME_LIMIT`, not
ASCII, or contains `\n`. Otherwise the frame's bytes and then `\n` (the write timeout `over` set
applies). Write errors are returned converted.

### 13.5 `Wire::read_data`

Reads `DATA <length>` and its bytes, or the `ERROR` sent instead: reads a frame (§13.3); first field
`ERROR`: `Err(from_code(second field))`, `BadFrame` without one; first field `DATA`: exactly one more
field, the length (`usize` by `parse_field`), else `BadFrame`; then `read_bytes(length)` (which
refuses more than `MAX_DATA`). Any other first field: `BadFrame`.

---

## 14. `src/files.rs`

### 14.1 `Files::ui`

The index of resource `name`'s page, when it has one:

1. `name` must pass `resource::validate_name` (`BadFrame`), before anything is sent.
2. Writes `UI <name>`; reads one frame.
3. First field `ERROR`: `Err(from_code(second field))` (`BadFrame` without one). First field other
   than `UI`: `BadFrame`. Then exactly two more fields, the size (`usize`, `parse_field`) and the
   hash; missing or extra fields: `BadFrame`.
4. Size `0` with hash `-`: `Ok(None)` (no page).
5. Otherwise the hash must pass `validate_hash` (`BadFrame`) and the size must be 1 to
   `ui::MAX_INDEX` (1 MiB) (`BadFrame`): `Ok(Some(UiEntry { size, hash }))`.

Stays and must pass: `a_files_stream_asks_for_a_page_and_its_pieces` (it asks `UI plain`, `UI hud`,
`UI gone`), `a_refused_files_stream_says_why`; `romevi-server/tests/nui_network.rs`.

Writer adds: `UI 0 <valid hash>` and `UI 5 -` are `BadFrame`; a size above 1 MiB is `BadFrame`;
`UI 10 <hash> extra` is `BadFrame`; a bad resource name is refused without writing anything.

---

## 15. `src/packet.rs`

### 15.1 `encode` (private helper)

The bytes of one packet (`ToClient::encode` and `ToServer::encode` call it): the packet's compact
JSON (serde), which never contains a newline byte (packets are joined one a line, see
`packet::lines`). `BadFrame` when serialisation fails, or the bytes are empty or longer than
`MAX_PACKET` (256 KiB).

Stays and must pass: every test of `packet.rs` and `push.rs`, and the server's packet tests.

---

## 16. `src/entity.rs` and `src/state.rs`

### 16.1 Doc of `Body::rotation`

One doc line is removed; the writer writes it anew, in their own words. Facts: the unit is the
degree; the three numbers are pitch, roll and yaw in that order; they follow the convention of
the game's script commands, which use rotation order 2.

### 16.2 `Body::valid`

True when every coordinate of `position` is finite and within `±MAP_LIMIT` (30 000 m, inclusive),
and every number of `rotation`, `velocity`, `engine` and `body` is finite. Flags are not checked.

Stays and must pass: `entity.rs` tests (`a_body_survives_packing_within_its_quantum` and the
others), `state.rs` tests, the server's `driving.rs` and `streets.rs` tests.

Writer adds: a body at `(30000, -30000, 0)` is valid; at `30000.5` on any axis, or with a NaN in
rotation, velocity, engine or body, it is not.

### 16.3 `state.rs` test fixture `full`

A test helper returning a pose with every optional part present, used by
`a_sample_survives_packing_within_its_quantum`,
`a_player_at_rest_costs_two_bytes_and_a_change_only_its_part`,
`a_sync_carries_the_game_s_sample_and_its_acknowledgements` and `malformed_bytes_are_refused`.
What those tests rely on:

- an action with gait `Sprint`, a velocity whose x is 4.2 (the others any values exact to a
  hundredth), and flags within `action::KNOWN` (two or more flags set);
- a character model key that is not 0 (the existing tests use `0x6B13_B6B4_3F95_9856`; keep it);
- a ride in the driver's seat with a non-zero model, rotation exactly `[0.5, -2.25, 179.0]`, and
  position and velocity values exact to a hundredth within ±300;
- a combat with a weapon key, a health not above its maximum, and an aim point;
- the pose's own position `[1.0, -2.5, 30.25]` and heading 1.0 may stay as they are.

All other values are the writer's own.

---

## 17. `Cargo.toml` of `romevi-session`

Written anew from what the crate needs. Keep the package's `name` (`romevi-session`), its
`description` and its `license` (`LicenseRef-ROMEVI-1.0 AND CC-BY-4.0`, from licensing phase A); take
`version`, `edition`, `rust-version` and `publish` from the workspace; use the workspace's lints.

Dependencies the crate uses: `romevi-quic` (workspace), `thiserror` (workspace), `base64` (0.22:
the standard alphabet with and without padding), `blake3` (1.x; the crate has used its pure-Rust
build, feature `pure`, which needs no C compiler or assembler on the build machines), `serde` with
`derive` and `serde_json` (the workspace declares both; using `.workspace = true` is fine).
Dev-dependency: `romevi-quic` with its `server` feature (a server certificate for the tests' own QUIC
servers). Check with `cargo tree -p romevi-session` that nothing else is needed.

---

## 18. Tests, all together

Must pass unchanged at the end: `cargo test --workspace` (the writer also runs `cargo fmt` on the
crate). Owner tests that exercise this package most: in `romevi-session` every module's tests
listed above; in `romevi-server` `src/quic_tests.rs`, `src/stream_tests.rs`, `src/lobby_tests.rs`,
`src/launcher.rs` tests, `src/datagrams/tests.rs`, `src/discovery.rs` tests,
`src/resources/tests.rs`, and `tests/functions_network.rs`, `tests/natives_network.rs`,
`tests/nui_network.rs`; in `romevi-client`, `src/session.rs` tests; in `romevi-script`, the
manifest and runtime tests that build `ResourceInfo`/`CachedResource` with `version_hash`.

Removed tests, rewritten from the descriptions above (not copied):
`lib.rs::tests::joined_carries_an_opaque_token` (§1.25),
`motion.rs::tests::rides_and_combat_out_of_range_are_refused` (§2.16),
`resource.rs::tests::paths_names_events_are_bounded` (§3.16),
`datagram.rs::tests::loss_reordering_and_replay_cannot_replace_newer_complete_state` (§10.7),
`discovery.rs::tests::metadata_is_bounded_and_contains_no_session_secrets` (§11.7),
`shared_world.rs::contention_tests::a_network_update_does_not_make_the_current_world_disappear`
(§8.4).
