# B-e Motion and fight checks: behaviour specification

Package B-e of phase B (the clean-room rewrite). This page is what the writer works from,
together with the tree as the remover left it. Every item it names was removed; each stub says
`todo!("B-e §<section> <item>")`, and the section numbers below match.

## 0. Overview

### 0.1 Files

| File | What goes |
|---|---|
| `crates/romevi-server/src/validate.rs` | Everything after the licence header: module doc, the six limits, `MotionCheck` and its three methods, `sanitize`, the two distance helpers, the whole test module |
| `crates/romevi-server/src/fights.rs` | The **Health** bullet of the module doc; `REGEN_PER_SECOND`; `Standing` and its whole `impl` (eight methods); the private `distance`; in the test module, the helpers `pose` and `health` and the test of health rising |
| `crates/romevi-server/src/driving.rs` | `Shared::in_world` |

### 0.2 Items removed

| § | Item |
|---|---|
| 1.1 | `validate.rs` module documentation |
| 1.2 | the motion limits: `MAX_SPEED`, `HEIGHT`, `MIN_INTERVAL`, `MAX_INTERVAL`, `RIDE_SLACK`, `AIM_REACH` |
| 1.3 | `struct MotionCheck` |
| 1.4 | `MotionCheck::accept` |
| 1.5 | `MotionCheck::authorize_teleport` |
| 1.6 | `MotionCheck::restart` |
| 1.7 | `fn sanitize` |
| 1.8 | the distance helpers of `validate.rs` (`between`, `distance`) |
| 1.9 | the tests of `validate.rs` |
| 2.1 | `fights.rs` module doc, the **Health** bullet |
| 2.2 | `REGEN_PER_SECOND` |
| 2.3 | `struct Standing` |
| 2.4 | `Standing::observe` |
| 2.5 | `Standing::apply` |
| 2.6 | `Standing::dead` |
| 2.7 | `Standing::health` |
| 2.8 | `Standing::harm` |
| 2.9 | `Standing::set` |
| 2.10 | `Standing::shoot` |
| 2.11 | `Standing::respawn` |
| 2.12 | `fights.rs` private `distance` |
| 2.13 | `fights.rs` tests: helper `pose`, helper `health`, the test of health rising |
| 3 | `Shared::in_world` (`driving.rs`) |

### 0.3 Names and signatures that must stay (interfaces)

These are called from code that stays. Keep the names, visibility, parameters and return types
exactly.

| Item | Signature (in words) | Called from |
|---|---|---|
| `validate::HEIGHT` | `pub(crate)` constant, an inclusive range of `f32` (`std::ops::RangeInclusive<f32>`) | `resources/entry.rs` (`crate::validate::HEIGHT.contains(&z)`) |
| `validate::MotionCheck` | `pub(crate)` struct, implements `Default` (and `Debug`) | `lib.rs` (`use validate::MotionCheck;`, a field of `Seat`, `MotionCheck::default()`) |
| `MotionCheck::accept` | `pub(crate) fn accept(&mut self, pose: Option<Transform>, now: Instant) -> bool` | `lib.rs` (each `SYNC`) |
| `MotionCheck::authorize_teleport` | `pub(crate) fn authorize_teleport(&mut self, pose: Transform, now: Instant) -> bool` | `resources.rs` (spawn, teleport) |
| `MotionCheck::restart` | `pub(crate) fn restart(&mut self)` | `lib.rs` (a seat taken back), `resources.rs` (despawn) |
| `validate::sanitize` | `pub(crate) fn sanitize(pose: Transform) -> Transform` | `lib.rs` (each `SYNC` sample) |
| `fights::REGEN_PER_SECOND` | `pub(crate)` constant, `f32` | the module doc of `fights.rs` links to it by name |
| `fights::Standing` | `pub(crate)` struct, `Clone`, `Debug`, `Default`, with a field `pub(crate) history: History` | `lib.rs` (`Seat::standing`, `Standing::default()`), `Fighter::player`, `blasts/orders.rs`, tests (`standing.history.push`) |
| `Standing::observe` | `pub(crate) fn observe(&mut self, pose: Transform, now: Instant, at: u32) -> Option<Death>` | `lib.rs` |
| `Standing::apply` | `pub(crate) fn apply(&self, pose: Transform) -> Transform` | `lib.rs`, tests |
| `Standing::dead` | `pub(crate) fn dead(&self) -> bool` | `Fighter::player`, `blasts/orders.rs`, `props.rs`, `resources.rs`, tests |
| `Standing::health` | `pub(crate) fn health(&self) -> (f32, f32)` | `referee.rs`, `blasts/orders.rs`, `resources.rs`, tests |
| `Standing::harm` | `pub(crate) fn harm(&mut self, amount: f32, attacker: Option<PlayerId>, weapon: u32, now: Instant) -> (f32, bool)` | `referee.rs`, `blasts/orders.rs`, tests |
| `Standing::set` | `pub(crate) fn set(&mut self, health: f32, now: Instant) -> Option<(f32, bool)>` | `referee.rs` (`set_player_health`) |
| `Standing::shoot` | `pub(crate) fn shoot(&mut self, now: Instant) -> bool` | `referee.rs`, tests |
| `Standing::respawn` | `pub(crate) fn respawn(&mut self)` | `resources.rs` (a spawn) |
| `fights::distance` (private) | `fn distance(a: [f32; 3], b: [f32; 3]) -> f32` | `judge` |
| `Shared::in_world` | `pub(crate) fn in_world(&self, lobby: &Lobby, id: PlayerId) -> bool` | `driving.rs`, `referee.rs` |
| test helper `pose` in `fights.rs` tests | `fn pose(health: u16, flags: u16) -> Transform` | the owner's test `a_death_the_server_declared_holds_until_the_respawn` |

