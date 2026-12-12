# Server authority: what "the server owns everything" can mean

Status: a proposal for the project owner to decide on. Nothing here is built. Written
2026-12-13 against protocol 12 (commit 3b04804).

The owner's requirement: "the server needs to own everything including their players, their
inputs, vehicles, hit registration, explosions, etc... (everything that the game offers that
both players need to see)."

This page says what that can mean for each shared thing, what the choices are, what each
costs, and what to build first. Section 7 lists the questions only the owner can answer.

## Summary

- The server cannot run the game: it has no physics, no map, no AI. So "the server owns it"
  means the server owns **what exists, who simulates it, what is true about it, and every
  decision that matters** (who was hit, who died, what exploded). Players' games do the
  physics as contractors: on the server's order, checked, and replaceable.
- Three tools cover everything. **Validated reports**: a game says what happened, the server
  checks it and decides. **Assigned simulation**: the server names one game to simulate an
  entity and the others show a copy. **Server-issued events**: the server decides something
  happens and every game carries it out.
- Recommendation: build in phases. First make players see each other properly, then fight
  (hits decided by the server with lag compensation), then drive (a server entity registry
  with vehicles), then explosions, then server-created NPCs and objects. A shared ambient
  population and shared police come last, if at all.
- A copy of the game running on the server ("headless game") is not a sound base for
  authority. It may be useful later as an optional trusted simulator a host adds.

## 1. Where we are today

What exists (protocol 12):

