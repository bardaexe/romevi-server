# B-c: Sign-in and identity (rewrite specification)

Package B-c of phase B (`licensing/PLAN.md`, section 7). This is everything the writer gets
besides the tree with the listed items removed. Stubs in the tree say `todo!("B-c §<n> <item>")`
with the section numbers used here.

## 0. Overview

### 0.1 Files

All in `crates/romevi-server/src/`:

| File | What is removed |
|---|---|
| `accounts.rs` | the profile store: everything except `profile_id` and the constants `TRANSPORT_SECRET`, `PORTAL_KEYS` |
| `accounts/moderation.rs` | the whole file after the licence header (account bans) |
| `names.rs` | the whole file after the header (name rules) |
| `auth.rs` | the `AUTH` sign-in, except `pub mod portal`, `pub use portal::PortalKeys`, `Auth::set_server_key`, `Auth::portal` |
| `ticket.rs` | the whole file after the header (server tickets) |
| `token.rs` | the whole file after the header (session tokens) |
| `launcher.rs` | the lease registry and the lease stream, except `PROFILE_ASK`, `Registry::allow_prompts`, `Registry::prompts`, `Registry::bound`, `Shared::serve_launcher`, `Shared::lease_ended`, `Shared::lease_news`, the test helpers `account_server` and `LeaseClient`, and two owner tests |
| `moderation.rs` | the kick/ban/unban commands, except `PLAYER_COMMANDS` and `Pending::remove` |