The other names (`MAX_SPEED`, `MIN_INTERVAL`, `MAX_INTERVAL`, `RIDE_SLACK`, `AIM_REACH`, the
distance helpers, the private fields of `MotionCheck` and `Standing`) are the writer's to
choose. `docs/design/SERVER-AUTHORITY.md` mentions `MAX_SPEED` by name; keeping that name
keeps the doc right.

### 0.4 What the writer must know about the surrounding code

- **Types** (`romevi-session`, `src/motion.rs`): `Transform` is a player's pose: a position
  `[f32; 3]` in metres (index 2 is the height), a heading, an `Action` (velocity, gait, `flags:
  u16`; flag constants in `romevi_session::action`, among them `DEAD` and `IN_VEHICLE`;
  `Action::has(flag)`), an optional `Ride` (the vehicle: `model`, `seat`, `position: [f32; 3]`,
  `rotation`, `velocity`) and an optional `Combat` (`weapon: u32`, `health: u16`, `max_health:
  u16`, `aim: Option<[f32; 3]>`). `Transform` is `Copy`. Its builders `with_ride`,
  `with_combat`, `with_action` return `Result` and refuse ill-formed parts (non-finite numbers,
  a ride without a model, a seat out of range). Readers: `position()`, `ride()`, `combat()`,
  `action()`.
- **The `SYNC` path** (`lib.rs`, `Shared::answer_sync`): for each sync a
  member's game sends, the server (holding the lobby lock) first passes the sample's pose
  through `sanitize`, then accepts the sample only when it is newer than the stored one, is for
  the current world epoch, the member's game is in the world, **and** `MotionCheck::accept`
  says yes. An accepted sample is stored as the player's motion (a sample without a pose too:
  then others are sent the player without a pose) and its pose, if any, goes to
  `Standing::observe` with the server's millisecond clock (`self.clock()`) as `at`. A refused
  sample is not stored and nothing is sent back: the player's own game is never corrected.
  Others are shown each player's stored pose through `Standing::apply`.
- **Spawns and teleports** (`resources.rs`, `fn apply`, the world actions): a
  resource spawning a player calls `authorize_teleport(spawn place, now)`; when that refuses,
  the player is not spawned and the server logs the warning `"{name} · #{player} was not
  spawned: the movement check refused the place"` (that log line is the owner's and stays in
  `resources.rs`); when it accepts, the seat is marked spawned and `Standing::respawn` runs. A
  resource teleport (`player:SetPosition`) calls `authorize_teleport(place, now)` and is
  dropped when refused. A despawn calls `restart`; so does a seat taken back with a new
  connection (`lib.rs`, resume).