| Piece | Where | What it does |
| --- | --- | --- |
| Request/answer connection | `romevi-session/src/lib.rs` (`Connection::synchronize`), server `request_for` in `romevi-server/src/lib.rs` | Every 50 ms the game sends `SYNC <epoch> <motion>`; the answer is `STATE`: the players, with the motion of those near the viewer |
| UDP movement lane | `romevi-session/src/datagram.rs`, `romevi-server/src/datagrams.rs` | The same `SYNC`/`STATE` as authenticated, sequenced datagrams (keyed BLAKE3 from the seat's token, source IP pinned, at most one every 50 ms a player). One lane exists: `MOTION`. A `STATE` larger than 1000 bytes is split in up to 9 parts |
| Push stream | `romevi-session/src/push.rs`, server `serve_listen` | A second TCP connection: the server sends events (`EVENTS`) and packets (`DATA`) the moment it has them. About 0.3 ms on a local server |
| Orders | `romevi-client/src/world.rs`, `natives.rs` | `romevi:spawn` (answered with a one-time token), `romevi:teleport`, and natives the server runs in a game, with answers |
| Motion checks | `romevi-server/src/validate.rs` | `MotionCheck::accept`: a move faster than `MAX_SPEED` (150 m/s) or outside the height range is not stored; only a server-ordered spawn or teleport moves a player far. `sanitize` drops a vehicle far from its rider or an aim point out of reach. `INTEREST_RADIUS` (96 m): farther players are listed without motion |
| Health and wanted level | `romevi-server/src/fights.rs` (`Standing`) | Kept by the server from each game's own report: health may fall at once, rise only 5 a second or after a respawn; a wanted level that rises spreads to players who fought nearby |
| Clock and weather | `romevi-server/src/world.rs` (`Service::event`) | The server's clock (30 game seconds a real second) and weather, sent as `romevi:world` when a stream opens and every minute |

What is missing, and matters for this page:

- **The game sends only a position and a heading.** The wire format can carry more
  (`romevi-session/src/motion.rs`: `Action` with velocity, gait and flags such as aiming and
  shooting; `Ride`, the vehicle; `Combat` with weapon, health, wanted level and aim point), and
  the server already checks those parts, but `romevi-client/src/session.rs` builds the motion
  with `Transform::new(position, heading)` only. So `Standing` has nothing to keep yet.
- **The game draws no other players.** `romevi-client/src/features.rs` ends with the comment
  "Other players are drawn from `session.take_snapshot()` once guests are in."
- **Nothing applies the clock.** `romevi-session/src/shared_world.rs` parses `romevi:world`,
  and nothing in `romevi-client` calls it.
- **No player can hurt another through the server.** 3b04804 removed `HITS`, `NEARBY` and
  `WORLD`, with `romevi-session/src/fight.rs`, `game.rs`, `shared_world/entities.rs` and the
  server's `world/entities.rs`.
- `docs/HOSTING.md` still has a paragraph ("Player damage is applied in full...") about the
  removed `HITS` path. It should go when this is decided.

What the removed code did, since parts of it are worth building again in another shape:

| Removed | What it was | What to keep of the idea |
| --- | --- | --- |
| `HITS` (`fight.rs`: `Hit::Player`, `Hit::Hostile`, `Hit::Local`) | A game reported "I hit player P for N health". The server checked range (`HIT_REACH` 150 m) and rate (15 a second), scaled friendly fire, and lowered the health it kept | The server deciding damage. Not the game naming the amount (up to 1000 a hit was accepted), and it had no position history |
| `NEARBY` and hostiles (`game/extras.rs`) | A game reported the NPCs fighting its player; others showed stand-ins keyed by (player, that game's number) | Nothing: ids belonged to a game, not the server |
| Police tokens (`fights.rs`: `police_owner`) | Where players stood together, the most wanted one's game ran the police and the others showed copies | The idea of one game running the police for a group (section 3.3) |
| `WORLD` and the entity store (`world/entities.rs`, `shared_world/entities.rs`) | Server-issued entity ids, a simulating owner with a `generation` number (a report from a former owner is refused), a 3-second lease, at most 512 entities, 24 visible, 180 m interest, saved to SQLite | Almost all of it: this is assigned simulation. It was fed from an operator's population file only, carried poses over TCP, and had no script API |

## 2. The core constraint

### The server has no copy of the game

GTA VI's simulation (physics, collisions, AI, animation, damage) runs inside each player's
game. The dedicated server is a small Rust program: it knows numbers players' games send it.
It does not have the map, so it cannot tell whether a wall stands between two players, whether
a car fits through a gap, or where a grenade bounces.

So two meanings of "the server owns X" have to be kept apart:

| Meaning | Possible? | Example |
| --- | --- | --- |
| The server **decides** what is true about X and what happens to it | Yes, for everything | Health, death, who is in which seat, whether an explosion happened, whether an entity exists, the time of day |
| The server **computes** X's physics | No | Where a car ends up after a crash, a ragdoll, an NPC's path |

Where physics is needed, the server picks which game computes it, checks the result against
what is possible, and can take the job away. That is still the architecture's principle (the
server says "do this", the game does it and answers): simulating an entity is a standing order
("simulate entity 17 and report it until told otherwise"), and the reports are its answers.

One limit follows and cannot be designed away: **the player's own game always simulates the
player's own character and the vehicle they drive.** Every fast game works this way, even those
with a full simulation on the server, because waiting for the server before the character
moves makes controls feel 50 to 200 ms late. Here it is also the only game that can.

"The server owns the inputs" then means: the game sends what the player is doing (moving,
aiming, firing, steering); nothing a player does changes shared state until the server accepts
it; and the server can refuse or switch off an input (it already can, with natives). It cannot
mean the server turns key presses into movement.

### Could a game run on the server (a "headless" instance)?

Conceivable, and it is what would turn "decides" into "computes". What it costs:

| Cost | Why |
| --- | --- |
| A gaming PC a server, not a small VPS | The game needs a GPU, tens of GB of memory and disk, and Windows or Proton. `docs/HOSTING.md` describes a Linux service today |
| A licensed copy of the game on every server | And the game's terms for running it unattended are the owner's legal question |
| One instance covers one place | The game only simulates the world around its own player (a few hundred metres). Players spread over the map need an instance each, or a few that jump between groups |
| It still is not "the" simulation | Each player's game would still simulate its own character and car for responsiveness; the server's game would be one more opinion, slightly behind |
| Fragile | A third program to keep working with every game update, with no screen, sound or input, on hardware we do not control |

Verdict: not as the base. But the design below allows it later with no change: a host could
run one or more games that join as hidden, trusted players ("referee games"), and the server
would prefer them as the simulator of NPCs and empty vehicles, or ask them whether a wall is
in the way. That is assigned simulation with a simulator the host trusts.

### An option we have not tested: the game's own network layer

The native table lists 107 `NETWORK_` natives (`NETWORK_REQUEST_CONTROL_OF_NETWORK_ID`,
`NETWORK_GET_ENTITY_IS_NETWORKED`...). If this build contains a working replication layer of
its own, the route FiveM took with GTA V (the game replicates every entity type itself, the
server carries, reads and arbitrates the data) would synchronise far more of "everything the
game offers" than we can write by hand. It would also be a large reverse-engineering job tied
to each game build, and nobody has checked that the layer is present and usable. Question 14
asks whether to spend a time-boxed study on it. The rest of this page assumes we write the
synchronisation ourselves.

## 3. The three tools

| | A. Validated reports | B. Assigned simulation | C. Server-issued events |
| --- | --- | --- | --- |
| In one line | A game says what happened; the server checks and decides | The server names one game to simulate an entity; the others show a copy | The server decides; every game carries it out |
| Fits | Things only one game can know: its own player's motion, what its player shot at | Things with physics that last: vehicles, NPCs, loose objects, projectiles | Things with an outcome but no physics worth sharing: damage, death, explosions, weather, creating and deleting |
| Server needs | Limits, history of positions, rates | A registry, ids, hand-over rules, checks on the simulator's reports | Almost nothing beyond the push stream |
| Stops | Impossible claims (too far, too fast, too often, dead, unarmed) | A game moving what it was not given; stale reports after a hand-over | Anything a game invents: only the server issues them |
| Does not stop | Possible-looking lies (an aimbot's perfect but legal shot) | The simulator bending its own entity within the limits | A game refusing to carry one out for itself (others still see the truth) |
| Feel | Instant for the acting player | Smooth for the simulator; others see it about 100 ms late | One trip to the server late (ping), for everyone |

They combine. A fight is A then C: the shooter's game reports a hit (A), the server decides and
orders the damage (C). A vehicle is B with C around it: created and deleted by the server (C),
simulated by its driver (B).

Two words used below. **Lag compensation**: the server keeps about a second of each player's
past positions, so that a hit claimed by a player who sees the world 120 ms late is judged
against where the target was 120 ms ago, as the shooter saw it. **Interpolation**: a game shows
other players and entities slightly in the past (about two updates, 100 ms) and glides between
updates, so 20 updates a second look smooth.

## 4. Each shared thing

Sizes: S is days, M is 2 to 4 weeks, L is 1 to 2 months, XL is more. For one developer who
knows the code, with tests, without tuning from real play. They are estimates.

### 4.1 Players' movement and inputs

The player's own game simulates the player. The choices are about how much it reports and how
hard the server checks.

| Option | What | Stops | Does not stop | Cost | Feel | Size |
| --- | --- | --- | --- | --- | --- | --- |
| A1. Today | Position and heading, speed and height limits (`MotionCheck`) | Teleporting, gross speed hacks | Flying and walking through walls under 150 m/s, anything about fighting | None | Instant | Built |
| A2. Full state, tighter checks (recommended) | The game fills `Action`, `Ride` and `Combat`; limits by mode (on foot, swimming, vehicle class); a refused move is corrected by a teleport back, not just ignored; position history kept | Speed hacks on foot, flying on foot, firing with no weapon the server gave | Walking through walls (the server has no map), small speed gains | About 60 to 100 bytes a player 20 times a second each way; trivial CPU | Instant | M (mostly in the game) |
| A3. Raw inputs too | Keys and stick values in every report | Little more than A2: without a simulation the server cannot replay them | | Small | Instant | S, low value |
| C. Orders | Spawn, teleport, freeze, switch controls off, set health: exist as events and natives | | | | One trip late | Built |

Assigned simulation does not apply: a player's character is never handed to another game.

To see other players at all, the game must draw them: a stand-in ped for each player the
server sends with a pose, moved by interpolation, with its gait, aim and weapon. That is
phase 0 and all of it is in `romevi-client` and `romevi-game`.

Today the owner of a refused move is never corrected (`validate.rs` says why: a correction
fights the game). With A2 a correction is a `romevi:teleport` to the last accepted place after
several refusals in a row; one late packet must not cause one.

### 4.2 Vehicles

| Option | What | Stops | Does not stop | Cost | Feel | Size |
| --- | --- | --- | --- | --- | --- | --- |
| A. The vehicle as part of its driver's report (the `Ride` in `motion.rs`) | A vehicle exists for others only while someone sits in it; it has no id | Vehicle far from its rider (`RIDE_SLACK`) | Two players in one car are two cars to everyone else; an empty car vanishes; no damage, no trunk, no ownership | None extra | Instant for the driver | Wire format built; drawing S |
| B. Registry entity, the driver's game simulates (recommended) | Every shared vehicle has a server id. Its simulator is its driver; with no driver, the nearest player's game. Others show a copy moved by interpolation. Passengers are "player P in seat S of entity V" | Moving a vehicle one does not simulate; reports after a hand-over (generation number); speed and jump limits per class; spawning vehicles (only the server creates) | The driver cheating with their own car inside the limits (a faster or indestructible car) | 50 to 80 bytes a vehicle in sight, 10 to 20 times a second; a registry on the server | Instant for the driver; others 100 ms late | L |
| C alone. The server moves vehicles by orders | No game simulates; the server sends positions | Everything | Unusable: the server cannot drive | | | |

Hand-over rules (B): entering the driver's seat makes that game the simulator at once (the
server confirms; a second claimant is told no). Leaving keeps it with the last driver until
they go farther than about 100 m or disconnect, then the nearest player's game takes it, or
nobody: the vehicle rests at its last reported place and the server keeps it. Each hand-over
raises the generation, so a late report from the former simulator is dropped, as the removed
`world/entities.rs` did.

Collisions between two players' vehicles are the hard part, in every game of this kind. Each
driver's game simulates its own car fully and the other car as a copy. When they meet:

| Choice | What happens | Verdict |
| --- | --- | --- |
| Each owns their own (recommended) | Each game works out its own car's reaction against the copy. The copy carries its speed, so it has weight. Both feel a crash; the two games can disagree about how hard, and a ram seen on one screen may be a near miss on the other at high ping | What GTA Online and FiveM do. Good under 100 ms, visibly wrong above 200 ms |
| One game simulates both during contact | Consistent result | The other driver steers with their ping added: not acceptable |
| No contact between players' cars ("ghosting") | No disagreement possible | A server option for races or safe zones, not the default |

Damage to a vehicle is judged by its simulator's game and reported as state (health, burst
tyres, doors); the server keeps the value of record, limits how fast it can rise, and decides
"destroyed" (an explosion it issues, section 4.5).