`auth/portal.rs` (checking the portal's join tickets) is **not** part of the package and stays; this
package calls it. `crates/romevi-quic/` was flagged by the similarity check but holds nothing of
the old code (see the removal manifest); nothing there changes.

### 0.2 Items removed (one line each)

- §1 `accounts.rs`: table constants `PROFILES`, `NAMES`, `CREWS`, `META`, `TICKET_KEY`, `AUTH_SECRET`; `Profile`; `Profile::record`, `Profile::parse`; `Store`; `Store::open`, `in_memory`, `ready`, `rules`, `ticket_key`, `auth_secret`, `transport_secret`, `portal_keys`, `save_portal_keys`, `sign_in`, `profile`, `rename`, `profiles`; `plain`; the module's tests.
- §2 `accounts/moderation.rs`: `BANS`; `Reason`, `Reason::parse`, `Reason::text`; `ready`; `Store::is_banned`, `ban_account`, `unban_account`; tests.
- §3 `names.rs`: `MAX_LEN`; `NameError` and its `Display`/`Error`; `BLOCKED`; `Rules`, `Default for Rules`, `with_words`, `check`, `default_name`; `key`; `numbered`; `folded`; tests.
- §4 `auth.rs`: `INFO`; `TICKET_LIFE`; `Auth` (all but two fields); `Auth::new`, `store`, `public_key`, `launcher_cipher`, `answer` (and its inner part); `Refused`; `cipher`; `now`; `hex`; `unhex`; tests.
- §5 `ticket.rs`: `Signer`; `Key`, `random`, `from_bytes`, `bytes`, `signer`, `issue`, `check`; `TicketError`; `hex`; tests.
- §6 `token.rs`: `ISSUED`; `issue`; `validate`; test.
- §7 `launcher.rs`: `LIFE`; `Lease`; `Registry`; `Registry::issue`, `valid`, `bind`, `ping`, `revoke_profile`; `Owner` and its `Drop`; `Shared::authorize_profile`, `lease_stream`, `open_launcher`; `seal`; `hex`; `decode`; seven tests.
- §8 `moderation.rs`: `Removal`; `Pending`, `Pending::take`, `Pending::forget`; `Command`; `Action`; `parse`; `Shared::moderate`.

### 0.3 Names and signatures that must stay (interfaces)

These are what surviving code calls; the stubs carry them. Keep names, visibility, parameters and
return types exactly.

| Item | Signature | Called from |
|---|---|---|
| `accounts::Profile` | `#[derive(Clone, Debug, PartialEq, Eq)] pub struct Profile { pub id: u64, pub name: String, pub account: String, pub first_seen: u64, pub last_seen: u64 }` | bin (`profiles` command), `lib.rs` (`signed_in`), tests |
| `accounts::Store` | `pub struct Store` | everywhere; must be `Send + Sync` (it lives in `Auth`, shared by every thread) |
| `Store::open` | `pub fn open(path: &Path, rules: Rules) -> anyhow::Result<Self>` | bin |
| `Store::in_memory` | `#[cfg(test)] pub(crate) fn in_memory() -> Self` | `lobby_tests.rs`, `launcher.rs` tests |
| `Store::ticket_key` | `pub fn ticket_key(&self) -> anyhow::Result<Key>` | `lib.rs`, tests |
| `Store::transport_secret` | `pub fn transport_secret(&self) -> anyhow::Result<[u8; 32]>` | bin (`server_identity`) |
| `Store::portal_keys` | `pub fn portal_keys(&self) -> anyhow::Result<Option<Vec<u8>>>` | `auth/portal.rs` |
| `Store::save_portal_keys` | `pub fn save_portal_keys(&self, json: &[u8]) -> anyhow::Result<()>` | `auth/portal.rs` |
| `Store::sign_in` | `pub fn sign_in(&self, account: &str, display_name: &str, now: u64) -> anyhow::Result<Profile>` | tests (and §4) |
| `Store::profile` | `pub fn profile(&self, id: u64) -> anyhow::Result<Option<Profile>>` | `lib.rs` |
| `Store::profiles` | `pub fn profiles(&self) -> anyhow::Result<Vec<Profile>>` | bin |
| `accounts::moderation::Reason` | `#[derive(Clone, Debug, PartialEq, Eq)] pub(crate) struct Reason`; `pub(crate) fn parse(text: &str) -> Option<Self>` | `moderation.rs`, `resources/host.rs`, `quic_tests.rs` |
| `Store::is_banned` | `pub(crate) fn is_banned(&self, account: u64) -> anyhow::Result<bool>` | `lib.rs` |
| `names::MAX_LEN` | `pub const MAX_LEN: usize = 20` | `config.rs` (`add_blocked_name`) |
| `names::Rules` | `#[derive(Clone, Debug)] pub struct Rules`, `impl Default`, `pub fn with_words(self, text: &str) -> Self` | bin |
| `auth::Auth` | `pub struct Auth` with the fields `portal: PortalKeys` and `server_key: std::sync::OnceLock<String>` kept (read by the surviving `set_server_key` and `portal`) | `lib.rs` (`OnceLock<auth::Auth>`), bin; must be `Send + Sync` |
| `Auth::new` | `pub fn new(store: Store, portal: PortalKeys) -> anyhow::Result<Self>` | bin, tests |
| `Auth::store` | `pub fn store(&self) -> &Store` | bin, `lib.rs` |
| `Auth::public_key` | `pub fn public_key(&self) -> String` | bin (`auth-key`, log), `discovery.rs` (`PUBLIC 1` answer), tests |
| `Auth::answer` | `pub fn answer(&self, frame: &str) -> String` | `lib.rs` (`AUTH` stream) |
| `ticket::Key` | `#[derive(Clone)] pub struct Key`; `pub fn issue(&self, profile: u64, expires: u64) -> String`; `pub fn check(&self, ticket: &str, now: u64) -> Result<u64, TicketError>` | `lib.rs`, tests |
| `ticket::TicketError` | `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum TicketError { Malformed, Forged, Expired }` | `check`'s result |
| `token::issue` / `validate` | `pub(crate) fn issue() -> String`; `pub(crate) fn validate(value: &str) -> Result<(), romevi_session::Error>` | `lib.rs` (`JOIN`, `RESUME`) |
| `launcher::Registry` | `#[derive(Default)] pub(crate) struct Registry(Mutex<BTreeMap<String, Lease>>)` (shape kept: the surviving `allow_prompts`, `prompts`, `bound` use `self.0`; tests use `launchers.0.lock()`) | `lib.rs` (`Shared::launchers`) |
| `launcher::Lease` | private struct with at least `expires: Instant`, `bound: Option<PlayerId>`, `prompts: bool` (read by the surviving methods) | |
| `Registry::issue` | `pub(super) fn issue(&self, profile: Option<u64>) -> Result<String, Error>` | tests |
| `Registry::valid` | `pub(crate) fn valid(&self, token: &str, profile: Option<u64>) -> bool` | `lib.rs`, `datagrams.rs`, `voice.rs` |
| `Registry::bind` | `pub(crate) fn bind(&self, token: &str, id: PlayerId) -> Result<(), Error>` | `lib.rs` (`join`), tests |
| `Shared::authorize_profile` | `pub(super) fn authorize_profile(&self, profile: Option<u64>) -> Result<(), Error>` | `lib.rs` (`join`) |
| `Shared::lease_stream` | `fn lease_stream<S: Duplex>(&self, wire: Wire<S>, first: &str, opened: &mut Option<String>) -> Result<(), Error>` | `serve_launcher` |
| `launcher::hex` / `decode` | `fn hex(bytes: &[u8]) -> String`; `fn decode(text: &str) -> Result<Vec<u8>, Error>` | the surviving test helper `LeaseClient` |
| `moderation::Removal` | `#[derive(Clone, Copy)] pub(super) enum Removal { Kick, Ban, Story }` | `lib.rs`, `resources/host.rs`, `quic_tests.rs` |
| `moderation::Pending` | `#[derive(Default)] pub(super) struct Pending(Mutex<BTreeMap<u64, Removal>>)` (shape kept: the surviving `remove` uses `self.0`); `pub(super) fn take(&self, connection: u64) -> Option<Error>`; `pub(super) fn forget(&self, connection: u64)` | `lib.rs`, `lobby_tests.rs` |
| `moderation::Command` | `pub(super) struct Command { pub source: u64, pub connection: u64, pub action: Action }` | `resources/host.rs`, `resources.rs`, `quic_tests.rs` |
| `moderation::Action` | `pub(super) enum Action { Remove { target: u64, connection: u64, removal: Removal, reason: Reason }, Unban { account: u64 } }` | same |
| `moderation::parse` | `pub(super) fn parse(line: &str, source: u64, connections: &BTreeMap<u64, u64>) -> Option<Result<Command, &'static str>>` | `resources/host.rs` (console and player commands) |
| `Shared::moderate` | `pub(super) fn moderate(&self, command: Command) -> anyhow::Result<String>` | `resources.rs`, `quic_tests.rs` |

Other items (no caller outside the package) must still exist with the behaviour below, under
names of the writer's choosing unless a section says otherwise.

### 0.4 What the writer must know about the surrounding code

- `romevi_session::Error` (crate `romevi-session`) is the error of the game protocol; its
  `code()` gives the word sent as `ERROR <word>`: `BadFrame` "frame", `Key` "key", `Launcher`
  "launcher", `Kicked` "kicked", `Banned` "banned", `Ticket` "ticket", `Story` "story".
- `romevi_quic::Close` closes a game's connection with a code: `Kicked` 1, `Banned` 2, `Story` 3,
  `Launcher` 4, `Replaced` 5.
- `Shared` (in `lib.rs`, package B-b) holds: `accounts: OnceLock<auth::Auth>` (set once by
  `Server::set_accounts`, which also calls `set_server_key` with the server's QUIC key
  fingerprint), `account_only: AtomicBool`, `key: String` (the server's shared join key; empty
  on the dedicated server), `launchers: launcher::Registry`, `removals: moderation::Pending`,
  `lobby: Mutex<Lobby>` (with `seats: BTreeMap<PlayerId, Seat>`; a `Seat` has `connection: u64`
  (0 = no connection), `left: Option<_>`, `profile: Option<u64>`, `launcher: Option<String>`),
  `Lobby::remove(id)`, `Shared::hang_up(connection, Close)`, and
  `Shared::signed_in(ticket: Option<&str>) -> Result<Option<(u64, String, String)>, Error>`
  (profile id, name, account; `Ok(None)` for no ticket or no accounts; `Error::Ticket` for a
  ticket that does not check out; `Error::Banned` for a banned profile). `key_matches(a, b)`
  in `lib.rs` compares two keys in constant time.
- `lib.rs` sends a stream whose first line starts with `AUTH` to `Auth::answer` and writes the
  answer back (or `ERROR accounts-off` when the server has no accounts); a stream whose first
  line starts with `LAUNCHER` goes to `serve_launcher`, which calls `lease_stream` and, when it
  returns for any reason, `lease_ended(token)` for the lease it opened (closing the game that
  joined on it with `Close::Launcher`).
- `romevi_session::Wire<S: Duplex>`: `write(&mut self, &str)` sends one line (ASCII, no newline,
  at most 8192 bytes); `read(&mut self)` returns the next line, which must arrive whole within the
  frame time limit (5 s), else an error.
- Logging macros of the crate: `info!`, `warn!`, `error!`, `debug!`, each
  `(category, format, args...)`.
- `auth::portal::PortalKeys::verify(&self, ticket, audience, server_key: Option<&str>, now) ->
  Result<portal::Account, &'static str>` checks a portal join ticket (`Account { id, name }`:
  the portal account id and the display name). Its `Err` words are `ticket`, `portal-key`,
  `signature`, `issuer`, `audience`, `expired`, `replayed`, `busy`, `server`.
- `accounts::profile_id(account: &str) -> u64` (kept, the owner's): SHA-256 of
  `romevi-account:<account>`, the first 8 bytes big-endian, top bit set. The same on every server.
- Dependencies already in `crates/romevi-server/Cargo.toml`: `redb` 2, `getrandom` 0.3, `hmac`
  0.12, `sha2` 0.10, `chacha20poly1305` 0.10, `hkdf` 0.12, `x25519-dalek` 2 (`static_secrets`),
  `serde_json`, `anyhow`.
- The owner's docs that describe this behaviour: `docs/HOSTING.md` (sign-in, the server key,
  `auth-key`, `profiles`, `add_blocked_name`, the console's `kick`/`ban`/`unban`) and
  `docs/moderation.md`. The launcher's side of `AUTH` and of the lease is
  `romevi-client/src-tauri/src/romevi/online.rs` (another repository): it must keep working
  unchanged.

---

## 1. Profiles: `accounts.rs`

The server keeps its players' profiles and its own keys in one `redb` database file (by default
`db/profiles.redb`; the path comes from `server.cfg`, package B-d). One profile per portal
account. Only one process may open the file at a time (a property of `redb`; the docs rely on it).

### 1.1 The on-disk format (constants `PROFILES`, `NAMES`, `CREWS`, `META`, `TICKET_KEY`, `AUTH_SECRET`)

Existing servers' files must keep working: these names and encodings are fixed.

| Table name (exact) | Key type | Value type | Contents |
|---|---|---|---|
| `"profiles"` | `u64` | `&str` | profile id -> profile record (§1.3) |
| `"names"` | `&str` | `u64` | name key (the in-game name in ASCII lower case, §3.8) -> profile id |
| `"meta"` | `&str` | `&[u8]` | the server's keys (below) |
| `"moderation_bans"` | `u64` | `&str` | §2.1 |
| `"crews"` | `&str` | `&str` | left by older servers (Story co-op progress); **deleted** when the store opens |

Keys in `"meta"`:

| Key (exact) | Value | Made |
|---|---|---|
| `"ticket_key"` | 32 random bytes: the HMAC key of server tickets (§5) | at open, if missing |
| `"auth_secret"` | 32 random bytes: the X25519 secret of the sign-in key (§4) | at open, if missing |
| `"transport_secret"` | 32 random bytes: the Ed25519 seed of the server's QUIC identity (its fingerprint is "the server key") | at open, if missing |
| `"portal_keys"` | JSON bytes written by `auth/portal.rs` (an object: key id -> 64 hex of the Ed25519 public key) | only by `save_portal_keys` |

The constants `TRANSPORT_SECRET = "transport_secret"` and `PORTAL_KEYS = "portal_keys"` survive in
the file; the writer re-creates the others (identifiers of the writer's choosing; the strings and
types are fixed). Files written by servers of the `86783b2` era may also hold the tables
`account_logins_v1`, `account_passwords_v1` and `account_refresh_v1`: leave them untouched
(never opened, never deleted).

### 1.2 `Profile`

Public struct, fields as in §0.3:

| Field | Meaning |
|---|---|
| `id` | the profile id, `profile_id(account)` |
| `name` | the in-game name, unique on this server without regard to case |
| `account` | the portal account id |
| `first_seen`, `last_seen` | Unix seconds of the first and the latest sign-in |

Derives `Clone, Debug, PartialEq, Eq` (tests compare profiles).

### 1.3 The profile record (`Profile::record`, `Profile::parse`)

A record is one line of text, five fields separated by a tab (`\t`), in this order:

1. the name;
2. a legacy field: servers of the Story era wrote the chosen character there (`jason`, `lucia`
   or `-`). Always **written as `-`**, and **ignored when read** (any text);
3. `first_seen`, decimal;
4. `last_seen`, decimal;
5. the account id, made safe by §1.18.

Example: a profile named `Lu`, first seen 1, last seen 2, account `account-7` is written
`Lu\t-\t1\t2\taccount-7`, and the old record `Lu\tlucia\t1\t2\taccount-7` reads as the same
profile.

Reading: split into at most five fields (the fifth takes the rest of the line, tabs included).
Fewer than five fields is an error whose message is `profile <id>: damaged record`. Fields 3 and 4
must parse as `u64` decimal, else an error. No other check. (Records written by servers of the
`86783b2` era hold a Discord display name in field 5; they read without error, with that text as
`account`; their ids never equal a `profile_id`, so they are never signed in again.)

### 1.4 `Store`

The open database plus the name rules (§3) given at open. `Send + Sync`. Every method below is one
`redb` transaction: reads use a read transaction, changes one write transaction that is committed
before the method returns, so each change is atomic and changes from several threads are serialised
by `redb`'s write lock. Fields: the writer's choice.

### 1.5 `Store::open(path, rules)`

Open the database file at `path`, creating it if it does not exist; on failure an error with the
context `opening <path>` (the path as displayed). Then initialise it (§1.7) and return the store.

### 1.6 `Store::in_memory()` (tests only)

A store on `redb`'s in-memory backend with `Rules::default()`, initialised like §1.7. Panics if
that fails. Each call gives a fresh, empty store (so two stores have different keys).

### 1.7 Initialising (`ready`)

In one write transaction: make sure the tables `"profiles"`, `"names"`, `"meta"` and
`"moderation_bans"` (§2.5) exist; delete the table `"crews"` if it exists (no error if it does
not); for each of `"ticket_key"`, `"auth_secret"`, `"transport_secret"` that `"meta"` lacks,
store 32 fresh random bytes from the operating system's random source (§5.2 `Key::random`); a key
already there is never replaced. Commit. Errors from `redb` or the random source are returned.

### 1.8 `Store::rules()`

`&Rules`: the name rules given at open. No caller outside the package; keep it (public).

### 1.9 `Store::ticket_key()`

The `"ticket_key"` bytes as a `ticket::Key`. Errors: missing (`no ticket key`), not 32 bytes long
(`ticket key length`), or a database error. (Message wording is the writer's; nothing reads it.)

### 1.10 `Store::auth_secret()` -> `anyhow::Result<[u8; 32]>`

The `"auth_secret"` bytes. Errors: missing (`no sign-in key`), not 32 bytes. Public.

### 1.11 `Store::transport_secret()`

The `"transport_secret"` bytes, `[u8; 32]`. Errors: missing (`no server key`), not 32 bytes
(`server key length`). The bin makes the server's QUIC certificate from it at every start, so the
server key (fingerprint) stays the same across restarts.

### 1.12 `Store::portal_keys()`

`Ok(Some(bytes))` with the `"portal_keys"` value as stored, `Ok(None)` when there is none.

### 1.13 `Store::save_portal_keys(json)`

Store `json` under `"portal_keys"` (replacing any earlier value) and commit.

### 1.14 `Store::sign_in(account, display_name, now)`

A player the portal vouched for signs in; return their profile, making it on their first sign-in.

1. `account` must be 1 to 64 bytes long with no control character (`char::is_control`); otherwise
   the error `not a portal account id` (nothing is written).
2. `id = profile_id(account)`.
3. In one write transaction:
   - **Known profile** (a record under `id`): read it (§1.3; a damaged record is an error);
     set `last_seen = now`; keep the name, `first_seen` and the stored account. The display name
     is **not** used: a returning player keeps their name.
   - **New profile**: the wanted name is `rules.default_name(display_name)` (§3.7). If its name
     key (§3.8) is free in `"names"`, take it; otherwise try `numbered(wanted, 2)`,
     `numbered(wanted, 3)`, ... (§3.9) until one is free. Insert name key -> `id` into `"names"`.
     The profile has that name, `account` (made safe by §1.18), `first_seen = last_seen = now`.
     The numbered names are not checked against the blocked words again.
   - If the profile's stored account differs from `account`, the error
     `profile <id> belongs to another account` (the transaction is not committed).
   - Write the record (§1.3) under `id`, commit, return the profile.

Example (from the owner's expectations): `sign_in("account-1", "Autumn Leaf", 100)` gives name
`Autumn_Leaf`, id `profile_id("account-1")`; then `sign_in("account-2", "autumn leaf", 100)` gives
`autumn_leaf2` (names clash without regard to case); then `sign_in("account-1", "New Display",
200)` gives `Autumn_Leaf`, first seen 100, last seen 200, account `account-1`; `profiles()` has 2.

### 1.15 `Store::profile(id)`

`Ok(Some(profile))` for a stored record, `Ok(None)` when there is none, an error for a damaged
record.

### 1.16 `Store::rename(id, name)` -> `anyhow::Result<Result<Profile, NameError>>`

Give a player a new name if it is allowed and free.

1. `rules.check(name)` (§3.6); a refusal is returned as `Ok(Err(that NameError))`, nothing written.
2. In one write transaction: the profile must exist, else the error `no such profile`. If the
   new name's key belongs to **another** profile, `Ok(Err(NameError::Taken))` and nothing changes.
   Otherwise remove the old name's key from `"names"`, insert the new key -> `id`, store the
   profile with the new name (exactly as given, case kept), commit, return `Ok(Ok(profile))`.
   Renaming to one's own name (any case) is allowed.

Public; no caller outside the package today.

### 1.17 `Store::profiles()`

Every stored profile, in ascending id order. A damaged record is an error. Used by
`romevi-server profiles`.

### 1.18 Text safe inside a record (`plain`)

Every control character (`char::is_control`, which includes tab and line breaks) becomes a space,
and the text is cut to its first 128 characters.

### 1.19 Tests

Existing tests that stay and must pass unchanged: `lobby_tests.rs`
`a_sign_in_ticket_puts_the_profile_name_on_the_player`,
`the_owner_and_listed_accounts_are_admins_and_no_one_else`,
`a_spawn_ordered_at_join_reaches_a_game_that_reaches_free_roam_later`; `auth/portal.rs` tests
(they use `save_portal_keys`/`portal_keys` only indirectly).

Tests to write (in `accounts.rs`):

- A first sign-in makes a profile with a free default name: the `Autumn Leaf` sequence of §1.14
  (two accounts, case clash gives the `2` suffix, a returning player keeps name and first-seen,
  last-seen updated, account kept, two profiles listed).
- A rename is checked and frees the old name: two players `Jesse` and `Kim`; renaming Kim to
  `JESSE` is `Taken`, to `sh1t` is `Blocked`; Jesse renames to `Jay` (ok), then Kim to `jesse`
  (ok, the old name is free), then Jesse to `Jay` again (ok: one's own name).
- An older record still reads: parse `Lu\tlucia\t1\t2\taccount-7` (name `Lu`, 1, 2,
  `account-7`) and write it back as `Lu\t-\t1\t2\taccount-7`.
- The keys survive reopening: open a store on a temporary file, read the ticket key, reopen,
  same bytes; the same for `transport_secret`; and `transport_secret` differs from
  `auth_secret`. Remove the file.
- New: a sign-in with an empty account, a 65-byte account or one with a control character is an
  error and makes no profile.
- New: a file holding a `"crews"` table (made with `redb` directly) opens, and the table is gone
  afterwards; existing `"meta"` keys are not replaced.

---

## 2. Account bans: `accounts/moderation.rs`

Bans belong to the account database, separately from anything a resource keeps for a player.
They survive restarts.

### 2.1 The `"moderation_bans"` table (`BANS`)

Table name `"moderation_bans"`, key `u64` (the banned profile id), value `&str`: the record
`<administrator id>\t<unix seconds>\t<reason>` (administrator id decimal, `0` for the console;
seconds decimal; the reason text, §2.2). Only the key's presence is read.

### 2.2 `Reason`

A ban or kick reason, checked: holds the trimmed text. `Clone, Debug, PartialEq, Eq`.

### 2.3 `Reason::parse(text)`

Trim white space at both ends. `Some` when the result is non-empty, at most **256 bytes**
(UTF-8 length), and has no control character; else `None`.

### 2.4 `Reason::text()`

`&str`: the checked text.

### 2.5 Opening the table (`ready`)

Called by §1.7 inside its write transaction: make sure `"moderation_bans"` exists.

### 2.6 `Store::is_banned(account)`

Whether `"moderation_bans"` has the profile id `account`.

### 2.7 `Store::ban_account(account, administrator, reason, now)` -> `anyhow::Result<()>`

`pub(crate)`. The caller has already checked the administrator's permission.

1. `account == administrator`: error `cannot ban your own administrator account` (nothing written).
2. In one write transaction: `account` must have a profile, else `account does not exist`;
   `administrator` must be `0` (the console) or have a profile, else
   `administrator account does not exist`. Insert (or replace) the record (§2.1). Commit; a
   commit failure has the context `saving account ban`.

### 2.8 `Store::unban_account(account)` -> `anyhow::Result<bool>`

`pub(crate)`. Remove the ban; `true` when there was one. Commit failure context
`removing account ban`.

### 2.9 Tests

Owner tests that stay: `quic_tests.rs`
`a_kick_a_ban_the_story_and_the_launcher_close_the_game_with_their_code` (uses `Reason::parse`).

Tests to write (in this file), all with profiles made by `sign_in`:

- A ban changes nothing else: an administrator and a player sign in; the administrator bans the
  player with reason `Repeated disruption`; the player is banned, the administrator is not, and
  the player's profile reads exactly as before.
- No self-ban, no bad reasons: an administrator banning their own id gets an error and is not
  banned; `Reason::parse("first\nsecond")` and a 257-byte reason are `None`.
- Bans survive reopening: on a temporary file (random name), ban a player, drop the store, open
  it again: still banned, profile unchanged. Remove the file.
- New: `unban_account` gives `true` and lifts the ban, then `false`; banning an id with no
  profile is an error; the console (administrator `0`) may ban.

---

## 3. In-game names: `names.rs`

What a player may be called, and the default made from their portal display name. The rule
matches the wire's (`romevi_session::validate_name`: 1 to 20 ASCII letters, digits, `-`, `_`).

### 3.1 `MAX_LEN`

`pub const MAX_LEN: usize = 20` (also the limit for an `add_blocked_name` word, `config.rs`).

### 3.2 `NameError`

`#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum NameError` with exactly these variants and
`Display` texts (shown to players and owners), and `impl std::error::Error`:

| Variant | When | Display |
|---|---|---|
| `Length` | empty, or more than 20 characters | `a name is 1 to 20 characters` |
| `Characters` | a character other than an ASCII letter, digit, `-` or `_` | `a name may only have letters, digits, - and _` |
| `Blocked` | contains a blocked word | `that name is not allowed` |
| `Taken` | another player has it | `another player has that name` |

### 3.3 The built-in blocked words (`BLOCKED`)

Exactly these 16, in their folded form (§3.10):

`fuck`, `shit`, `cunt`, `bitch`, `whore`, `slut`, `nigg`, `fag`, `retard`, `rape`, `nazi`,
`hitler`, `admin`, `moderator`, `romevi`, `rockstar`.

### 3.4 `Rules` and `Rules::default()`

The blocked-word list in force (`Clone, Debug`). `default()` holds the 16 built-in words.

### 3.5 `Rules::with_words(self, text) -> Self`

Add words from `text`, one per line: on each line, drop everything from the first `#` on (a
comment), trim, fold (§3.10); add the result if it is non-empty and not already in the list.
Order of the list does not matter. (The bin passes `server.cfg`'s `add_blocked_name` words
joined by newlines.)

### 3.6 `Rules::check(&self, name) -> Result<(), NameError>`

Whether `name` may be used (not whether it is free). In this order:

1. Empty or more than 20 characters (counted as `char`s): `Length`.
2. Any character other than ASCII letter, digit, `-`, `_`: `Characters`.
3. The folded name (§3.10) contains any blocked word as a substring: `Blocked`. The match is
   deliberately strict (`Scunthorpe_no` is blocked).
4. Else `Ok(())`.

### 3.7 `Rules::default_name(&self, display) -> String`

A name made from a display name:

1. From `display`, keep ASCII letters, digits, `-` and `_`; turn each space and each `.` into
   `_`; drop every other character.
2. Keep the first 20 characters of that.
3. Trim `_` and `-` from both ends.
4. If `check` accepts the result, return it; else return `Player`.

Examples: `Autumn Leaf` -> `Autumn_Leaf`; `✨✨` -> `Player`; `a.very.long.display.name.indeed`
-> `a_very_long_display`; `fuck` -> `Player`.

### 3.8 `key(name) -> String`

The key two names clash on: the name in ASCII lower case. `pub fn`.

### 3.9 `numbered(name, n: u32) -> String`

The `n`th try at a free name: the decimal `n` appended to the first `20 - digits(n)` characters
of `name` (0 if that would be negative), so the result is never longer than 20 characters.
`numbered("Jesse", 2)` = `Jesse2`; `numbered("aaaaaaaaaaaaaaaaaaaa", 12)` has length 20. `pub fn`.

### 3.10 Folding (`folded`)

Remove every `-`, `_` and space; lower-case ASCII letters; then read these characters as letters:

| Character | Read as |
|---|---|
| `0` | `o` |
| `1`, `!` | `i` |
| `3` | `e` |
| `4`, `@` | `a` |
| `5`, `$` | `s` |
| `7` | `t` |

Everything else stays as it is.

### 3.11 Tests

Owner tests that stay: `config.rs` tests on `add_blocked_name` (if any; they use `MAX_LEN`).

Tests to write (in `names.rs`):

- Names follow the wire rule: `Jesse_99` ok; empty and 21 `a`s are `Length`; `two words` and `ä`
  are `Characters`.
- Blocked words are found in disguise: `ShitLord`, `sh1t`, `s-h-i-t`, `Admin`, `Scunthorpe_no`
  are `Blocked`; `Rules::default().with_words("# extra\nbadword\n")` blocks `xBADWORDx`.
- A display name becomes a usable default: the four examples of §3.7.
- Numbered names stay within the limit: the examples of §3.9, and `key("JeSSe")` = `jesse`.
- New: `with_words` folds the words it adds (`b4dw0rd` added blocks `badword`), ignores blank and
  comment-only lines, and adds a word only once.
- New: every `NameError` displays the text of §3.2.

---

## 4. Sign-in for the launcher: `auth.rs` (`AUTH`)

The launcher, signed in to the portal, asks the portal for a one-minute join ticket for this server
(checked by `auth/portal.rs`). It sends that ticket to the server **sealed to the server's sign-in
key** on a one-shot stream, and gets a **sealed server ticket** (§5) back. No TLS is involved in
this exchange's secrecy; the sign-in key is the server's X25519 public key, which the launcher reads
from the server's `PUBLIC 1` answer or which `romevi-server auth-key` prints.

### 4.1 The exchange (wire format; fixed)

Request (one line): `AUTH 1 <launcher key> <nonce> <sealed join ticket>`

Answer (one line): `TICKET <nonce> <sealed reply>` or `ERROR <word>`

- All binary values are hex. The server writes lowercase; it accepts either case.
- `<launcher key>`: the launcher's X25519 public key, 32 bytes (a fresh key per request).
- `<nonce>`: 12 bytes. `<sealed ...>`: ChaCha20-Poly1305 output (ciphertext followed by the
  16-byte tag), no associated data.
- **Key derivation** (both directions use the same key): the X25519 shared secret of the
  server's secret and the launcher's public key is the input key material of HKDF-SHA256 with
  - salt = the launcher's public key (32 bytes) followed by the server's public key (32 bytes),
  - info = the ASCII bytes `romevi-auth-1` (constant `INFO`),
  - output length 32 bytes = the ChaCha20-Poly1305 key.
- The reply's plaintext is `<server ticket>\t<profile name>\t-`: three tab-separated fields. The
  third is always `-` (released launchers expect a third field; it meant a Story character once).
- The answer is sealed under a **fresh random 12-byte nonce** (operating-system random source),
  with the same key.

### 4.2 `TICKET_LIFE`

`pub const TICKET_LIFE: Duration` = 24 hours (86 400 s): how long a server ticket holds.

### 4.3 `Auth`

The sign-in service: owns the `Store`, the server's X25519 secret (from `Store::auth_secret`), the
`PortalKeys`, and `server_key: OnceLock<String>` (the server's QUIC key fingerprint in lowercase
hex, set once by `set_server_key`). The fields `portal` and `server_key` keep their names and types
(the owner's `set_server_key` and `portal` read them). `Send + Sync`.

### 4.4 `Auth::new(store, portal)`

Read `store.auth_secret()` (its error is returned) and build the service with an empty
`server_key`.

### 4.5 `Auth::store()`

`&Store`.

### 4.6 `Auth::public_key()`

The server's sign-in key: the X25519 public key of the secret, as 64 lowercase hex digits. Stable
across restarts (the secret is kept in the store).

### 4.7 `Auth::launcher_cipher(theirs: [u8; 32])` -> `Result<ChaCha20Poly1305, romevi_session::Error>`

`pub(crate)`. The key for a launcher's **lease** stream (§7): the same derivation as §4.1 (salt:
the launcher's public key `theirs`, then the server's public key) but with info = the ASCII bytes
`romevi-launcher-presence-1`. An HKDF failure (cannot happen at 32 bytes) is `Error::Launcher`.

### 4.8 `Auth::answer(frame)` -> `String`

The answer line to one `AUTH` request line. Steps, and the refusal word at each:

| Step | Refusal |
|---|---|
| Split on white space: exactly five fields, the first `AUTH` | `frame` |
| The second field is `1` | `version` |
| Field 3 is hex of exactly 32 bytes, field 4 hex of exactly 12 bytes, field 5 hex (even length, at most 16 384 hex digits) | `frame` |
| Derive the key (§4.1) and open field 5 with nonce field 4 | `sealed` |
| The plaintext is UTF-8 (the portal's join ticket) | `sealed` |
| `portal.verify(ticket, audience = public_key(), server_key = the set server key or None, now)` | its own word (`ticket`, `portal-key`, `signature`, `issuer`, `audience`, `expired`, `replayed`, `busy`, `server`); also logged: `info!("player", "a sign-in was refused: {word}")` |
| `store.sign_in(account.id, account.name, now)` | `server`; logged `error!("player", "could not keep a profile: {error:#}")` |
| `store.is_banned(profile.id)`: an error | `server` |
| banned | `banned` |
| `store.ticket_key()` | `server` |
| issue the server ticket `key.issue(profile.id, now + 86 400)` (§5.3), build the reply (§4.1), random nonce, seal | `server` on any failure |

Success: `TICKET <nonce hex> <sealed hex>`. Refusal: `ERROR <word>`. `now` is the current Unix
time in seconds (0 if the clock is before 1970).

Ordering facts callers and tests rely on: the profile is made (or its `last_seen` updated) before
the ban check, and the join ticket is spent by `verify` even when the sign-in is refused later, so
sending the same frame again gives `ERROR replayed`. The launcher turns each word into a sentence
(`online.rs`: `banned`, `expired`, `replayed`, `audience`/`issuer`/`signature`/`portal-key`,
`busy`/`server`, anything else shown as is).

### 4.9 Helpers (`Refused`, `cipher`, `now`, `hex`, `unhex`)

Internal; the writer chooses their shape. Needed behaviour: lowercase hex encoding; a hex decoder
that refuses odd length, non-hex digits and inputs longer than the limits above.

### 4.10 Tests

Owner tests that stay: all of `auth/portal.rs` tests; `lobby_tests.rs` tests that build
`Auth::new(Store::in_memory(), portal::testing::keys())`.

Tests to write (in `auth.rs`), with `auth::portal::testing` (`keys()`, `ticket(&claims)`,
`claims(audience, now, jti)`, `ACCOUNT`):

- Both sides derive the same key: with two fixed X25519 secrets A (server) and B (launcher), seal
  `x` with the server's derivation and open it with a key derived independently the launcher's way
  (salt B-public then A-public, info `romevi-auth-1`).
- A portal ticket gets a sealed server ticket: build a launcher request (fixed launcher secret,
  fixed nonce) carrying a join ticket for `public_key()`; the answer starts `TICKET`; opened, the
  reply's fields 2 and 3 are `Autumn_Leaf` and `-`; field 1 checks with the store's ticket key and
  names a profile whose account is `testing::ACCOUNT`; the same frame again gives `ERROR replayed`.
- Refusals say why: a join ticket made for another server's key gives `ERROR audience`; a frame
  sealed to another server's key gives `ERROR sealed`; a sealed `not-a-ticket` gives
  `ERROR ticket`; `AUTH 2 aa bb cc` gives `ERROR version`; `AUTH 1 zz` gives `ERROR frame`.
- New: a banned account's valid join ticket gives `ERROR banned`.
- New: two in-memory stores give different public keys; `public_key()` is 64 lowercase hex.

---

## 5. Server tickets: `ticket.rs`

What the launcher gets from `AUTH` and the game later shows in `JOIN`. Only this server can make
one (it alone holds the key); checking one needs no call to the portal. A ticket holds no portal
token.

### 5.1 The text form (fixed)

`t1.<profile id hex>.<expiry hex>.<mac hex>`

- `<profile id hex>`, `<expiry hex>`: lowercase hexadecimal of the `u64`, no leading zeros
  (`format!("{:x}")` style); expiry is Unix seconds.
- `<mac hex>`: HMAC-SHA256, keyed with the 32-byte ticket key, over the ASCII text
  `t1.<profile id hex>.<expiry hex>` (everything before the last dot), as 64 lowercase hex digits.

Example: profile 42 with expiry 1000 is `t1.2a.3e8.<64 hex>`.

### 5.2 `Key` and its constructors

`#[derive(Clone)] pub struct Key`: the 32-byte ticket key. Public API to keep:
`pub fn random() -> anyhow::Result<Self>` (32 bytes from the operating system's random source;
error when it is unavailable), `pub const fn from_bytes(bytes: [u8; 32]) -> Self`,
`pub const fn bytes(&self) -> &[u8; 32]`.

### 5.3 `Key::issue(profile, expires)`

The ticket text of §5.1.

### 5.4 `Key::check(ticket, now)` -> `Result<u64, TicketError>`

The profile id a ticket names, if this key made it and it holds at `now`. Checks in this order:

1. Longer than 128 bytes: `Malformed`.
2. Split at the **last** `.` into body and mac; no `.`: `Malformed`.
3. The body is exactly three `.`-separated fields, the first `t1`; else `Malformed`.
4. Profile id and expiry parse as hexadecimal `u64` (either case); else `Malformed`.
5. The mac is exactly 64 hex digits; else `Malformed`.
6. The HMAC over the body **as received** matches, compared in constant time (the HMAC library's
   verification); else `Forged`.
7. `now >= expiry`: `Expired`.
8. Else `Ok(profile id)`.

### 5.5 `TicketError`

`Malformed`, `Forged`, `Expired` (derives `Clone, Copy, Debug, PartialEq, Eq`). `lib.rs` turns
any of them into `Error::Ticket`.

### 5.6 Tests

Owner tests that stay: `lobby_tests.rs` `a_sign_in_ticket_puts_the_profile_name_on_the_player`
(expects an expired ticket, `t1.4d.ffffffff.00` and `nonsense` to be refused).

Tests to write:

- A ticket names its profile until it expires: key of 32 bytes `7`; a ticket for profile
  1 578 705 993 343 176 724 expiring at 1000 checks to that id at 999 and is `Expired` at 1000.
- A changed or foreign ticket is refused: with key `7`s, a ticket for 42 until 1000; key `8`s
  says `Forged`; the expiry changed from `.3e8.` to `.fffffff.` is `Forged`; the profile changed
  from `t1.2a.` to `t1.2b.` is `Forged`; `t1.2a.3e8.zz` and `hello` are `Malformed`.
- Random keys differ.
- New: the text form is exactly `t1.2a.3e8.` followed by 64 lowercase hex digits; a 129-byte
  input is `Malformed`.

---

## 6. Session tokens: `token.rs`

The secret a member uses to take its seat back after its connection drops (`RESUME <version>
<token>`, `lib.rs`). Player ids are sequential and public, so they cannot prove who resumes. The
token is known only to the server and that member, compared in constant time (`key_matches`, in
`lib.rs`), replaced on every resume (`lib.rs` calls `issue` again), and **never logged**.

### 6.1 `issue()` -> `String`

A new token: **128 bits from the operating system's random source** (`getrandom`), as 32
lowercase hexadecimal digits. Every call gives an independent value. If the random source fails,
the writer chooses: panic, or retry; it must never return a predictable or repeated value.

### 6.2 `validate(value)` -> `Result<(), Error>`

`Ok` when `value` is exactly 32 characters, each `0`-`9` or `a`-`f` (lowercase only); else
`Err(Error::BadFrame)`. The client sends the token back exactly as received.

### 6.3 Tests

Owner tests that stay: the join and resume tests of `lobby_tests.rs` and `quic_tests.rs` (every
join issues a token; resume validates and replaces it; that logic is B-b's).

Tests to write: two tokens are well formed (pass `validate`) and differ, and a token's two halves
differ; `validate` refuses 31 or 33 characters, uppercase hex and a non-hex character.

---

## 7. The launcher's lease: `launcher.rs`

While a player plays, their launcher keeps a **lease** open on its own encrypted stream to the
server and renews it. A game joins with the lease (`JOIN ... <ticket> <lease>`); when the lease
ends (closed, expired, its stream lost, or the account banned) the game on it is closed with
`Close::Launcher` and asks its launcher to join again.

### 7.1 `LIFE`

A lease lasts **8 seconds** from its opening or last renewal. Told to the launcher as
`"ttl_ms": 8000`. (The launcher pings every 2 s.)

### 7.2 `Lease`

Per lease: the profile it was opened for (`Option<u64>`; `None` for a launcher without a ticket),
when it expires (`Instant`), the player its game joined as (`bound: Option<PlayerId>`), whether
the account was banned since, and whether the launcher shows profile prompts (`prompts: bool`).
The fields `expires`, `bound` and `prompts` keep these names and types (the owner's
`allow_prompts`, `prompts` and `bound` read them).

### 7.3 `Registry`

`#[derive(Default)] pub(crate) struct Registry(Mutex<BTreeMap<String, Lease>>)`: the leases by
token. Shape fixed by the surviving code. Every method locks the map for its whole work.

### 7.4 `Registry::issue(profile)` -> `Result<String, Error>`

1. Lock (a poisoned lock is `Error::Launcher`).
2. Drop every expired lease (expiry at or before now).
3. If **128** leases remain: `Error::Launcher`.
4. Token: `l1.` followed by 32 random bytes (operating-system source) as 64 lowercase hex digits
   (`lib.rs` tells a lease from a ticket by the `l1.` prefix). Random failure: `Error::Launcher`.
5. Store a lease for `profile`, expiring in 8 s, not bound, not banned, no prompts. Return the
   token.

### 7.5 `Registry::valid(token, profile)` -> `bool`

True when the lease exists, is not banned, has not expired, and was opened for exactly `profile`
(`None` matches only `None`). A poisoned lock: false.

### 7.6 `Registry::bind(token, id)` -> `Result<(), Error>`

Record that the lease's game joined as `id`. The lease must exist, not be banned, not be expired
and not be bound already; else `Error::Launcher`. A poisoned lock: `Error::Launcher`. (One game per
lease.)

### 7.7 `Registry::ping(token)` -> `Result<(), Error>`

Renew a lease. Missing or expired: `Error::Launcher`. Banned: `Error::Banned` (checked after the
first). Else the expiry becomes now + 8 s. A poisoned lock: `Error::Launcher`.

### 7.8 `Registry::revoke_profile(profile)`

`pub(crate)`. Mark every lease opened for `Some(profile)` as banned (it stops being `valid` at
once, and its next ping is told `banned`). A poisoned lock: log
`warn!("admin", "revoking a banned player's launcher session failed: {error}")`.

### 7.9 The lease guard (`Owner` and its `Drop`)

The lease stream owns its lease through a guard; when the guard is dropped (the stream closes the
lease, ends, fails or is refused), the lease is removed from the registry at once. A poisoned lock:
log `debug!("player", "cleaning up launcher sessions failed: {error}")`.

### 7.10 `Shared::authorize_profile(profile)` -> `Result<(), Error>`

Whether a profile (or no profile) may play here. Used by `join` and by the lease's `open`.

1. If `profile` is `Some(p)` and accounts are configured: `store.is_banned(p)`; an error is
   `Error::Ticket`; banned is `Error::Banned`.
2. If the server is not account-only (`account_only` false): `Ok`.
3. Account-only: `profile` must be `Some`, else `Error::Ticket`.

### 7.11 `Shared::lease_stream(wire, first, opened)` (the lease protocol; fixed)

Serves one launcher stream from its first line (`first`, already read) to its end.

**Frames.** Each request line is `LAUNCHER 1 <launcher key> <nonce> <sealed request>` (§7.12);
each answer line is `LEASE <nonce> <sealed reply>` (§7.13), or the plain line `ERROR launcher`.
Requests and replies are JSON objects. Every answer is written before the next request is read;
the next request is read with `Wire::read` (it must arrive within the frame time limit).

**Peer.** The launcher key of every request on a stream must equal the first request's; a
different one is a refusal.

**Operations** (`"op"`):

| Request | Condition | Reply |
|---|---|---|
| `{"op":"open","ticket":<server ticket>,"key":<join key>,"features":[...]}` (`"role"` may be present and is ignored) | no lease open on this stream yet | see below |
| `{"op":"ping","sequence":<n>}` | `n` a JSON unsigned integer **greater** than the last accepted sequence (0 before any), and a lease open on this stream | `{"sequence":n,"ttl_ms":8000}` plus what `lease_news` adds (`players`, `capacity`, `presence`, `profile_asks`) |
| `{"op":"close","why":<word>,"code":<n>}` (`why` and `code` optional) | a lease open on this stream | `{"closed":true}`; the lease is removed. `why` (`quit`, `switch`, `single-player`, `crash` with the exit `code`) frees the seat of the lease at once, or on a server that asks for no lease that of its profile. After `start` it frees no seat, and `joins` ends it |
| `{"op":"start"}` | a lease open on this stream | `{"starting":true}`; the launcher starts the game for this server now: the console says so, and what becomes of it as the lease closes |
| anything else (unknown or missing op, a second `open`, `close` without a lease, a ping without a lease or with a sequence not greater) | | refusal |

**`open` in detail.**

1. `ticket`: the string, if present and non-empty; else none.
2. `signed_in(ticket)` then `authorize_profile(profile)`. If either gives `Error::Banned`, the
   reply is the sealed `{"error":"banned"}` (the launcher shows "You are banned from this
   server.") and the stream ends after it. Any other error is a refusal.
3. Without a profile (no ticket, or no accounts): the server's join `key` must be non-empty and
   equal (`key_matches`, constant time) to the request's `"key"` string (missing = empty); else a
   refusal. (On the dedicated server the key is empty, so a ticket is required.)
4. `launchers.issue(profile)` (its error is a refusal).
5. If `"features"` is an array containing the string `profile-ask` (`PROFILE_ASK`), call
   `launchers.allow_prompts(token)`.
6. Set `*opened = Some(token)` (so `serve_launcher` can end the game on it later), keep the
   guard (§7.9) for this stream.
7. Reply `{"lease":<token>,"ttl_ms":8000,"protocol":<romevi_session::VERSION as a number>}`
   (`VERSION` is the protocol version string, today `"18"`; 0 if it does not parse).

**`ping` in detail.** Check the sequence, then that a lease is open, then `launchers.ping(token)`:
`Error::Banned` gives the sealed reply `{"error":"banned"}` (the stream stays open; the next ping
gets the same); any other error is a refusal. Then record the sequence and reply.

**Refusals and the end.** Any refusal (a frame that does not open, a wrong peer, a rule above)
writes the line `ERROR launcher` and ends the stream (`Ok(())`; the lease, if any, is removed by
its guard). After a reply is written, if no lease is open on the stream (after `close`, or after
an `open` answered `banned`), the stream ends (`Ok(())`). A failed write or read returns its error
(the lease goes with the guard). In every case `serve_launcher` then calls `lease_ended`.

### 7.12 Opening a request (`open_launcher`)

From a line: split on white space; exactly five fields; the first `LAUNCHER`, the second `1`;
fields 3, 4, 5 hex-decoded (§7.15); field 3 must be 32 bytes (the launcher's X25519 public key),
field 4 12 bytes (nonce). The cipher is `accounts.launcher_cipher(key)` (§4.7; no accounts
configured is a refusal). Open field 5 with the nonce (no associated data); failure is a refusal.
The plaintext must be at most **2048 bytes** and parse as JSON; else a refusal. Gives the
launcher key, the cipher and the JSON value. All failures are `Error::Launcher`.

### 7.13 Sealing a reply (`seal`)

The reply's compact JSON text, sealed with the stream's cipher under a fresh random 12-byte nonce,
as the line `LEASE <nonce hex> <sealed hex>` (lowercase hex). Random or seal failure:
`Error::Launcher`.

### 7.14 `hex(bytes)`

Lowercase hex, two digits per byte.

### 7.15 `decode(text)` -> `Result<Vec<u8>, Error>`

Hex to bytes: refuse (`Error::Launcher`) text longer than **6144** characters, of odd length, not
ASCII, or with a non-hex digit; either case accepted.

### 7.16 Tests

Owner tests that stay and must pass unchanged (in `launcher.rs`):
`a_ping_tells_the_launcher_the_count_and_its_players_presence` and
`a_launcher_that_shows_prompts_hears_its_players_profile_asks` (the latter drives the whole lease
protocol over QUIC with the test helper `LeaseClient`, which derives the key with info
`romevi-launcher-presence-1` and uses `hex`/`decode`); also `quic_tests.rs`
`a_kick_a_ban_the_story_and_the_launcher_close_the_game_with_their_code` (`lease_ended`), and the
`lobby_tests.rs` join tests.

Tests to write (in `launcher.rs`, the helper `account_server(store)` is available):

- A ban ends that account's leases only: leases for profiles 7 and 8; revoke 7; 7's lease is no
  longer valid and its ping gives `Error::Banned`; 8's lease stays valid and pings fine.
- Account access needs a real profile and a live lease: an account server with a signed-in
  profile and a ticket for it; `JOIN <VERSION> guest testplayer -` is `Error::Ticket`; with the
  ticket but no lease `Error::Launcher`; `authorize_profile(Some(id))` is ok and
  `authorize_profile(None)` is `Error::Ticket`; with ticket and a lease issued for the profile the
  join succeeds; after that member is dropped and the lease removed, a new lease joins again.
- A game whose lease ended joins again with a new one: with `require_launcher`, join with ticket
  and lease, drop the member and remove the lease; `RESUME <VERSION> <token>` is `Error::Key`; a
  fresh join with a new lease succeeds.
- Every player joins alike and no one hosts: two profiles with tickets and leases; a join with
  role `host` is `Error::BadFrame`; both join as `guest`.
- A lease is bound to its profile: issued for `Some(7)`, valid for 7, not for 8.
- A closed launcher's lease is gone: dropping the guard makes the lease invalid.
- An expired lease cannot be renewed: set its expiry in the past; not valid; ping fails.
- New: the 129th live lease is refused with `Error::Launcher`; expired leases do not count.
- New: `bind` twice on one lease fails the second time.
- New (over the wire, with `LeaseClient`): a ping whose sequence is not greater than the last
  gives `ERROR launcher` and ends the stream; a banned account's `open` gets the sealed
  `{"error":"banned"}`.

---

## 8. Kick, ban, unban: `moderation.rs`

Commands come only from the host console (source 0) or from a player through a resource
(`ExecuteCommand`), after the resource host checked the player's permission (`resources/host.rs`).
`docs/moderation.md` describes them to owners.

### 8.1 `Removal`

Why a seat was taken: `Kick` (a moderator), `Ban`, `Story` (the game did not reach free roam in
time; set by `lib.rs`). `Clone, Copy`. Each maps to an error word and a close code:

| Removal | `Error` (from `Pending::take`) | `Close` |
|---|---|---|
| `Kick` | `Error::Kicked` | `Close::Kicked` |
| `Ban` | `Error::Banned` | `Close::Banned` |
| `Story` | `Error::Story` | `Close::Story` |

### 8.2 `Pending`, `take`, `forget`

The removal waiting to be told to each connection (`connection id -> Removal`), so that the
connection's next request is answered with the reason before it is closed. Shape fixed (§0.3);
the owner's `remove(connection, removal)` inserts.

- `take(connection) -> Option<Error>`: remove the connection's entry and return its error
  (table above); `None` when there is none or the lock is poisoned.
- `forget(connection)`: remove the entry if any (called when a member's connection ends). A
  poisoned lock: log `debug!("admin", "cleaning up a removal failed: {error}")`.

### 8.3 `Command`

`source`: the player id who gave it (0 = the console); `connection`: the connection id the source
had when it gave it (0 for the console); `action`.

### 8.4 `Action`

`Remove { target, connection, removal, reason }` (the target player id, the target's connection
id when the command was given, kick or ban, the reason) or `Unban { account }` (a profile id).

### 8.5 `parse(line, source, connections)`

`connections`: player id -> connection id of the players now connected (0 = none). Returns
`None` when the line is not one of these commands (it goes to other handlers), else
`Some(Ok(command))` or `Some(Err(message))`; a recognised command is consumed even when its
arguments are wrong.

1. Strip every leading `/`; split on white space; the first word (none: `None`), compared without
   regard to ASCII case with `kick`, `ban`, `unban` (the list `PLAYER_COMMANDS`, which stays);
   another word: `None`.
2. The next word must parse as a non-zero `u64`; else
   `Use /kick <player> [reason], /ban <player> <reason>, or /unban <account>.`
3. `unban`: any further word gives `Use /unban <account>.`; else `Action::Unban { account }`.
4. `kick`/`ban`: the target's connection from `connections`, present and non-zero, else
   `Player is not connected.`; the reason is the remaining words joined by single spaces, or
   `Removed by an administrator.` when there are none; `Reason::parse` must accept it, else
   `The reason must contain 1 to 256 bytes without control characters.`; `Action::Remove` with
   `Removal::Ban` for `ban`, `Removal::Kick` for `kick`.
5. The source's connection: 0 for source 0; else from `connections`, present and non-zero, else
   `Administrator is no longer connected.`
6. `Ok(Command { source, connection, action })`.

The messages are shown to the administrator; keep them as written.

### 8.6 `Shared::moderate(command)` -> `anyhow::Result<String>`

Carries out a parsed command; returns the message for the administrator or an error (the callers
log it and tell the administrator that moderation failed).

1. Lock the lobby (poisoned: error `session unavailable`); hold it until the seat is removed.
2. The administrator's profile id: 0 for source 0; else the source's seat must exist with the
   command's `connection`, not have left, and have a profile; else the error
   `administrator account is no longer connected`.
3. `Unban { account }`: accounts must be configured (else `accounts are not configured`);
   `unban_account(account)` false gives the error `account is not banned`; success message
   `Account <account> was unbanned.`
4. `Remove { target, connection, removal, reason }`: the target's seat must exist with that
   `connection` and not have left; else `target connection changed; repeat the command` (a target
   who reconnected meanwhile is not removed by an old command).
   - Kick (or Story): message `Player <target> was kicked.`
   - Ban: the seat must have a profile (else `target has no authenticated account`); accounts
     must be configured (else `accounts are not configured`); `ban_account(profile,
     administrator, reason, now)` (its errors are returned, e.g. a self-ban); then
     `launchers.revoke_profile(profile)`; message
     `Player <target> was banned. Account <profile>; use /unban <profile> to reverse it.`
   - Record the removal for the target's connection in `removals` **before** removing the seat
     (poisoned: error `disconnect notifications unavailable`).
   - Remove the seat (`lobby.remove(target)`), release the lobby lock.
   - Close the target's connection at once: `hang_up(connection, Close::Kicked / Banned /
     Story)`.
   - Log `info!("admin", "player {target} {what} by {by} · {reason}")` where `what` is `kicked`
     (Kick, Story) or `banned`, and `by` is `the console` for administrator 0, else
     `account <administrator>`. This is the moderation audit line `docs/moderation.md` refers to.
   - Return the message.

### 8.7 Tests

Owner tests that stay: `quic_tests.rs`
`a_kick_a_ban_the_story_and_the_launcher_close_the_game_with_their_code`; `lobby_tests.rs`
`only_games_in_free_roam_enter_the_world_and_stuck_ones_are_removed` (`removals.take` gives
`Error::Story` once, then nothing); `resources/tests.rs`
`only_admins_run_restricted_commands_and_every_player_gets_an_answer`; `resources/players/tests.rs`
`a_player_kicked_leaves_as_kicked_and_one_whose_game_reconnected_stays_the_same_player`.

Tests to write (in `moderation.rs`, new: the file has none today):

- `parse`: `say hi` is `None`; `/KICK 3` with player 3 connected gives a kick with reason
  `Removed by an administrator.`; `kick 3 too  many   spaces` joins the reason as
  `too many spaces`; `ban 0` and `ban x` give the usage message; `unban 5 extra` gives
  `Use /unban <account>.`; `kick 9` for a player not connected gives `Player is not connected.`;
  a 300-byte reason gives the reason message; a source not connected gives
  `Administrator is no longer connected.`
- `Pending`: `remove` then `take` gives the matching error once; `forget` clears it.
- `moderate` on an account server: banning a signed-in player bans the account, ends its leases
  (`valid` false), removes the seat and returns the message naming the account; `unban` of that
  account then succeeds and a second `unban` errors with `account is not banned`; a command whose
  target connection changed is refused and nothing happens.

---

## 9. Not changed: `crates/romevi-quic/`

The similarity check flagged idioms in the owner's QUIC crate (one-line constructors over
`[u8; 32]`, `fmt` impls, `io::Error::new`, `local_addr` delegation, thread joins). The crate was
written after the outside author's last commit and holds none of their code. Nothing to rewrite.