- **Fights** (`referee.rs`, `blasts/orders.rs`): the referee turns a judged hit into an amount
  in the game's units (points of 100 × the victim's maximum, from `Standing::health`) and calls
  `harm`; at a kill it orders the death. `set_player_health` calls `set` and refuses with
  "dead (player:Spawn brings them back), or not a number" when `set` returns nothing. A shot is
  refused with `ERROR rate` when `shoot` returns false. A death that `observe` returns goes to
  `Shared::reported_death`, which tells the other games and the resources (`Player.OnDied`).
- **Constants that stay in `fights.rs`** and that `Standing` uses: `SET_GRACE` (2 s),
  `KILL_CREDIT` (10 s), `MAX_SHOTS_PER_SECOND` (30), `DEFAULT_MAX_HEALTH` (200.0, private).
  `History` (positions by server time, `push(at, position)`, `at(time)`) and `Death`
  (`killer: Option<PlayerId>`, `weapon: u32`, `bone: u32`) stay as they are.
- **Owner's documentation** that states this behaviour: `docs/HOSTING.md` (the fight table:
  `player:SetHealth` "at once and past the regeneration limit … A dead player is refused";
  `Player.OnDied`: "`killer` is `nil` when the player's own world killed them (a fall,
  drowning), or else the last player (or ped) who hit them in the 10 seconds before") and
  `docs/design/SERVER-AUTHORITY.md` (sections 1, 3 and 3.2).
- Other packages rewrite neighbours at the same time: B-a the `Transform` type, B-b `lib.rs`,
  B-f `resources/entry.rs`. Their signatures stay, so nothing here depends on their bodies.

---

## 1. `validate.rs`: the motion check

### 1.1 Module documentation

Write a new module doc in your own words. It should say: the server checks each member's own
motion against the last pose it accepted from that member, measured by the server's receive
time; a sample moving faster than the speed limit or at a height outside the map's range is
not stored; the member's own game is never corrected (it runs its own character); only a spawn
or teleport the server authorised moves a player far; and the server drops from a pose a
vehicle or aim point it does not believe (§1.7). It should also say the limits are generous
placeholders, not values measured in play, to be tuned later on the server alone. (Who is
sent whose state is `views.rs`'s business, not this module's.)

### 1.2 The limits

| Limit | Value | Unit | Meaning | Visibility |
|---|---|---|---|---|
| Speed limit (`MAX_SPEED` suggested) | 150.0 | metres per second | The most a pose may move per second of receive time; above any vehicle's speed between two samples | writer's choice |
| `HEIGHT` | −1000.0 to 10 000.0, both ends included | metres (position index 2) | The heights a pose may have | `pub(crate)`, name and type fixed (§0.3) |
| Shortest measured gap | 50 | milliseconds | A gap between two receive times shorter than this counts as this long (samples come about every 50 ms; a burst after a stall must not look like a jump) | private |
| Longest measured gap | 3 | seconds | A gap longer than this counts as this long, so a silent member cannot save up travel time | private |
| Ride slack (`RIDE_SLACK` suggested) | 15.0 | metres | The farthest a reported vehicle's position may be from its rider (in a long vehicle the seat is metres from its middle) | writer's choice |
| Aim reach (`AIM_REACH` suggested) | 500.0 | metres | The farthest a reported aim point may be from the player | writer's choice |

`HEIGHT` must be a constant usable as `crate::validate::HEIGHT.contains(&z)`.

### 1.3 `MotionCheck`

One per seat (`Seat::motion`). It remembers the **baseline**: the last pose it accepted or that
the server authorised, with the server time (`Instant`) it was taken at; or no baseline. A
new `MotionCheck` (`Default`) has none. It must implement `Default` and `Debug`. The writer
chooses its fields. A count of refused samples for diagnostics is optional: nothing outside
reads one.

No locking of its own: the caller holds the lobby lock whenever it calls any method.

### 1.4 `accept(pose, now) -> bool`

Decides whether a member's sample is stored. `now` is the server's receive time of the sample.

