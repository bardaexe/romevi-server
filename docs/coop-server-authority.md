# Server-authoritative co-op for Darner

Design, 2026-12-04, against `D:\TSTI\darner new` at `e24d58c` (main).
Line numbers in sections 1 to 4 refer to that tree, and those sections
describe the starting point and the plan, including the switch
`DARNER_COOP_SERVER_AUTHORITY` that no longer exists. The branch
`coop-server-authority` has since moved the server, and the branch
`coop-cleanup` removed the client-decided path and the switch (see
"Progress on the branch" and "Cleanup" at the end).

## Why

The client (GPL-3.0) may be published; the dedicated server stays private.
Today a substitute server is about 350 lines: it checks keys and seats, keeps
the newest motion per player, and relays what the host's client decided. The
goal is that the client *reports what its title observes* and *applies what
the server decides*, so a substitute server must rebuild the decisions, not
only the message format, and so that the published client no longer contains
those decisions at all. It must still play the same, and latency matters:
GTA 6 under emulation runs at about 15 fps (one frame is about 66 ms) and the
other player is on another PC.

## 1. Who decides what today

### Client (host or guest process)

| Decision | Where | Notes |
|---|---|---|
| **Story cast** (Prologue / Lucia only / Duo / Duo with Lucia as host): which protagonist the guest gets | `crates/darner-hle/src/coop_avatar.rs:49-73` (`TitleSample::cast`), published at `:150-159` | The only real game rule in co-op. 3 s settle (`:21`), "moved 1 m from where control began" proves a protagonist, both proven → guest gets the other one. The server just stores what the host says. |
| Which protagonist the local avatar is | `coop_avatar.rs:76-87` (`story_character`, model ids `:24-25`) | Observation of title memory; must stay on the client. |
| Local avatar pose and heading | `coop_avatar.rs:312-353` (`read_local_avatar`, `decode`) | Observation; stays. |
| Motion sequence numbers | `crates/darner-session/src/game.rs:63-85` (`update_avatar`) | Client numbers its own samples. |
| Exchange timing (50 ms in game, 1 s in lobby) | `game.rs:17-18`, `:155-160` | Client polls; the server only answers. |
| Cast → character mapping per role | `crates/darner-session/src/story.rs:18-26` (`StoryCast::character`) | Used by the client to pick the replica's model (`game/actors.rs:145-153`) and the status line (`crates/darner-gpu/src/host/menu/coop.rs:172`). |
| Stale-frame ordering, world change detection | `game/actors.rs:89-103` | (session, world_epoch, revision) ordering. |
| Guest waits for host / for the story to load | `game/actors.rs:105-118`; `coop_avatar/guests/native.rs:195-199` | `follow_story` does not load the host's checkpoint; both players start from the same save. |
| Which remote players get a replica (interest) | `coop_avatar/guests.rs:21` (`REPLICA_RADIUS` 96 m), `:113-117` (`nearby`), `:90` (`DARNER_COOP_SHOW_HOST`) | Pure client decision. |
| Spawn / move / retire replicas | `game/actors.rs:120-170`, `guests/native.rs:202-280` | Engine calls; must stay local. |
| Role request (host/guest), name | `coop.rs:138-153`, `coop/window.rs:734-739` | Client chooses its role with the key it holds. |

### Server (`crates/darner-session/src/server.rs`)

| Rule | Where |
|---|---|
| Protocol version gate (`"4"`) | `server.rs:189-191`; `lib.rs:22` |
| Key check per role, constant-time compare | `server.rs:204-210`, `:333-340` |
| One host; host seat reserved; capacity | `server.rs:211-219` |
| Player IDs: sequential `next_id` | `server.rs:220-221` (predictable, not a token) |
| World reset (epoch++ and clear motion) on host join, host leave, cast or mission change | `server.rs:232-234`, `:140-152`, `:279-281`, `:324-330`; rule in `story.rs:75-78` (`changes_world`) |
| Motion accepted only for current epoch, only with a host present (Story), only if newer | `server.rs:247-266`; `motion.rs:60-63` |
| Only the host may publish story; free-roam has none | `server.rs:267-285` |
| Rate limit 25 ms per request, 24 sockets | `server.rs:18-19`, `:172-175` |
| Frame limits and validation (1024 bytes, ASCII, finite poses) | `lib.rs` `Wire`, `motion.rs:12-21`, `parse_snapshot` |
| Inspection with the guest key | `inspect.rs:20-37` |