### 4.3 Peds, NPCs, police and wanted level

Each game fills its own streets: the pedestrians and traffic one player sees are not the ones
another sees. That is the starting fact.

| Option | What players see | Stops | Cost | Size |
| --- | --- | --- | --- | --- |
| P0. No ambient population | Empty streets; only players and what resources create | Everything about ambient NPCs (none exist) | None | S (a framework setting that holds the game's density at zero) |
| P1. Private ambience | Each player has their own traffic and pedestrians, which no one else sees. A player may be run over by a car the others cannot see. A car taken from one's own traffic becomes a shared vehicle when the player gets in (question 7) | Nothing; nothing private can hurt another player | None | S to M |
| P2. Server-created NPCs (recommended as the first shared NPCs) | A resource creates a ped on the server; it gets an id; the nearest player's game simulates it with the task the server gave; others show a copy. Its health is the server's | Games inventing NPCs; damage to NPCs is decided like damage to players | 40 to 80 bytes an NPC in sight, 10 times a second | L (after vehicles: most of the registry is shared) |
| P3. Shared ambient population | Everyone sees the same traffic and pedestrians: each game's ambient spawns are adopted into the registry and the other games stop spawning there | The same as P2 | Hundreds of entities; this is where bandwidth and tuning go | XL |

Police and wanted level:

| Option | What | Notes | Size |
| --- | --- | --- | --- |
| W0. Wanted level is the server's number; no game police | A resource decides what stars mean (player police, fines) | The usual choice of roleplay servers. Needs the game's own police kept off | S |
| W1. Private police | Each game's police chase only its own player; others do not see them | Cheap and confusing: a player shoots at officers nobody else sees | S |
| W2. One game runs the police for a group | The server names the police simulator where wanted players stand together (the removed `police_owner` chose the most wanted player's game); the officers are registry NPCs | Needs P2. Hand-over when that player leaves or dies is the difficult case | L, on top of P2 |

In every option the wanted level of record is the server's (`Standing` already keeps it, and
spreads a rise to players who fought nearby); a game only proposes a rise.

### 4.4 Hit registration, damage and death

The server holds every player's health (it does: `Standing`), and from here on **nothing but
the server lowers it for a hit by another player.** How the server learns of a hit:

| Option | What | Stops | Does not stop | Cost | Feel | Size |
| --- | --- | --- | --- | --- | --- | --- |
| H1. Shooter's claim, server-validated with lag compensation (recommended) | The shooter's game reports "I fired weapon W from here, at this time, and hit player P about there". The server checks: both alive and in the world; W is in the shooter's hands by the server's record; the weapon's rate of fire and range; the shooter was where they say; P was within a tolerance of the claimed point at the time the shooter saw (history, rewound by at most a cap such as 200 ms); the shooter was aiming that way. Damage comes from the server's weapon table, never from the claim | Damage hacks, rapid fire, hits across the map or on players out of sight range, killing everyone at once, hits by the dead or unarmed, "god mode" (the server's health is what counts) | An aimbot (a perfect but possible shot); shots through walls (no map on the server) | About 40 bytes a hit; a short history a player (20 positions) | Hits register at once for the shooter. A target at high ping can die just after reaching cover, by at most the cap | M |
| H2. The server computes the hit from the shot alone | The game reports only the shot (origin, direction, weapon, time); the server tests the line against simple shapes (a capsule and a head sphere) at the rewound positions and decides whom it hit | As H1, and a game cannot name its victim | As H1. Body parts are approximate: the server has no skeletons, so a headshot is "the line passed through the head sphere" | A little maths a shot | As H1, with more "that was a hit on my screen" complaints when the shapes are off | M to L |
| H3. The victim's game decides | Other games replay the shot; the victim's game notices the damage and reports it | Nothing: a cheater's game never notices | God mode | Lowest | Shots that looked like hits miss | S, not recommended |
| H4. A witness checks the wall | For a doubtful hit, the server asks the victim's game or a referee game for a line-of-sight test (the table has `START_SHAPE_TEST_LOS_PROBE`) | Shots through walls, partly | A victim's game that lies in its own favour; costs a round trip | One native call a doubtful hit | The hit lands a round trip late | M, later if cheating shows the need |

Start with H1 and write the check so that H2's line test can replace the tolerance test
without a protocol change (the claim carries the origin and hit point either way).

Then, for every option, damage and death are server-issued events (C):

1. The server lowers the victim's health and sends the victim's game the new value (the order
   to apply it), and tells resources.
2. At zero the server declares the death, orders the victim's game to kill the character, and
   tells resources who killed whom with what. Hits claimed by a dead player are refused.
3. Coming back is only `SpawnPlayer`, which already needs the game's one-time token.

Damage a player's own world does (a fall, drowning, a private car) stays a report from that
game, accepted downwards as today; health rises only by the server's order or the slow
regeneration `Standing` allows. A game that ignores the order to die is still dead to
everyone else and can hurt nobody.

Melee is H1 with a reach of about 3 m and the weapon's rate. Hits on registry NPCs and
vehicles go the same way: a claim against an entity id, the server's health, an order to the
entity's simulator (the removed `Wound`).

One thing must be verified in the game before any of this: other players' stand-ins must not
hurt the local player by themselves (their bullets are for show), and the local player must
not be hurt twice. The natives look sufficient (`SET_ENTITY_INVINCIBLE`,
`APPLY_DAMAGE_TO_PED`, `SET_ENTITY_HEALTH`); it has not been tried on this build.

### 4.5 Explosions, projectiles and fire

An explosion is a moment at a place, so it is a server-issued event by nature.

| Thing | Recommended | How | Stops | Does not stop | Size |
| --- | --- | --- | --- | --- | --- |
| Explosion | A then C | A game claims "my grenade (rocket, the car I destroyed) exploded here". The server checks the cause (a weapon and ammunition of record, a projectile launched moments ago, a vehicle whose health reached zero), the place (within reach) and the rate, then issues the explosion to every game in range (`ADD_EXPLOSION`), without damage to players there. The server works out damage to players itself from distance | Explosion spam, the classic GTA cheat: a game's own explosions reach nobody; explosions without a weapon; far-away explosions | Cover: the server's distance formula does not know a wall stood between (question 12) | M |
| Projectile (rocket, grenade, thrown weapon) | B, short-lived | The thrower's game simulates it. Others get only the launch (place, velocity, type) and fly their own copy; then the detonation as above | A detonation far from any possible flight path | Copies can bounce differently; the server-issued detonation point wins | Included |
| Fire | C for ignition, local spread | The server issues "fire starts here" (`START_SCRIPT_FIRE`); each game spreads its own flames; burning hurts through each game's own-world damage report | Fires nobody caused | Flames differ a little between games; a cheater does not burn | S to M |

Loose things an explosion throws (cars, props) move in the game that simulates them and
reach the others as ordinary entity updates.

### 4.6 World props and objects

| Kind | Recommended | Notes | Size |
| --- | --- | --- | --- |
| Map props (lamp posts, fences, bins) | Not shared | Each game breaks its own. Sharing "this one is knocked over" is possible later as an event keyed by the prop's place | None |
| Objects a resource creates | C to create, move and delete; B only if it should have physics | A registry entity with an id; still unless given a simulator (the nearest player's game) | M, after vehicles |
| Doors, gates, barriers | C | A state the server keeps ("door 12 locked, open 40%") sent to games in range | S each, as needed |
| Pickups, dropped items | A then C | A game claims the pickup; the server gives it to the first valid claim and removes it for all | S |

### 4.7 Time and weather

Server-issued events throughout; no other model makes sense.

| Option | What | Size |
| --- | --- | --- |
| T1 (recommended) | The game applies `romevi:world` (it arrives already: `world.rs`), holds its own clock to the server's and changes weather when the server does. Resources get calls to set the time, its speed and the weather | S |
| T2 | Weather by region, or per player (interiors, events) | S more, when a resource needs it |

A cheater can only change what they see themselves.

### 4.8 One table

| Shared thing | Recommended model | Who does the physics | What the server holds as true |
| --- | --- | --- | --- |
| Player movement | A (validated) | The player's own game | Position, state, health, wanted level, alive or dead |
| Vehicles | B, with C for creating and deleting | The driver's game; else the nearest; else nobody | Existence, id, simulator, seats, position, health |
| Server-created NPCs | B, with C | The nearest player's game | Existence, id, simulator, task, health |
| Ambient NPCs and traffic | Off or private first; shared last | Each game for itself | Nothing, until shared |
| Police | Off or private first; one game for a group later | The named game | Wanted level |
| Hits, damage, death | A (claim) then C (outcome) | None needed | Health, deaths, weapons held |
| Explosions | A then C | None; each game shows it | That it happened, where, damage |
| Projectiles | B, short-lived | The thrower's game | Launch and detonation |
| Fire | C for ignition | Each game spreads its own | Where it was lit |
| Created objects | C; B if physical | Nobody, or the nearest | Existence, place, state |
| Time and weather | C | None | All of it |

## 5. What the server needs

### An entity registry

One table on the server for everything shared that is not a player: id (issued by the server,
never a game's handle; `docs/HOSTING.md` already says a handle means nothing in another
game), kind, model, who created it (a resource, or a player's game by an accepted claim), the
simulator (a player or nobody), a generation number raised at every hand-over, and the state
of record (place, velocity, health, flags, seats). Each game keeps the map from server ids to
its own handles, in the framework, and tells the server nothing about handles.

Resources then create and address entities on the server, and a native run in a player's
game takes a server entity where it took a handle. That script interface is a design of its
own (it touches `InvokeNative` and the porting guide) and is not settled here.

The removed store's limits are a sensible start: 512 entities, a few dozen visible to a
player, a 3-second lease after which a silent simulator loses its entities.

### A server tick, and time

Today the server answers each `SYNC` when it arrives and has no clock of its own on the wire.
Lag compensation needs one: the server numbers its `STATE`s (a tick, 20 a second), and each
`SYNC` and each claim says which tick the game was showing when it happened. From that and
the interpolation delay the server knows what the player saw. A claim that names a tick too
far in the past (beyond the cap) is judged at the cap.

### Snapshots and interpolation

- **Server to game**: the `STATE` answer grows from "the players" to "the players and the
  entities near you". Today it is text (floats as 8 hex digits) under 8192 bytes, split into
  up to 9 datagrams of 1000 bytes; one lost part loses the whole. Rule for the new format:
  one snapshot fits one datagram, by sending the nearest and fastest-changing things first
  and the rest in turn (the removed entity code already rotated its reports). A binary
  layout, about 30 to 50 bytes an entity, makes that 20 entities a datagram.
- **Game to server**: the `SYNC` carries the player's full state and the poses of the
  entities that game simulates (a few: its vehicle, some NPCs).
- **In the game**: each stand-in and copy is shown about 100 ms in the past, gliding between
  the last two snapshots, and coasting on its velocity for a moment when one is lost.

Rough traffic, for 32 players in one place with 40 entities in sight: 20 snapshots a second
of about 1 kB is 20 kB/s down a player, about 650 kB/s for the server. For the 8 players
allowed today (`MAX_PLAYERS`) it is a fraction of that. CPU on the server is arithmetic on a
few hundred numbers a tick: not a concern before hundreds of players.

### Lag compensation

A ring of past positions for every player and entity (one second, 20 entries). A hit check
looks up the target at the time the shooter saw and compares. The owner's decision is the cap
(question 4): larger is fairer to shooters with poor connections and worse for their targets.

### Rate and plausibility checks

An extension of `validate.rs` and `fights.rs`: speed by mode and vehicle class, reach, rate
of fire by weapon, ammunition, health rising, entity speed and acceleration, claims a second.
Each refusal is counted for the player (`MotionCheck::refused` does this for motion). What
follows a count that is too high (drop, correct, kick, tell a resource) is question 8. The
limits in `validate.rs` are placeholders by its own account and need values from real play.

### Interest management

Who is sent what. Today: a sphere of 96 m around the viewer, players only
(`within_interest`), computed for each pair on each answer. To extend:

- entities as well as players, with a radius by kind (vehicles and aircraft farther than
  pedestrians);
- events too: a shot, an explosion or a fire goes to the games in range, not to all;
- a grid of cells once player counts grow, so each viewer is compared with neighbours only.

It is also the only defence against "see everyone" cheats: a game cannot show what it was
never sent.

### Which channel carries what

| Data | Channel | Why |
| --- | --- | --- |
| Poses: players, vehicles, NPCs, both directions | UDP lane (`datagram.rs`), a new binary frame beside `MOTION` | Frequent; a lost one is replaced by the next; must never wait for a retransmission |
| Shot effects for others (flash, sound, tracer) | In the pose (the `SHOOTING` flag and aim point exist in `motion.rs`) | Cosmetic; loss is harmless |
| Entity created, deleted, handed over; damage, death; explosions; fire; weather | Push stream, as events or packets (`push.rs`: `EVENTS`, `DATA`) | Must arrive, in order. It is TCP: under packet loss one of these can be 200 ms late, which is acceptable for a decision but is why poses do not go here |
| Claims from the game: hit, shot, explosion, pickup, entering a seat | `PUSH` packets (`packet.rs`: new `ToServer` kinds), with a budget of their own beside the 60 a second pages have | Must arrive; each is the player's word, to be checked |

A fight over TCP alone (when a host sets no `endpoint_add_udp`, or a network blocks UDP) will
feel poor: question 10.

This is a new protocol version (13), and `docs/framework/SECURITY.md`'s list "What the game
sends" grows by: the full state of its player, the poses of entities the server told it to
simulate, and claims. All three fit its rule: nothing is sent that the server did not set up.

### Where the code lives

Synchronisation belongs in ROME VI's own code (the server and `romevi-client.dll`), not in
resources and not in the planned in-game functions. It runs every frame, it must be the same
on every server, and it is the part players have to trust. Resources decide rules on top of
it (friendly fire, weapon damage, who may enter a vehicle, what a death means) through server
events and calls. In-game functions stay what they were approved as: a server's own logic run
in a game, whose reports are that player's word.

## 6. Recommendation

Build the three tools in the order players will feel them. Each phase is playable on its own.

| Phase | Players can | What is built | Size |
| --- | --- | --- | --- |
| 0. See each other | See other players walk, run, aim, sit in vehicles, at the right time of day | The game fills `Action`, `Ride` and `Combat`; stand-ins for other players with interpolation; the clock and weather applied. No protocol change: the wire format has all of it | M: 2 to 3 weeks, nearly all in `romevi-client` and `romevi-game` |
| 1. Fight | Shoot and punch each other, die and respawn, with hits the server decides | Protocol 13: the server tick and times; position history; hit claims validated with lag compensation (H1); a server weapon table; damage and death as orders; stand-ins made harmless locally; tighter motion checks and corrections (A2); events for resources | M to L: 3 to 5 weeks |
| 2. Drive | Share vehicles: drive, ride as a passenger, crash into each other, leave a car and find it again | The entity registry and ids; vehicles created by resources and adopted from a player's own traffic; the driver simulates; hand-over; binary entity snapshots on UDP; interest for entities; vehicle health of record; the script interface for entities | L: 5 to 8 weeks |
| 3. Blow things up | Use grenades, rockets and fire against each other; destroy vehicles | Explosion claims and server-issued explosions; projectiles by launch and detonation; fire ignition; server-computed blast damage | M: 2 to 3 weeks |
| 4. Populate | Meet NPCs and objects resources create; a first shared police if wanted | Server-created peds with tasks (P2), created objects, doors and pickups; then W2 | L: 4 to 8 weeks |
| 5. Scale and share the streets (optional) | Play with many more players; see the same traffic and pedestrians | A grid for interest, delta-compressed snapshots, raising `MAX_PLAYERS`; shared ambient population (P3) | XL: 2 to 3 months or more |

Beside phase 0, two short studies, because their answers could change later phases:

- **In the game (1 week):** that a stand-in can be made harmless to the local player, that
  damage and death can be applied by order, and that a copied vehicle pushed along snapshots
  collides acceptably. Everything in phases 1 and 2 rests on these three.
- **The game's own network layer (1 to 2 weeks, question 14):** whether it exists and can be
  used. If it can, phases 2, 4 and 5 would be reconsidered.

Why this order: phase 0 has no risk and nothing else can be seen without it. Fighting comes
before driving because it needs no registry (players are the only entities) and it puts the
server tick, the history and the claim-and-order pattern in place, which every later phase
uses. Vehicles bring the registry, which NPCs and objects then reuse. Explosions are small
once both exist.

What this gives the owner's sentence, honestly:

| "The server owns..." | After the phases |
| --- | --- |
| players | Yes: existence, place of record, health, death, wanted level; movement within checked limits |
| inputs | The server sees what each player does, accepts or refuses its effect, and can switch inputs off; the player's game still turns them into movement |
| vehicles | Yes: existence, seats, health, who simulates; the physics is the driver's game, checked |
| hit registration | Yes: the server decides every hit, with what damage, and every death |
| explosions | Yes: only the server issues them |
| everything both players see | Everything created or decided through the server. Each game's private scenery (map props, ambient life until phase 5) is not shared, so it is not owned |

And what it does not give: protection against a cheat that plays within the rules better
than a person can (aimbots), or one that reads the player's own screen. `SECURITY.md` says
there is no anti-cheat; this design does not add one. It limits what a cheater can do to
**other** players to what a legitimate player could do.

## 7. Questions for the owner

1. **How many players a server?** Today at most 8 (`MAX_PLAYERS`). 32, 64, more? Up to
   about 32 the simple formats do; beyond that phase 5's work moves forward.
2. **The streets: empty, private, or shared?** No ambient pedestrians and traffic (P0), each
   player their own that others cannot see (P1), or shared for all (P3, the largest item
   here)? Should a host choose between P0 and P1?
3. **Police:** off, with the wanted level left to resources (W0); private to each player
   (W1); or shared, one game running them for a group (W2, phase 4)?
4. **Favour the shooter, and by how much?** With lag compensation a player with a slow
   connection can hit a target who, on their own screen, had reached cover. Is a cap of
   200 ms right, or stricter?
5. **Walls.** The server has no map, so a cheater could hit through walls within range and
   aim. Accept that at first and add a witness check (H4) or referee games if it becomes a
   problem, or is it required from the start?
6. **Who sets the rules of a fight?** Is there one damage table for all servers, or do
   resources set weapon damage, friendly fire and safe zones (the removed code had a fixed
   friendly-fire share)?
7. **May a player's game bring things into the shared world?** For example a car taken from
   the player's own traffic, or a weapon picked up from their own world. Or does only what a
   resource created exist for everyone?
8. **What happens to a caught cheater?** When checks fail repeatedly: ignore the claims
   silently, correct the player, kick, or only tell resources and let each server decide? Is
   an anti-cheat inside the game a goal later?
9. **Must a server stay a small machine with no game on it?** If yes, referee games are
   never required. Would they be welcome as an option for hosts who want stronger checks?
10. **Is UDP required?** Today it is optional (`endpoint_add_udp`) with TCP as the fallback.
    Fighting and driving over TCP alone will feel poor. Make UDP mandatory, or keep the
    fallback and accept that?
11. **Does the world survive a restart?** Should vehicles and objects be saved (the removed
    store saved its entities to SQLite), or is that each resource's business?
12. **Blast damage and cover.** Computed by the server from distance alone (cannot be
    cheated, ignores walls), or reported by each victim's game (respects walls, a cheater
    takes none)?
13. **Vehicle collisions.** Is "each driver's game simulates their own car" acceptable,
    knowing rams can look different on two screens at high ping? Should hosts get a
    no-contact option?
14. **Study the game's own network layer?** One to two weeks to learn whether the build has
    a usable replication layer, which could replace much of phases 2, 4 and 5 at the price
    of deep reverse-engineering for every game update.
15. **Legacy client scripts.** May they still create things in one player's game that
    nobody else sees, once shared entities exist, or must everything go through the server?