| Case | Returns | Baseline afterwards |
|---|---|---|
| `pose` is `None` (the game reports no character: loading or gone) | `true` | unchanged: the old baseline still holds (a client cannot erase it by reporting nothing) |
| the pose's height is outside `HEIGHT` | `false` | unchanged |
| no baseline (new check, or after `restart`) | `true` | this pose, at `now` |
| the straight-line (3-D) distance from the baseline pose is **at most** 150 m/s × the measured gap | `true` | this pose, at `now` |
| farther than that | `false` | unchanged |

The **measured gap** is `now` minus the baseline's time (zero if `now` is earlier), then raised
to at least 50 ms and lowered to at most 3 s. So within one burst a pose may move 7.5 m from the
baseline; after any silence, at most 450 m.

Consequences the tests and callers rely on:

- A refused jump is **never** resynchronised: the baseline does not follow refused samples, and
  waiting does not help, because the allowance stops growing at 3 s (450 m). The game keeps
  being refused until it comes back within reach of the baseline, or the server authorises a
  new place (§1.5) or restarts the check (§1.6).
- The next sample after a refusal is measured from the last **accepted** pose, not from the
  refused one.
- The height check comes first and applies even without a baseline; a pose refused for its
  height never becomes the baseline.

### 1.5 `authorize_teleport(pose, now) -> bool`

The server itself chose a place for the player (a spawn or a resource's teleport).

- If the place's height is outside `HEIGHT`: returns `false` and changes nothing (the callers
  then do not spawn or do not teleport).
- Otherwise: the baseline becomes exactly this place at `now`, and it returns `true`.

It authorises only that place: the next client sample is checked against it like any other
(§1.4), so a client cannot use the moment of a teleport to land somewhere else. A refusal
here is not counted as a refused sample.

### 1.6 `restart()`

Forgets the baseline, so the next pose with a valid height is accepted wherever it is. Called
only on a server decision: a despawn, or a seat taken back by a new connection. Never because a
client reported no pose (§1.4).

### 1.7 `sanitize(pose) -> Transform`

Drops from a pose the parts the server does not believe, keeping the rest exactly.

| Part | Kept when | Otherwise |
|---|---|---|
| position, heading, action, model | always | — |
| ride (the vehicle) | its position is within 15.0 m (3-D distance, inclusive) of the player's position | the pose has no ride (on foot) |
| combat (weapon, health, maximum) | always, when present | — |
| combat's aim point | within 500.0 m (3-D, inclusive) of the player's position | the aim point is `None`; the rest of combat stays |

A pose without a ride or combat is returned unchanged. The parts were checked well formed
when the sample was parsed, so rebuilding the pose cannot fail; should a builder refuse anyway,
return the input pose unchanged. Pure function: no state, no logging.

### 1.8 Distance helpers

`validate.rs` needs the straight-line distance between two points and between two poses'
positions. Write them as you like (or use one helper); nothing outside the module calls them.

### 1.9 Tests that prove §1

Existing owner tests that stay and must pass unchanged:

- `lobby_tests.rs :: members_get_checked_motion_and_only_nearby_players` (a jump of 5000 m
  through the full `SYNC` path is not stored).
- `lobby_tests.rs :: the_server_keeps_health_and_shows_its_own`.
- `resources/players/tests.rs :: players_are_spawned_moved_armed_and_heard_spawning`
  (spawns and teleports through `authorize_teleport`).