### What a substitute server needs today

Accept `JOIN 4 role name key`, answer `JOINED n`; keep a map of players; answer
`POLL`/`SYNC` with `STATE …` (format: `server.rs:295-321`); store `STORY` from
the host; bump `world_epoch` on the four events above; drop motion with an old
epoch. Every message type, every field and the client that drives it are in
the published crate (`darner-session` contains the server too). A skilled
person rebuilds this in an afternoon, or simply builds `darner-server` from
the published source, because **the server is in the same crate as the
client** (`crates/darner-session/src/server.rs`, `src/bin/darner-server.rs`).

## 2. Target design

Principle: **the client observes and applies; the server decides.** The
client keeps only what needs no round trip: its own avatar (the title runs it
at full local rate, which is the "prediction"), reading title memory, and
executing engine operations for replicas. Nothing per-frame ever waits for
the server.

### 2.1 Crate split (the precondition for "a published client does not contain it")

Moving logic to the server does not hide it while the server is in the client's
crate. Final layout:

| Crate | Repo | Contents (current files) |
|---|---|---|
| `darner-session` (public, GPL) — protocol + client | this repo | `lib.rs`: `Mode`, `Role`, `PlayerId`, `Player`, `Snapshot`, `Error` (+ `code`/`from_code`), `Wire`, `Connection`, `parse_snapshot`, `validate_name`, `validate_key`, `parse_field`, constants `VERSION`/`AUTHORITY_VERSION`/`FRAME_LIMIT`/timeouts. `motion.rs` (`Motion`, `Transform`, parse/write; `is_newer_than` stays for the client's own ordering). `story.rs`: `StoryState`, `StoryCheckpoint`, `StoryCharacter`, parse/write — **without** `changes_world` (`story.rs:75-78`, server-only) and, from step 4, without `StoryCast::character` (`:18-26`). `control.rs` (staged). `inspect.rs:12-18` (`inspect`, client side). `game.rs`, `game/actors.rs` (title-side exchange and replica application). Writers that the server needs (`Motion::write`, `StoryState::write`, `Control::parse`, a new `Snapshot::write` replacing `encode_state`) become `pub` in a `codec` module: format only, no rules. |
| `darner-session-server` (private) — every rule | separate private repo (recommended) | `server.rs` (all of it: `Server`, `ServerOptions`, `Lobby`, `Member`, `Shared::join/request`, `key_matches`, `MAX_SOCKETS`, `MIN_REQUEST_GAP`), `server/cast.rs` (staged), `server/story_tests.rs`, `inspect.rs:20-37` (`authenticate`), `story.rs:75-78` (`changes_world`), `src/bin/darner-server.rs`, `tests/story_tcp.rs` (it spawns the server binary; depends on `darner-session` as a dev-dependency for `Connection`). Later steps add `progress`, `session` (tokens), `interest`, `validate`. |

Done on the branch (see "Progress on the branch"): the server now lives in
`crates/darner-session-server`, **still inside this workspace** so that it
builds and tests with `cargo test -p darner-session-server` while the work
continues. It is meant to move to its own private repository before the
client is published; until then, publishing this tree publishes the server
too. Moving it is: copy the folder into the private repo, give it a
`[workspace]` of its own, change `darner-session.workspace = true` to a path
or git dependency on this repository, and delete the folder here (plus its
three lines in `Cargo.lock`).

Rules for the split:
- `darner-session-server` depends on `darner-session` (path or git). Nothing
  depends on `darner-session-server`; verify with
  `cargo tree -i darner-session-server` from the client workspace (must fail:
  not a member) and from the server workspace (only the binary).
- Put the server crate **outside** this workspace. The workspace takes
  `members = ["crates/*", …]` (`Cargo.toml:3`), so any crate under `crates/`
  ships with a published tree. A private repo with
  `darner-session = { git = "…", rev = "…" }` or a path to a checkout keeps
  versions in step.
- `darner-gpu` (`crates/darner-gpu/Cargo.toml:11`) and `darner-hle` (via
  `darner_gpu::multiplayer`, `crates/darner-hle/src/lib.rs:47`) keep depending
  on `darner-session` only.
- Licence note (not legal advice): GPL obligations attach to distributing a
  binary. A server that you only run yourself need not be published. If you
  ever hand the server binary to others, it links GPL code from
  `darner-session` and the obligations apply to it.

### 2.2 Per-piece design

**A. Story cast (step 1, staged).**
Now: host client decides (`coop_avatar.rs:49-73`) and sends `STORY <cast> <cp>`.
Target: host sends `OBSERVE <seq> <jason|lucia|->` when its controlled
protagonist or avatar entity changes; its existing `SYNC` motion carries the
pose. The server's `CastTracker` applies settle time, the walking test and the
mapping, and publishes the cast in `STATE` with the same world reset.
Client keeps: reading the model id. Latency: none added; `OBSERVE` is sent only
on change (one extra request, about 25 ms of server gap, a few times per
session); the decision happens while handling the `SYNC` that proves it.

**B. Character per player (step 4).**
Now: client maps cast + role to a character (`story.rs:18-26`).
Target: `STATE` carries each player's assigned character
(`id:role:name:char:motion…`); `StoryCast` becomes a server-internal type. The
client spawns the model it is told to (`game/actors.rs:145-153` reads
`player.character`).

**C. Story progress / checkpoint (step 3).**
Now: `STORY` lets the host set any `mission checkpoint` (`server.rs:267-285`);
the real client never reports one (it copies the snapshot's value,
`coop_avatar.rs:151-155`), so progress sync does not exist yet beyond the cast.
Target: the host reports `PROGRESS <mission> <checkpoint>` as an observation;
the server owns the rules: ordering (checkpoints only advance within a
mission; a mission change is accepted only along the server's mission table;
a backwards jump is a host reload and needs both players to resync), when the
world resets (`changes_world` moves to the server), and which cast a mission
forces (mission → cast table). The guest receives the decided checkpoint and
`follow_story` (`guests/native.rs:195`) eventually loads it. Needs title
integration to read the checkpoint id first.

**D. Joining, hosting, host migration, IDs, tokens (step 5).**
Now: role chosen by the client and checked by key; host leaving resets the
story immediately (`server.rs:146-149`); IDs are sequential (`:220`).
Target: `JOINED <id> <token>`: the server issues a random 128-bit session token
(from the OS RNG; `getrandom` or `BCryptGenRandom`) bound to the seat, role and
lobby epoch. `RESUME <token>` within a grace period (for example 20 s)
returns the same seat, role, player id and, for the host, keeps the story
instead of resetting it, so a dropped TCP connection on a 15 fps machine no
longer ends the mission. The server decides who is host: the client sends a
role preference with its key; with no host for longer than the grace period
the server resets the story (as today) and may offer the host seat to a
guest that holds the host key. True migration of the *world* to the guest is
not possible: the host's title owns the world, so "migration" means keeping
the lobby, cast and progress for the next host. Tokens are compared in
constant time like keys (`server.rs:333`); they are never logged.

**E. Motion validation and anti-desync (step 6).**
Now: any finite pose with a newer sequence is accepted (`server.rs:258-264`).
Target: the server stamps each accepted sample with server receive time and a
server tick, rejects impossible moves (speed above a vehicle-aware ceiling
over the elapsed server time, height out of the map's range, heading jumps
are allowed), and keeps per-player "last good" state. It never sends
corrections to the owner per frame (that would fight the title); a rejected
stream for more than N seconds flags the player as desynced, which the
server turns into a world reset for that player only (new per-player epoch).
Clients add `LOADED <epoch>`: the server relays motion between two players
only when both have reported the same loaded epoch, replacing today's implicit
check (`server.rs:258`, `game.rs:68-74`).

**F. Interest management and replica lifecycle (step 7).**
Now: each client decides whom to show (`guests.rs:21`, `:90`, `:113-117`) and
when to spawn/retire (`game/actors.rs:120-170`).
Target: the server computes, per recipient, the set of visible players
(radius, show-host policy, same epoch, assigned character known) and sends
`STATE` with only those, each with a server-issued replica id that changes
when a replica must be recreated (character change, teleport). The client
spawns, moves and retires exactly what it is told; it keeps only
`guest_is_alive` (engine fact) and retries on engine refusal.
Latency: unchanged; the server already has every pose and answers on the
same `SYNC`.

**G. Protocol versioning.**
Integer versions. `"4"` = today; `"5"` = step 1 (`OBSERVE`, server-owned cast;
`STATE` unchanged). Each later step that changes `STATE` or the handshake takes
the next number. The server accepts a contiguous range `[min, max]`; the
client sends exactly one version and never falls back silently (otherwise a
substitute server could stay on the old, client-decided protocol forever).
From version 6, `ERROR version` gains `<min>-<max>` after the code; clients
read only the first word as the code (today `Error::from_code` takes the
whole rest, `lib.rs` `Connection::join`), so that change needs the new client
first. Inspection keeps version 4 until it changes shape. (Done otherwise:
after the cleanup, inspection sends `INSPECT 5` like every other request.)

### 2.3 What stays reproducible, what becomes hard

Honest assessment:

- **Reproducible by a skilled person regardless:** the wire format (the
  published client defines it), the handshake, seats, keys, relaying, the
  epoch/reset mechanism, and any rule visible from behaviour. The step 1 cast
  rule is about 40 lines and can be inferred by watching two sessions. Server
  authority raises the cost of a substitute; it is not protection. A GPL client
  can also be modified to decide things itself again.
- **Genuinely harder to rebuild:** knowledge that is not in the client and not
  cheaply observable: the mission table (mission id → allowed next missions,
  forced cast, area), checkpoint ordering, safe resync positions per mission,
  vehicle-aware speed limits and other thresholds tuned on real sessions,
  desync detection and recovery policy, interest rules, and the host
  grace/migration policy. Each needs many hours of play under the emulator to
  collect. That data, kept server-side, is the real moat.
- **Cannot move:** anything that reads or writes title memory (offsets,
  model ids, the ped factory). Those stay in the GPL client and show *what* is
  observed.

## 3. Migration plan

Every step keeps co-op working with the switch off. A step is "proven" after
the tests below pass and at least one two-PC session played with the switch
on. The cleanup step after it deletes the client path the switch replaced;
the switch then goes away (on by default, then removed).

| Step | Change | Switch | Client code that is dead once proven (deleted in the cleanup step) |
|---|---|---|---|
| **1 (staged)** | Server decides the Story cast from `OBSERVE` + motion (`server/cast.rs`). Protocol 5. | `DARNER_COOP_SERVER_AUTHORITY=1` on the host's client (`asked_for!`, off by default) | — |
| **2 cleanup** | Client always speaks 5 for Story; server keeps 4 for one release, then drops it. | removed | `crates/darner-hle/src/coop_avatar.rs:21` (`CONTROL_SETTLE`), `:37-38` + `:44-45` (`actor`, `seen` fields), `:49-73` (`TitleSample::cast`), `:150-159` (legacy publish branch); staged `coop_avatar.rs` shortcut comment above `cast`. `crates/darner-session/src/game.rs:52` (`Exchange::story`), `:87-103` (`update_story`), `:138-140` (publish in `exchange`). `crates/darner-session/src/lib.rs:285-296` (`publish_story`) — the real client never publishes a checkpoint. `Connection::join` v4 path and the switch read in staged `coop.rs`. Server side (private, may stay): `server.rs:267-285` legacy `STORY`. |
| **3** | `PROGRESS` observation; server owns checkpoint ordering, mission table, world-reset rule. Protocol 6. | `DARNER_COOP_SERVER_PROGRESS=1` | After cleanup: `story.rs:75-78` `changes_world` leaves the public crate (server only); `StoryState::parse/write` lose the cast-from-client path; `STORY` frame removed from the client. |
| **4** | `STATE` carries each player's assigned character; client stops mapping cast → character. Protocol 7. | `DARNER_COOP_SERVER_CHARACTERS=1` | `story.rs:8-26` (`StoryCast` and `StoryCast::character`) leave the public crate; `game/actors.rs:145-153` mapping replaced by `player.character`; `coop.rs:172` status reads the player's character; `bin/darner-server.rs:90-111` moves with the server. |
| **5** | Session tokens, `RESUME`, host grace, server-decided host seat. Protocol 8. | `DARNER_COOP_RESUME=1` | `coop.rs:138-180`: on connection loss the client stops failing out and resumes with its token (new code, nothing large deleted). |
| **6** | Motion validation, server time stamps, `LOADED <epoch>` gate. Protocol 9. | `DARNER_COOP_SERVER_VALIDATE=1` | `game.rs:68-74` epoch gate on the client becomes advisory only. |
| **7** | Server interest management and replica ids. Protocol 10. | `DARNER_COOP_SERVER_INTEREST=1` | `coop_avatar/guests.rs:21` (`REPLICA_RADIUS`), `:106-117` (`guest_shows_host`, `nearby`), `:90`; `game/actors.rs:82-88` (`apply_visible` predicate), `:89-130` (client-side ordering/visibility); `DARNER_COOP_SHOW_HOST` becomes a server lobby option. |
| **8** | Crate split (2.1). Can be done any time after step 2; doing it right after step 2 means steps 3-7 land straight in the private crate. | — | `crates/darner-session/src/server.rs`, `src/server/`, `src/bin/darner-server.rs`, `src/inspect.rs:20-37`, `tests/story_tcp.rs` leave this repo. |

Only one authority switch should be live at a time; each cleanup removes its
switch before the next step starts, so the matrix of old/new paths stays at
two.

## 4. Step 1 as staged

Files (full copies under this folder, same repo-relative paths; unified diff
in `server-authority.diff`):

- `crates/darner-session/src/control.rs` (new): `Control { sequence, character }`,
  wire `OBSERVE <seq> <jason|lucia|->`, round-trip tests.
- `crates/darner-session/src/server/cast.rs` (new): `CastTracker` — the rule
  from `coop_avatar.rs:49-73`, moved; five unit tests with synthetic
  `Instant`s, plus a `#[cfg(test)] rewind`.
- `crates/darner-session/src/server.rs`: accepts `JOIN 5`; `Member::authority`;
  `OBSERVE` (host only, Story only, protocol 5 only); the host's accepted
  `SYNC` feeds the tracker and `Lobby::assign_cast` publishes with the same
  world reset as a `STORY`; tracker reset on host join/leave; a protocol 5
  host's `STORY` keeps the server's cast (checkpoint still accepted).
- `crates/darner-session/src/lib.rs`: `AUTHORITY_VERSION = "5"`,
  `Connection::join_with(…, server_authority)`, `server_authority()`,
  `observe_control()`; `join` unchanged (v4).
- `crates/darner-session/src/game.rs`: `GameLink::server_authority()`,
  `update_control()`; the worker sends `OBSERVE` only when it changed, before
  the `SYNC` it belongs to; `Worker::attach_with`.
- `crates/darner-hle/src/coop_avatar.rs`: `TitleSample::control()` reports the
  protagonist and an avatar-change counter; with the switch the legacy
  `cast()` path is skipped.
- `crates/darner-gpu/src/host/menu/coop.rs`: reads
  `DARNER_COOP_SERVER_AUTHORITY` with `asked_for!`, joins with protocol 5, and
  says "SERVER DOES NOT SUPPORT DARNER_COOP_SERVER_AUTHORITY" on a version
  refusal.
- Tests: `server/story_tests.rs` (+2), `tests/story_tcp.rs` (+1, real CLI,
  sleeps 3.2 s once), `control.rs` (+2), `server/cast.rs` (+5).
- `docs/multiplayer.md`: one paragraph on the switch.

Compatibility matrix: v4 host + any guest = today's behaviour. v5 host + v4 or
v5 guest = server decides. v5 client + old server = clear refusal. Guests
never need the switch.

Known behaviour differences from the client rule it replaces:
- The anchor is the first pose the server receives after the report, not the
  pose at the instant the title saw the new avatar (at most one exchange,
  about 50 ms plus half an RTT, later). With the 1 m threshold this is not
  visible in play.
- The settle clock starts at server receipt of `OBSERVE`, so a stalled host
  connection shifts it by the stall. Same wall-clock basis as before.
- The first `SYNC` after a world reset still carries the old epoch and is
  dropped as today, so the tracker misses one sample.

## 5. Test plan

Automated (to run when cargo is free; not run for this staging):

    cargo test -p darner-session
    cargo test -p darner-gpu coop
    cargo clippy -p darner-session -p darner-hle -p darner-gpu --all-targets -- -D warnings

- Existing, must stay green unchanged: `server/story_tests.rs`
  (`host_switches_the_guest_from_jason_to_lucia…`, `free_roam_round_trips…`),
  `tests/story_tcp.rs` (all five: inspection, capacity, cast/missions/
  reconnect, free roam, v3 rejection), `game/actors.rs` tests and
  `removal_tests.rs`, `darner-gpu` `coop/tests.rs` (`INSPECT 4 -`). These prove
  protocol 4 is untouched.
- New for step 1: `control.rs` round trip and rejection;
  `server/cast.rs` settle, both-protagonists, re-anchor on new avatar, no
  decision without protagonist or pose, repeated report keeps the clock;
  `story_tests.rs` `the_server_decides_the_cast_for_a_protocol_5_host`
  (OBSERVE rights, decision, world reset, STORY cannot override, new host
  starts over) and `a_protocol_4_host_cannot_report_control…` (v4 OBSERVE
  refused, `JOIN 6` refused, free roam has no cast); `story_tcp.rs`
  `server_assigns_the_story_cast_from_a_protocol_5_host_report` (real binary,
  mixed v4 guest).
- Parity check worth adding before cleanup step 2: record `(time, character,
  pose)` from a real host session (debug log of `publish_local_avatar`), and a
  test that replays it through `CastTracker` and asserts the same cast
  sequence the legacy log printed (`updated Story Co-op character
  assignment`). The trace is numbers only, no game data, but keep it outside
  the repository per the asset policy.
- Manual, two PCs (when the user chooses, not while building): server built
  from the staged tree; host with `DARNER_COOP_SERVER_AUTHORITY=1`, guest
  without; play Jason, switch to Lucia, walk; `darner-server inspect` must show
  `host · Lucia`, then `guest · Jason` after switching back, exactly as
  without the switch. Then the old server with the switched client: expect the
  version message in the co-op window.
- Each later step: a unit test of the server rule with injected time, a
  `story_tcp` test over the real binary, and the matrix (old client/new
  server, new client/old server) as in step 1.

## 6. Risks

- Not compiled. Likely spots: the let-chain and borrow in the `SYNC` arm of
  `server.rs`, the `else if` let-chain in `coop_avatar.rs`, and field
  shorthand in `tracing` macros in `coop.rs`.
- The `story_tcp` test sleeps 3.2 s (settle time is a constant, not an
  option, to keep `ServerOptions` unchanged).
- With the switch on and an old server, the host cannot join until the server
  is updated (by design, no silent fallback).
- Until step 8 the server logic still ships in the public crate; publishing
  the client before step 8 publishes the server too.
- Server authority does not stop a determined person from building a
  compatible server; it moves the work to the game-knowledge tables of steps
  3, 6 and 7.

## Progress on the branch

The branch `coop-server-authority` did the steps in a different order from
the table in section 3: the crate split (table step 8) came second, so that
every later rule was written straight into the server crate. Until the
cleanup below, every new rule was behind the one switch
`DARNER_COOP_SERVER_AUTHORITY=1` on the client, and protocol 4 clients kept
working against the same server.

Protocol 5 is the authority protocol of this branch. It has never been
released, so each step below extends it instead of taking a new number; it
freezes when the first build with it is released, and later changes then take
6, 7 and so on as section 2.2 G describes. Build the server and both clients
from the same commit of this branch.

| Order | Step | State |
|---|---|---|
| 1 | Server decides the Story cast (`OBSERVE`, `cast.rs`). | compiled, tested |
| 2 | Crate split: `crates/darner-session-server` holds the server, its rules, `darner-server` and the TCP tests; `darner-session` keeps the protocol, `Connection` and the client. `cargo tree -i darner-session-server` lists nothing but itself. | compiled, tested |
| 3 | Story progress: the host reports `PROGRESS <mission> <checkpoint>`; the server orders checkpoints (later = advance, earlier = reload and world reset), allows mission changes along a server-only mission table (`darner-server serve --missions <file>`, format in `progress.rs`; no table is shipped) and applies the cast a mission forces. **Title side missing:** nothing reads the checkpoint id from the title yet, so `GameLink::update_progress` has no caller, and the lobby's checkpoint stays empty until that integration exists. | compiled, tested (server and TCP) |
| 4 | Session tokens and resume: `JOINED <id> <token>` (128 bits, `token.rs`), `RESUME 5 <token>`; a seat and a host's story outlive a dropped connection for 20 s (`GRACE`); the token is replaced on each resume; a resume takes over a half-open old connection. The client (`coop.rs`) retries for 15 s before showing "connection lost". Not done: the server choosing the host seat and handing it to a guest with the host key. | compiled, tested (server and TCP); client path needs the two-PC test |
| 5 | Motion checks and the `LOADED <epoch>` gate (`validate.rs`): a member's motion counts only after it reported the current world loaded, and only if it is plausible (speed, height) against the server's receive time; failing samples for 2 s are taken as a teleport. The limits are generous placeholders, not measured values. | compiled, tested (server) |
| 6 | The server chooses whom each client sees: a member gets other players' motion only within 96 m of its own last pose and only after `LOADED`; others are listed without motion. The client (`guests.rs`, `Actors::apply`) shows every pose it is sent. Not done: server-issued replica ids (2.2 F). | compiled, tested (server); client path needs the two-PC test |
| 7 | Cleanup (below): protocol 4 and the switch are gone from client and server. | compiled, tested; needs the two-PC test |

Steps 3 to 6 are one commit: they share the server's per-seat record
(`Seat` in the server's `lib.rs`), so their intermediate states would not
have built on their own. Each has its own tests.

Not started from section 3: step 4 of the table (the server assigns each
player's character in `STATE`, so `StoryCast::character` can leave the
client), and the parity replay of a recorded host session through
`CastTracker`.

## Cleanup: done before the two-PC test

The plan was to delete the client-decided path only after a two-PC session
had proven the server's. The cleanup was brought forward (branch
`coop-cleanup`) so that the client can be published: the client no longer
contains the decisions that moved to the server, and protocol 5 is the
only protocol at both ends. Nothing old remains to fall back to, so the
two-PC test below now tests the only path there is.

Deleted from the client (public):

| Step | What went |
|---|---|
| 1 Cast | `crates/darner-hle/src/coop_avatar.rs`: `CONTROL_SETTLE`, the `actor` and `seen` fields of `TitleSample`, `TitleSample::cast` (the cast rule), and the branch in `publish_local_avatar` that published the cast. The Story host now always reports `Control`. `crates/darner-session/src/game.rs`: `Exchange::story`, `GameLink::update_story` and the `STORY` publication in `Worker::exchange`. |
| 3 Progress | `crates/darner-session/src/lib.rs`: `Connection::publish_story`; the client never sends `STORY`. `StoryState::write` moved to the server (`write_story` in its `lib.rs`); `StoryState::parse` stays, because the client reads `STATE`. |
| 1+3 Handshake | `Connection::join` always speaks protocol 5 (`VERSION` is now `"5"`, `AUTHORITY_VERSION` is gone), and `join_with`, `server_authority()` and the `server_authority` flags in `Connection`, `GameLink` and `Worker` (`attach_with`) are gone. `crates/darner-gpu/src/host/menu/coop.rs` no longer reads `DARNER_COOP_SERVER_AUTHORITY`, and its "SERVER DOES NOT SUPPORT …" message is gone; a version refusal reads "SERVER USES A DIFFERENT MULTIPLAYER VERSION". `INSPECT` sends version 5. |
| 4 Resume | Every connection has a token, so `can_resume` is gone and the client always tries to take its seat back. The client treats the token as an opaque word (`check_token`); the 32-hex-digit format check moved to the server (`token::validate`). The client's comment no longer states the server's grace time. |
| 5 Loaded | `LOADED` is always reported. The epoch test in `GameLink::update_avatar` stays: it costs nothing and keeps a stale frame from the title. |
| 6 Interest | `crates/darner-hle/src/coop_avatar/guests.rs`: `REPLICA_RADIUS` and `nearby`; `crates/darner-session/src/game/actors.rs`: `apply_visible` folded into `apply`, which shows exactly the players sent with a pose. `DARNER_COOP_SHOW_HOST` stays a local display choice. |

Deleted from the server (still in this workspace): the `JOIN 4` path, the
protocol 4 `STORY` arm, the per-seat and per-member `authority` flags, and
the immediate seat release for protocol 4 members (every seat now has the
grace time). `JOIN 4`, `RESUME 4` and `INSPECT 4` are answered
`ERROR version`. Every client is built from this branch, so nothing needs
protocol 4. The tests that drove the server with `STORY` now reach the same
states through `PROGRESS` and a mission table that forces a cast.

What the two-PC test must still show (section 5, without the switch): the
host plays Jason, switches to Lucia and walks, and `darner-server inspect`
shows `host · Lucia`, then `guest · Jason` after switching back; drop a
connection on purpose and see the seat resume; walk the guest away past
96 m and back and see its replica retire and return.

## How hard a substitute server is after this branch

Honestly: harder, not impossible, and not much harder yet.

- The client still defines the whole wire format. It no longer contains
  protocol 4 or any of the decisions, so a substitute can no longer simply
  relay; it has to rebuild them: the cast rule (about 40 lines, inferable by
  watching two sessions), checkpoint ordering, the seat grace and tokens,
  the loaded gate, plausible motion and the interest radius. Each is a few
  dozen lines once someone knows it is needed, and the published client's
  behaviour shows that it is. Altogether a careful afternoon to a few days
  for a skilled person.
- The client still maps the cast to each role's character
  (`StoryCast::character`), so the four cast names and what each means are
  in it. Moving that needs `STATE` to carry each player's character (2.2 B).
- What is genuinely hard to rebuild is data the client never contains: a
  real mission table (which mission follows which, which cast each needs),
  measured speed limits for vehicles and aircraft, the map's height range,
  and tuned desync recovery. None of it exists yet; the server has the
  places for it (`progress.rs`, `validate.rs`) and generous placeholders.
  Collecting it takes many hours of play under the emulator, and that, kept
  in the private server repository, is the real cost to a copier.
- Before the client is published, the server crate has to leave this
  repository (2.1), and this document with it, or be cut down to the
  protocol: sections 1 to 4 and the tables above name the server's rules
  and its placeholder thresholds.
- The GPL client can always be modified to decide things itself again and
  talk to a server that only relays. Server authority stops that only for
  lobbies on the official server, where the server's decisions win.
- Nothing here is encrypted or authenticated beyond the keys and tokens;
  the transport is plain TCP (see docs/multiplayer.md).