- Where package B-f leaves them in place (otherwise B-f's rewrites of them):
  `resources/tests.rs :: a_resource_spawns_players_and_the_server_shows_them_once_their_game_confirms`,
  `datagrams/tests.rs :: a_seat_takes_one_newer_sync_at_a_time_and_only_motion`,
  `resources/entry.rs :: places_off_the_map_are_not_spawns` (uses `HEIGHT`).

Tests the writer adds in `validate.rs` (choose your own names and numbers; the ones below are
examples):

1. **Plausible movement passes, a jump is refused.** From a first pose, a pose 20 m on after
   1 s and another 120 m on after a further second are accepted; a pose 600 m on one second
   later is refused; a pose 10 m from the last accepted one, at the same time as the refused
   sample, is accepted (measured from the accepted pose, not the refused one).
2. **Heights off the map are never stored.** With no baseline, a pose at height −2000 and one
   at 15 000 are refused even seconds apart; a later pose at height 50 is accepted.
3. **A refused jump is never resynchronised.** After an accepted origin, a pose 3000 m away is
   refused at once and again 2.5 s and 10 s later.
4. **A sample without a pose keeps the baseline.** After an accepted origin, `None` is accepted
   (`true`); a pose 3000 m away 50 ms later is still refused.
5. **Silence earns at most the longest gap.** After `authorize_teleport` at the origin, `None`
   20 s later, then a pose 1000 m away 40 s after the start: refused (the allowance is 450 m).
   And a pose 400 m away after 10 s of silence: accepted.
6. **An authorised place becomes the baseline.** After an accepted origin,
   `authorize_teleport` to a place 4000 m away returns `true`; a pose 2 m from that place 50 ms
   later is accepted; no sample was refused.
7. **An authorised place authorises nothing else.** After `authorize_teleport` to a place, a
   pose 8000 m from it 50 ms later is refused.
8. **Bursts keep a fair allowance.** After an accepted origin, a pose 6 m away with the same
   receive time is accepted (the 50 ms floor allows 7.5 m), and one 8 m away with the same
   receive time is refused; after a 1 s gap, a pose 140 m on is accepted.
9. **`authorize_teleport` refuses a place off the map** (height 20 000) and leaves the old
   baseline in force (a pose near the old baseline is still accepted).
10. **`restart` forgets the baseline**: after an accepted origin and `restart`, a pose 5000 m
    away is accepted.
11. **`sanitize` keeps what it believes and drops the rest.** A pose with a ride 4 m away and an
    aim point 60 m away comes back equal to itself. The same pose with the ride 16 m away and
    the aim point 501 m away comes back with the same position, no ride, and the same combat
    except the aim point, which is `None`. A ride exactly 15 m away and an aim point exactly
    500 m away are kept.

---

## 2. `fights.rs`: a player's standing (health and fight state)

`Standing` is one player's health and fight state as the server keeps it. The server's word
on health overrides the game's: a game may report its player hurt at once, but healed only
slowly, except after a respawn the server ordered.

**Units.** Health is in the game's units (its `Combat::health`, a `u16`, with its own maximum,
commonly 200). The server keeps it as `f32`.

### 2.1 Module doc, the **Health** bullet

Rewrite the first bullet of the module doc in your own words, keeping the links that resolve:
the server keeps every player's health; a game may report less (its own world hurt the player,
for example a fall or drowning) but more only at the rate of [`REGEN_PER_SECOND`], or all of it
after a respawn; others are shown the server's value; a resource sets it with `SetPlayerHealth`
([`Standing::set`]), ordered to the games like damage. The other bullets of the module doc
stay as they are.

### 2.2 `REGEN_PER_SECOND`

`pub(crate)` constant, `f32`, value **5.0**: the most health may rise per second of server time
without a respawn, in the game's units.

### 2.3 `Standing` (struct)

`pub(crate)`, deriving `Clone`, `Debug` and `Default`. It must have the field
`pub(crate) history: History` (read by `Fighter::player`, `blasts/orders.rs` and the owner's
tests). The other fields are private and the writer's choice. What it must be able to hold:

| State | Starts as |
|---|---|
| the kept health | unknown |
| the player's maximum health | unknown (then `DEFAULT_MAX_HEALTH`, 200.0, is assumed) |
| dead or alive | alive |
| whether the **server** declared the death | no |
| when the last report with a combat state was observed | never |
| `history`: positions by server time | empty |
| the last attacker who hurt the player: player id, weapon, when | none |
| the current one-second window of shots: when it started, how many | none |
| when a resource last set the health | never |

### 2.4 `observe(pose, now, at) -> Option<Death>`

Takes the player's own game's report of its player. `now` is the server's `Instant`; `at` is
the server's millisecond clock (`u32`, wraps).

Steps, as outcomes:

1. **History, always.** The pose's position is pushed into `history` at time `at`, whatever
   else follows (also with no combat state, also while a declared death holds).
2. **No combat state** in the pose: nothing else changes; return `None`.
3. **Maximum.** If the report's `max_health` is above 0, it becomes the kept maximum.
4. **Dead in the report** means: the action has the `DEAD` flag, or the reported health is 0.
5. **Elapsed time**: the seconds since the previous report that carried a combat state (0 for
   the first). This report's time becomes the new "previous".
6. **A death the server declared holds**: if the server declared the player dead (`harm` or
   `set`), the report changes nothing else and the result is `None`, until `respawn`.
7. **The health kept** becomes, with *reported* = 0 when dead in the report, else the reported
   health:

   | Situation | New kept health |
   |---|---|
   | no health kept yet | *reported* |
   | the report is alive and a resource set the health less than `SET_GRACE` (2 s, strictly less) ago | unchanged (the game had not yet taken up the order) |
   | otherwise | the smaller of *reported* and (kept + `REGEN_PER_SECOND` × elapsed) |

   So a report of less health counts at once, a report of more rises at most 5 per second, and
   a dead report sets 0 even within the grace time.
8. **A death the game reports.** If the report is dead and the player was not already dead:
   mark dead and return `Some(Death)` once, with `bone` 0 and, when the last attacker hurt the
   player no more than `KILL_CREDIT` (10 s, inclusive) before `now`, that attacker as `killer`
   and their weapon as `weapon`; otherwise `killer` `None` and `weapon` 0. Further dead reports
   return `None`.
9. Otherwise return `None`.

The dead mark stays until `respawn`; an alive report does not clear it (a game-reported death
ends only with a respawn the server orders). While so marked, the kept health still follows
the rules of step 7.

### 2.5 `apply(pose) -> Transform`

What others are shown of this player: the pose with the server's health in place of the game's.

- A pose without a combat state is returned unchanged.
- Otherwise the combat health becomes the kept health rounded to the nearest whole number
  (halves away from zero), clamped to 0 … 65 535; if no health is kept yet, the game's own
  value stays. Weapon, maximum and aim point are unchanged.
- If the server declared the death, the action's `DEAD` flag is set too.
- Should a builder refuse, return the input pose unchanged.

Reads only; changes no state.

### 2.6 `dead() -> bool`

Whether the player is dead, by either the server's declaration or the game's report, until
`respawn`.

### 2.7 `health() -> (f32, f32)`

`(health, maximum)`: the maximum is the kept maximum or, when none was reported,
`DEFAULT_MAX_HEALTH` (200.0); the health is the kept health or, when none is kept, the
maximum.

### 2.8 `harm(amount, attacker, weapon, now) -> (f32, bool)`

The server deals `amount` (game units) with `weapon`, blamed on `attacker` (a player, or a
shared ped by its entity id carried in a `PlayerId`) or on nobody (`None`: an explosion or fire
of the world's).

- The kept health becomes (current health per §2.7) − `amount`, but not below 0.
- The last attacker becomes (`attacker`, `weapon`, `now`) when there is an attacker; with
  none, the last attacker is cleared, so a death that follows is nobody's kill.
- It killed when the new health is 0 or less and the player was not already dead; then the
  player is dead **and the death is the server's** (declared).
- Returns (the new health, whether it killed). The callers check `dead()` before; `harm` on a
  dead player lowers the number but never kills twice.

### 2.9 `set(health, now) -> Option<(f32, bool)>`

A resource sets the health (`player:SetHealth`), at once and past the regeneration limit.

- Refused (`None`, nothing changes) when the player is dead or `health` is not finite.
- Otherwise the kept health becomes `health` clamped to 0 … the maximum (per §2.7), the time of
  the set is recorded (it starts the `SET_GRACE` of §2.4), and if it is 0 the player is dead,
  the death the server's, and the last attacker cleared (nobody's kill).
- Returns `Some((the health now, whether it killed))`.

### 2.10 `shoot(now) -> bool`

Counts this player's shots in fixed one-second windows; `false` past `MAX_SHOTS_PER_SECOND`
(30).

- With no window, or when the current window started 1 s or more before `now`, a new window
  starts at `now` with this shot as its first: `true`.
- Otherwise the shot is counted in the current window: `true` while the count is at most 30,
  `false` from the 31st shot on (refused shots are counted too, until the window ends).

### 2.11 `respawn()`

Spawned again: everything is reset to the starting state of §2.3 (alive, no declared death,
no health kept so the next report is taken whole, empty history, no attacker, no shot window,
no set time), except the kept maximum health, which stays.

### 2.12 `distance(a, b) -> f32` (private)

The straight-line distance between two points in metres. Used by `judge` for every distance it
checks. The writer chooses how to compute it.

### 2.13 Test helpers and tests in `fights.rs`

- **`pose(health, flags)`** (helper the owner's surviving test calls): a pose at the origin with
  heading 0, an action whose flags are `flags` (other action parts default), and a combat state
  with weapon 0, the given health, maximum 200 and no aim point.
- The helper `health(&Standing)` is gone; write whatever helper your test needs.

Existing owner tests in `fights.rs` that stay and must pass unchanged:
`a_death_the_server_declared_holds_until_the_respawn`,
`no_game_shoots_faster_than_any_weapon`, `history_gives_where_a_player_was_between_samples`,
`the_window_bounds_how_far_back_a_hit_is_judged`,
`hits_are_judged_where_the_target_was_when_the_shooter_saw_it` (uses `distance` through
`judge`), `resources_set_damage_teams_and_safe_zones`, `a_resource_s_fight_rules_go_when_it_stops`.
Elsewhere: `lobby_tests.rs :: the_server_keeps_health_and_shows_its_own`; `referee.rs ::
a_resource_sets_a_player_s_health_and_the_games_are_ordered_it`,
`a_hit_the_server_takes_is_ordered_to_both_games_until_the_victim_dies`,
`a_death_carries_the_killing_blow_s_bone_and_part`,
`hits_tell_resources_the_bone_and_the_part_and_the_last_one_the_death`;
`resources/players/tests.rs :: a_player_s_health_is_the_server_s_word`; the `blasts` tests.

Tests the writer adds (own names, own numbers):

1. **Health rises only slowly except after a respawn.** First report 150 (of 200): shown 150.
   One second later the game claims 200: shown 155. Two seconds after that it reports 90: shown
   90 at once. A report with the `DEAD` flag returns a death with no killer, weapon 0, bone 0;
   a second dead report returns nothing. After `respawn`, a report of 200 is shown 200.
2. **A game-reported death credits a recent attacker.** After `harm` by player 4 with weapon
   W (not killing), a dead report within 10 s returns a death with killer 4 and weapon W; with
   the dead report 11 s after the hit, the killer is none and the weapon 0.
3. **A set health is held through the grace time.** After `set(80)`, an alive report of 200
   within 2 s leaves 80; a report after the grace time rises from 80 at 5 per second; `set` on
   a dead player and `set(NaN)` return nothing; `set(1000)` on a 200 maximum gives 200;
   `set(0)` kills (`(0, true)`, `dead()`), and a following dead report returns no death.
4. **`health()` defaults**: a new standing gives `(200, 200)`; after a report with maximum 300
   and health 250, `(250, 300)`; after `respawn` the maximum 300 is kept and the health is 300.
5. **`apply`** leaves a pose without combat unchanged, shows the game's own health while none
   is kept, and rounds 99.5 to 100.

---

## 3. `driving.rs`: `Shared::in_world(lobby, id) -> bool`

Whether player `id`'s game is in the server's world now. The caller holds the lobby lock and
passes the lobby.

True exactly when all of these hold for the seat of `id` in `lobby.seats`:

| Condition | Seat field |
|---|---|
| the seat exists | — |
| its connection has not dropped | `left` is `None` |
| it has a live connection | `connection` is not 0 |
| its game reported the **current** world loaded | `loaded` equals `Some(lobby.world_epoch)` |
| when the server requires a spawn (`self.requires_spawn()`: account-only, or resources running), the player has been spawned | `spawned` is true; not checked otherwise |

No side effects.

Tests that prove it (existing, owner's): `driving/tests.rs` (two headless games: seats asked
and refused, a hand-over), `entities/tests.rs`, `referee.rs` hit tests (a shooter or target not
in the world is refused), and `resources/players/seat_tests.rs`. The writer adds one unit test
if convenient: a seat that has not loaded the current epoch, one whose connection dropped, and,
with a spawn required, one not spawned, are each out of the world; a loaded, connected,
spawned seat is in it.
