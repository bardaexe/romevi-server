# Server authority: the server manages, the games simulate

Status: decided by the project owner on 2026-12-13. Phase 0 is built (protocol 14), phase 1
with the engine hooks feeding the game's hit reports, phase 2 (shared vehicles) and phase 3
(explosions, projectiles, fire), phase 4 (peds and objects resources create) and phase 5
(shared streets and scaling), all in protocol 15 (see "Built" under section 7). Phases 2 to 5
are untried in the game. Every phase of this page is built. This replaces the first version
of this page
(commit 6e13172), which had the server check and model far more than it needs to.

The owner's requirement: "the server needs to own everything including their players, their
inputs, vehicles, hit registration, explosions, etc... (everything that the game offers that
both players need to see)." And on the first version: "While yes the server owns everything it
doesn't need to simulate everything to run. It just needs to manage."

## Summary

- **The server manages.** It keeps the list of what exists and which player's game simulates
  each thing, passes state between games, makes the decisions (damage, death, seats, spawns)
  and sends them as orders, applies the hit-rewind rule, and that is all.
- **Players' games do the physics.** Each game simulates its own player, the vehicle its
  player drives, and whatever else the server assigned to it. The other games show copies.
- **The server stays a small machine with no game on it.** No game runs on a server, and
  there are no referee machines.
- **Anti-cheat is a program of its own.** Everything that exists only to catch cheaters is
  section 9; the telemetry it needs is section 8.
- **Designed for optimisation from the start**, though a server holds 8 players for now:
  only what is near you, compact binary updates, deltas.
- **The game's own network layer is being studied** (`docs/design/GAME-NETWORK.md`, written
  by another study). Whether entities are synchronised by the game's own code or by ours
  depends on it; section 4 and the phases say where.

## 1. Where we are today

Since protocol 17 every channel in this document runs on one QUIC connection a game, on the
server's UDP port: the request/answer connection and the push stream are its streams, the UDP
lane is its datagrams (TLS authenticates them; no MAC of our own), and the TCP fallback for
movement is gone. Where the text below says TCP, read a QUIC stream. Since protocol 19 the
server's orders to a game are typed packets (`ToClient::Order`, `romevi-session/src/order/`) in
the push stream's `DATA` frames, and the answer to a spawn is the packet `spawned` (`PUSH`); the
`EVENTS` and `EVENT` frames are gone. Each order is named after the event that carried it before:
`romevi:spawn` is the order `spawn`, `romevi:world` the order `world`, and so on; the answer to
proposed street entities is `streetAnswer` (was `romevi:street`), and their looks `appearances`
(was `romevi:appearance`). The resources' events (`romevi:playerDied`...) are not orders: the
server hands them to the hooks, and they stay.

| Piece | Where | What it does |
| --- | --- | --- |
| Request/answer connection | `romevi-link/src/connection/sync.rs` (`Connection::synchronize`), server `request_for` in `romevi-server/src/net/control/requests.rs` | Every 25 ms (50 ms to a server that does not ask for more) the game sends `SYNC <epoch> <motion>`; the answer is `STATE`: the players, with the motion of those near the viewer |
| UDP movement lane | `romevi-session/src/datagram.rs`, `romevi-server/src/net/datagrams.rs` | The same `SYNC`/`STATE` as authenticated, sequenced datagrams. One lane exists: `MOTION`. Optional for a host (`endpoint_add_udp`) |
| Push stream | `romevi-link/src/push.rs` (`Listener`; the frames in `romevi-session/src/push.rs`), server `serve_listen` in `romevi-server/src/net/push.rs` | A stream of its own: the server sends packets (`DATA`), the typed orders among them, the moment it has them |
| Orders | `romevi-session/src/order/`; in the game `romevi-client/src/world/spawn/`, `natives/` | The orders `spawn` (answered with a one-time token in `ToServer::Spawned`), `teleport`, and natives the server runs in a game, with answers |
| Motion checks | `romevi-server/src/world/motion.rs` | A move faster than `MAX_SPEED` or outside the height range is not stored. `INTEREST_RADIUS` (96 m): farther players are listed without motion |
| Health, armour and wanted level | `romevi-server/src/world/fights/standing.rs` (`Standing`) | Health and wanted level kept by the server from each game's own report; armour the server's alone (protocol 27); a shared ped's in its entity body (`world/rules/peds.rs`), split the same way |
| Clock and weather | `romevi-server/src/world/service.rs` (`Service::order_in`), `world/routing.rs` | The player's bucket's clock (time, speed, stopped or running) and weather, sent as the order `world` when a stream opens, every minute and when it changes; bucket 0's are the server's unless the owner's `resources_set_weather_time` lets resources set them |

Findings that matter for this page:

- **The game sends only a position and a heading.** The wire format can carry more
  (`romevi-session/src/motion.rs`: `Action` with velocity, gait and flags such as aiming and
  shooting; `Ride`, the vehicle; `Combat` with weapon, health and aim point), but
  `romevi-client/src/net/session/` builds the motion with `Transform::new(position, heading)`
  only.
- **The game draws no other players.** `romevi-client/src/features.rs` (now `frame/schedule.rs`) ended with the comment
  "Other players are drawn from `session.take_snapshot()` once guests are in."
- **Nothing applies the clock or the weather.** `romevi-session/src/shared_world.rs` parsed
  `romevi:world` (now the order `world`), and nothing in `romevi-client` called it.
- **No player can hurt another through the server.** Commit 3b04804 removed `HITS`, `NEARBY`
  and `WORLD`, with the server's entity store (`world/entities.rs`).
- **The removed entity store is the shape to build again**: ids issued by the server, one
  simulating game an entity, a `generation` number raised at each hand-over so a report from a
  former simulator is dropped, and a lease a silent simulator loses.

## 2. Who does what

| The server | A player's game |
| --- | --- |
| Keeps the registry: every shared thing, its id, which game simulates it | Simulates its own player, its player's vehicle, and what the server assigned to it |
| Relays state: each game gets the state of what is near its player | Shows copies of everything else, moved smoothly between updates (interpolation) |
| Decides: damage, death, seats, spawns, what enters the shared world | Reports what its player did (moved, shot, hit, entered a seat) and proposes; never decides for others |
| Sends decisions as orders | Carries orders out and answers |
| Applies the hit-rewind rule and the weapon table | Sends telemetry to the portal (section 8) |
| Holds the clock, the weather and the population settings | Applies them every frame |

What the server never does: physics, collisions, pathfinding. Line of sight it judges only
against what it is given (`world/sight/`): the owner's and the resources' occluder boxes, and
a baked occlusion map (the owner's own, or the one ROME VI publishes on the portal, checked
against its SHA-256 and the game build the portal names). It never reads game files and never
believes a game about walls.

One fixed rule: **a player's own game always simulates that player's character and the
vehicle they drive.** Waiting for a server before the character moves would make the controls
feel late; every fast multiplayer game works this way.

"The server owns the inputs" means: the game reports what its player is doing, nothing a
player does changes shared state until the server accepts it, and the server can switch an
input off (it already can, with natives). It does not mean the server turns key presses into
movement.

## 3. Each shared thing

| Shared thing | Who simulates | What the server does |
| --- | --- | --- |
| Players | Each player's own game | Relays state; holds health, alive or dead; orders spawns, teleports, damage and death |
| Vehicles | The driver's game; with no driver, the last driver's or the nearest player's; else nobody (it rests where it was) | Registry entry and id; decides seats and hand-over; relays state; holds health |
| Hits and damage | Nobody | Decides each hit with the rewind rule, takes damage from the weapon table and the resources' rules, orders the result |
| Death and respawn | Nobody | Declares the death, orders it, tells resources; coming back is `SpawnPlayer` |
| Explosions | Nobody; each game shows it | Issues the explosion to the games in range; computes damage from distance |
| Projectiles (rockets, grenades) | The thrower's game | Relays the launch; the detonation is an explosion |
| Fire | Each game spreads its own flames | Issues "fire starts here" |
| NPCs and objects a resource creates | The nearest player's game (an object with no physics: nobody) | Registry entry and id; assigns the simulator; relays state; holds health |
| Streets (ambient pedestrians and traffic) | Shared: one game simulates each, like any entity (phase 5) | Sets the population; registry for what is shared |
| Events of the game (street crimes, encounters) | One player's game runs the event's script: the one that populates the street cell its player stands in, one event a game | Decides who may host and whether each start counts; keeps the event, its host, its place and what its script made (registry entries the host's game simulates while it runs); ends it, and gives its people and cars to the streets |
| Police | Off (the owner's `police` switch on: each game's own, not shared) | Nothing; wanted level is the resources' business |
| Clock and weather | Nobody | Holds both per routing bucket (bucket 0's the server's own, or a resource's when the owner allows it); every game applies its bucket's |
| Legacy client scripts' entities | The game that made them | Nothing: only that player sees them, they are never shared |

### 3.1 Players

The game fills the parts of the motion it leaves empty today (`Action`, `Ride`, `Combat`), and
draws each other player the server sends as a stand-in ped: placed by interpolation, with its
gait, aim, weapon and seat. The server relays; the motion checks in `world/motion.rs` stay as they
are.

**Playback** (`romevi-session/src/remote/`): each other player is drawn at their own delay
behind the server's newest view, about 35 ms on a good line and up to 250 ms for a player whose
samples come late or seldom, measured from the changed samples as they arrive (the send
interval, the 90th percentile of lateness counted over time, and 10 ms); it grows at most
0.15 ms a millisecond and shrinks at most 0.05. A sample is put at the time it was taken, not at
the time the server had it: how far a moving player came at the speed they say tells how long it
took (`remote/timing.rs`), so a line's jitter does not make an even run uneven. Between two
samples the place follows a cubic Hermite curve whose end velocities are believed only when they
agree with the chord. Past the newest sample a player is carried on, slowing to a stand over
250 ms, and the sample that comes then is gone over to in about 0.1 s (`remote/catch_up.rs`); one
who was put elsewhere (over 5 m, faster than 90 m/s) is drawn there at once. A shot names the
moment its target was drawn at. Shared entities are drawn the same way, each at its own delay. A
vehicle, and a player who rides one, is drawn 50 ms less behind than its samples ask for and is
carried on for that little along its speed, the change of its speed and its turn
(`remote/curve.rs`): it has weight, and at its speed every millisecond is centimetres. Body poses are shown by their own game's clock, at the same delay.

In the game (`game/motion/steer.rs`) a stand-in is held to that place every frame: its walking
task only moves its legs, because a ped left to the task starts from standing and never catches
up. A gap one frame cannot close is caught up at 4 m/s more than its player's speed; only past
6 m is it put there. A standing one is told once to stand, and turned only when 3 degrees off.
The bench in `romevi-client/src/world/others/bench/` measures all of it without the game, over
connections with delay, jitter, loss and stalls.

**The pace of syncs** (`romevi-session/src/datagram/pace.rs`): one every 25 ms whatever the round
trip is, 500 ms apart only while the server is not heard. The server says how far apart it takes
them (`Features::sync_every`, the owner's `network.sync_rate`; 50 ms with 128 players on); a game
that hears no word of it, or does not know the word, keeps to 50 ms. The server takes one every so
often on average and up to 150 ms before it is due, because a line bunches together what was sent
evenly; "not sooner than 50 ms after the last" would refuse every other one. Each sync is answered
with a view while something moves within about 80 m of the player and no crowd is in view; otherwise
views go every 50 ms (`world/views/brisk.rs`). A game that simulates more than eight entities says those slower than 5 m/s in every other sync.

**Limits count time, not packets.** Nothing on the server is judged by how many samples came, for games
sync at different paces: the motion check and the bounds of entities give travel by the time that passed
and keep what was not used (at most 150 and 250 ms of it), a game is silent about an entity by the share
of its syncs that were taken, places are kept for two seconds, and what listens to the players' samples is
told one every 50 ms of each.

**What the game tells the server** (shots, requests, answers) goes at once and does not wait for the
server's word (`romevi-link` `Exchange::tell_with_bytes`): the loop that sends the state and takes
in the views would stand still for a round trip each time. **Still players** are put into
views at most every 250 ms while their pose only wobbles (`world/motion/idle.rs`); the first
real change goes at once.

To verify in the game before fighting is built: a stand-in must not hurt the local player by
itself (its bullets are for show), and damage and death must be applicable by order
(`SET_ENTITY_INVINCIBLE`, `APPLY_DAMAGE_TO_PED`, `SET_ENTITY_HEALTH` look sufficient; untried on
this build).

**Invincible and frozen** (protocol 28): a resource's `player:SetInvincible` and `SetFrozen` are
one value in the player's seat (`Seat::condition`), ordered to their game alone (`condition`) on
change and when its push stream opens. The referee refuses every hit on an invincible player
(`Refusal::Invincible`), blasts and fires skip them, and their game's lower health is not taken.
The game (`world/condition/`) applies `SET_ENTITY_INVINCIBLE` and `SET_PLAYER_INVINCIBLE`, and
`FREEZE_ENTITY_POSITION` on the ped and the vehicle it drives, every 250 ms and on a new ped.
Frozen motion is not policed by the server (that is anti-cheat, section 9).

**Fastened objects and vehicles** (protocol 39): the same table with an entity as the subject.
Nobody simulates one (`Entity::simulated`); the server keeps it where its target is, in steps of
5 m, for the views' range, and a view lists it exactly when it lists what it hangs from.

**Fastened players** (protocol 36): `player:AttachTo` is a table by subject in the world
(`world/fastenings/`, checked and ended in `rules/fastenings.rs`), told to each game
(`fastened`, always the whole list) of the players and targets it shows (`views/scope.rs`), on a
change and when one comes into its view. It is settled at each of the
subject's syncs: a target gone, dead (a player or a ped) or in another bucket lets go, and
`Player.OnDetached` hears why; a resource's spawn, move or seat lets go first. A fastened
player's motion is not judged for speed (the target carries them), nor for two seconds after;
their game's seat requests are refused (`attached`). Each game (`world/others/fastened/`) attaches the
subject's ped or stand-in to the target's copy once both are there, every 250 ms, and a stand-in
fastened there is not moved after its samples.

### 3.2 Fighting: hits, damage, death

1. The shooter's game reports each shot (its ray: origin and direction, the weapon) and, when
   its own game saw a hit, the target and the place hit.
2. The server applies the **hit-rewind rule**: it judges the hit against where the target was
   when the shooter saw it, looking back at most **200 ms** (convar, proposed
   `hit_rewind_ms`). A shooter on a slow connection is not punished for it beyond that limit.
   For this the server keeps a short history of positions, and numbers its updates so a
   report can say which one the game was showing.
3. The server takes the damage from its **weapon table** (a default for every weapon), then
   applies the resources' rules: **weapon damage and friendly fire** can be set by resources
   (safe zones were part of phase 1 and were later removed). The game never names an amount.
4. The server lowers the armour and health it holds (the armour takes the hit first, until it
   is empty: protocol 27) and orders the victim's game to apply both. At zero health it
   declares the death, orders it, and tells resources who killed whom with what.
5. Coming back is `SpawnPlayer` only, which already needs the game's one-time token.

Damage from a player's own surroundings (a fall, drowning) stays that game's report, as today.
Melee is the same rule with a short reach. Hits on registry vehicles and NPCs go the same
way, with the order sent to the entity's simulator.

**Shots and aiming** (protocol 37): every `fight.shot` of a player's own that passes the rate is
a notice for `Player.OnShot` before it is judged. A game also says what shared thing its player
aims at (`fight.aim`, on a change, at most 10 a second; the framework's `combat/aim.rs` turns
the entity `GET_ENTITY_PLAYER_IS_FREE_AIMING_AT` gives into a player's or an entity's id). The
server (`world/fights/aim.rs`, `rules/aim.rs`) takes it when the target is in the claimant's
bucket and within 300 m, keeps it in the seat, and lets it go at the claimant's sync when they
stop aiming, die or despawn, or the target goes; each change is a notice for `Player.OnAimingAt`.

### 3.3 Vehicles

A shared vehicle is a registry entity. Taking the driver's seat makes that game its simulator
(the server decides; a second claimant is told no). Passengers are "player P in seat S of
entity V". After the driver leaves, their game keeps it until they are far away or gone; then
the nearest player's game takes it, or nobody and it rests. Every hand-over raises the
generation.

A resource's change (a door, the heading or rotation, the engine, health, a velocity, a place)
raises the generation too, and the view names what the simulating game takes up at it (protocol
43, `romevi_session::entity::Take`): the whole body at a hand-over, otherwise only the parts
resources changed since that game last reported. The game writes those parts and drives on, so
a change at speed never sets the car back; reports of the older generation are dropped, so no
game sees the change undone. A door it opens or shuts is reported as told while it swings.

**Collisions between two players' vehicles are accepted as each driver's game simulates
them**: each game works out its own car against the copy of the other. At high ping the two
screens can disagree about a crash. There is no host option for this; a resource that wants
no contact (a race, a safe zone) turns collision off itself with the game's natives.

**A vehicle's plate, dirt and engine lock are the server's** (protocol 29), in its detail as
the radio is: every game puts them on its copy. The plate and the dirt start as the game's own:
the simulating game reads them back (the plate only while none is known, the dirt as it changes),
and a resource's word replaces them; a dirt reading within three seconds of a resource's is not
taken. A locked engine is kept off in what the server holds, whatever a game reports, and every
game stops it again on its copy.

**What is fitted on a vehicle is the server's**, its paint, livery and parts among it (protocol 42,
announced as `vehicle_parts`): the simulating game reads the whole list back, once it settled and when
a player changed it in one of the game's shops, and a resource's change goes over it in every game. A
reading from before a resource's change is not taken. A game that does not know this keeps to what
resources gave.

**A person's height is the server's**, in their look (protocol 39): checked against the game's own
grown-up heights, kept with the look, and given by each game to its copy, whose collision and hit
shapes the game scales with it. A hit is judged as before: the shooter's game says where it struck,
and `HIT_TOLERANCE` (2.5 m round the target's root) is far wider than a height's 20 cm.

**A vehicle's broken parts are the server's too** (protocol 34): doors off, tyres burst, windows
gone. The simulating game says what broke, and the server adds it; nothing a game says mends a
part. A repair is a resource's word and is counted, so a reading that crossed it is let go. Each
game, the simulating one included, breaks or repairs its live copy where it is: the change never
hands the simulating game a body to take up, so a moving car is not set back.

### 3.4 Explosions, projectiles, fire

A game reports that its player's grenade, rocket or destroyed vehicle exploded. The server
issues the explosion to every game in range, to be shown without harming players there, and
**computes the damage itself from distance**. That cannot be cheated. Walls count where the
server knows them: a player an occluder box or the occlusion map shields from the centre is
not hurt (decision 12,
changed 2026-12-21); on doubt the blast hits. Projectiles are flown by the thrower's game;
the others get the launch and fly their own copy, and the server's detonation point wins.
Fire is lit by the server's order and spreads in each game by itself.

### 3.5 Bringing things into the shared world

A player's game may propose that something of its own become shared: the usual case is a car
taken from traffic. **The game proposes, the server decides, and resources can refuse.** If
accepted, the server gives it an id and it is a registry entity like any other. Until phase 5
this is how an ambient car becomes visible to others.

Entities a **legacy client script** creates are seen by its own player only and are never
proposed.

### 3.6 Streets: population

The streets are **always shared**: there is no private-streets or empty-by-design mode to
choose between. How full they are is the server owner's choice, with two convars (proposed
names):

| Convar | Sets | Natives, called by the framework in every game, every frame |
| --- | --- | --- |
| `population_crowd` | Pedestrians, 0 (none) to 1.5 | `SET_PED_DENSITY_MULTIPLIER_THIS_FRAME`, `SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME` |
| `population_traffic` | Moving and parked vehicles, 0 (none) to 1.5 | `SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME`, `SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME` |

On a server the owner's value **replaces the player's own density setting** from the runtime
(VODKA's `crowd_density` and `traffic_density`), so every player's streets match. The server
sends the two values with the clock and weather; a value outside 0 to 1.5 is clamped by the
game. All four natives are in the table (`romevi-natives/data/natives.tsv`, `docs/framework/natives.md`)
but untraced; that they behave as named is checked when this is built.

The convars come first (phase 0) and the sharing last (phase 5). In between, every game fills
its streets to the same density but with its own pedestrians and cars: one player's are not
another's, and they reach others only through 3.5. In phase 5 they become registry entities:
one game simulates each, the others stop spawning there and show copies. How that is done
depends most of all on the game-network study.

### 3.7 Police and wanted level

The game's police are **off and not shared**: the framework keeps them from appearing in
every game. The wanted level is **the resources' business**: a resource decides what stars
mean and shows them on one player, some, or all, with natives. The server keeps no wanted
level of its own; the one in `Standing` (`world/fights/standing.rs`), and its spreading to nearby players,
goes.

The owner's `police` switch (off by default) keeps it so. Turned on, the framework stops holding
each game's wanted level at 0 and gives the game's own maximum back: every game then runs its own
police, which no other game sees and the server does not know. That is the owner's choice for a
server where unshared police is good enough; shared police stays a resource's business. The
`police_incidents` switch is about the game's own police life on the streets (incidents,
investigations, police that appear on their own), each game told on its own.

### 3.8 Created NPCs, objects, doors, pickups

A resource creates a ped or an object on the server; it gets an id; the server assigns the
nearest player's game to simulate it (an object without physics needs nobody) and relays its
state. Its health is the server's. Doors and gates are a state the server holds and sends to
games in range. A pickup goes to the first player whose game reports taking it, and the
server removes it for all. Map props (lamp posts, fences) are not shared as entities.

Objects of the map that players break or loot (a display case, a till) are shared as a state
only: a game reports an object near its player that turned broken or looted, named by its model
and its place; the server holds it per routing bucket (until `map_object_reset_seconds`, a
resource's reset or a restart), tells the games within 150 m and every game that comes that
near later, and each game gives its own copy the state with the game's natives. The order
carries the state only, never a place: what moved stays where each game's physics left it. The
game that reported is answered with what the server then holds; until that answer comes (at
most 10 s), an order that lacks what its player just did was decided before the report, and it
may add to the object but never puts it back under the player's eyes. Resources set,
read and reset that state and hear each change (`World.OnMapObjectChanged`).

### 3.9 Clock and weather

The game applies the order `world`, which already arrives, and holds its clock and weather to the
server's: its clock paused and set every frame from the order's time, age and speed, its weather
set every second (every 100 ms during a change). Resources set a bucket's time, its clock's
speed (protocol 26), whether it stands still and its weather (`Bucket`). The main world's
(bucket 0's) are the server's clock (30 times real time, kept in the world file) and
`world_weather`, unless the owner turns `resources_set_weather_time` on: then resources set them
as any bucket's, starting from the server's; off again, bucket 0 is the server's at once. A sky a
resource set is not saved (3.10).

### 3.10 Saving across restarts

Whether vehicles and objects survive a restart is **the resources' business** by default: a
resource saves what it cares about and creates it again. A server-side save exists only as an
**experimental feature, off by default**, which the owner will come back to; it is not
designed here.

The same holds for what resources keep on an entity (`entity:SetData`, SCRIPT-API 3.2.1): it
ends with the entity and is never saved by the server; a resource that wants it after a restart
saves it under its own key (`Storage`) and sets it again on the entity it creates.

### 3.11 A game that goes silent

A game simulates what is near its player. It may hang, load, be minimised, or lose one thing while it
still reports the rest. **The server manages that, by one rule for every shared entity that needs a
game to simulate it, whatever its kind** (`world/entities/silence.rs`):

1. A game says how each entity it simulates is at least every half second, moved or not. No word of
   an entity for 3 s (8 s after it was given, while its model may load) and it is taken away.
   A line that loses one datagram in twenty loses five such words in a row once in three
   million; one that stands still for a second is no silence.
   An overloaded server takes only some of a game's syncs, and the words may be in the others. So
   time alone does not count: the server has to have taken as many syncs of that game as it sends in
   3 s, whatever its pace, without a word of the entity, or none of its syncs at all for 3 s.
2. It goes to the game near it that would have it, with the speed it had. The silent one is passed
   over for 4 s, twice as long each time in a row, at most a minute; its late reports carry an old
   generation and are dropped. So nothing goes back and forth. Until it speaks again it is given
   nothing else either while another game is near, but for one thing now and then as a trial:
   holding nothing, it would be the first the streets are spread to.
3. With no such game it **waits**: nobody simulates it, the server keeps all of it, and its speed and
   its driver's controls are set aside. A view that names no simulator for something a game would
   simulate says so to the games; they hold their copies where they are, in the air and on the
   water too. Nothing is thrown away: the lifetimes of an abandoned entity and of the streets run
   as they always do, by who is near and not by who simulates.
4. The next game that can has the whole of it and goes on, as fast as it was.

A server that stood still itself (a suspended machine, a stalled disk) hears nobody, and the first
sync it reads after that would make every other game look silent. A round more than a second after
the last one therefore listens anew before anyone is judged; the same holds for the 2 s after which a
silent player loses their seat.

The drawing's own rule (`romevi-session/src/remote/curve.rs`: a body whose updates stopped has no
speed after 250 ms) covers the seconds until the server has spoken.

What is simulated together goes and waits together: a vehicle with the peds in it. A word about any
of them counts for all.

| What | Who simulates it | Its game goes silent, leaves or is too far | Kept while it waits |
|---|---|---|---|
| A car, bike, boat, aircraft or trailer nobody drives | The last driver's game within 200 m, else the nearest within 150 m | Another game near, else it waits | Place, all three rotations, speed and controls (set aside), health, damage, doors, lights, look, seats |
| One a ped drives | The ped's game, driver, passengers and vehicle as one | The same, all of them together | The same, and each ped's |
| One a player drives | The driver's game, always | The driver's player is there: it stands still, stays theirs and drives on with the next report. Nothing at all from the player for 2 s: the seat is given up and it is one nobody drives | The same |
| A person or an animal | The nearest game within 150 m, kept to 80 m | Another game near, else it waits, held in the air too | Place, rotation, health, armour, weapon, task and its number, look, group, limp or not |
| A loose object (pushed, thrown, falling, floating) | As a car nobody drives | Another game near, else it waits | Place, all three rotations, speed (set aside), what a resource decided |
| Something fastened to a player or an entity | Nobody: it is where its target is | Goes where the target goes, waits where it waits | What it hangs on, where and how turned |
| A frozen object, a door, a pickup | Nobody: the server's word is all there is | Nothing | Everything, as always |
| A resource's frozen or held vehicle or ped | A game, as any | The same rule; held before, during and after | The same |
| Blips, markers, areas, world pages, sounds | Nobody: they have no body | Nothing | - |
| A player's own person | Their own game, never another's | Others see them carried on, slowing, for 250 ms, then standing. Nothing from their game for 2 s: what it simulated and their seat are given up. The body stays where it was until the connection ends or is taken back | Place, health, armour, weapon, look (the server's) |
| A bullet, a rocket, a grenade in flight, an explosion | The thrower's game; the others draw their own copy of the throw | Nothing is handed over: it lives a few seconds, each copy flies on by itself, and with nobody to report the detonation there is none | Nothing |

A new kind needs nothing here: whether a game simulates an entity is `Detail::is_simulated`, and the
rule asks only that. `silence_tests.rs` runs it for every code a kind can have, so one added later is
tested by itself.

**Not known to the server: what is hitched to what.** No game reports that a trailer hangs on a car
or a car on a tow truck, and nothing hitches a copy. Each is a vehicle of its own here: near each
other they are nearly always with the same game, but nothing makes sure of it, and a new game does
not hitch them again.

## 4. The game's own network layer

The game is never updated: the build is frozen, and the framework refuses any other
(`docs/framework/GAME.md`). So learning the game's own network code is a cost paid once, not
with every update.

The native table (`romevi-natives/data/natives.tsv`) lists dozens of `NETWORK_` natives. If the build holds a working entity
synchronisation of its own, it could be used the way FiveM's OneSync uses GTA V's: the game
copies every kind of entity between games itself, and the server carries and arbitrates the
data. That would cover far more of "everything the game offers" than code written by hand.

A study of this is under way and will be written up in `docs/design/GAME-NETWORK.md`. Until
it is, this page fixes what does not depend on it and leaves open what does:

| Does not depend on the study | Depends on the study |
| --- | --- |
| The server's role: registry, relay, decisions, orders | How an entity's state is read from one game and applied in another |
| Ids issued by the server; one simulating game an entity; hand-over | The format of entity state on the wire |
| Hit rewind, the weapon table, damage and death by order | How stand-ins and copies are created (our own peds and vehicles, or the game's network clones) |
| Explosion damage computed by the server | How shared streets are done (phase 5) |
| Population convars, clock and weather, telemetry | |
| Which channel carries what (section 6) | |

## 5. What the server keeps

- **The registry.** One table for everything shared that is not a player: id (the server's,
  never a game's handle), kind, model, who created it (a resource, or a player's accepted
  proposal), the simulating player or nobody, the generation, and the last state (place,
  velocity, health, seats). Each game maps server ids to its own handles and tells the server
  nothing about handles. Resources address entities by server id; that script interface is a
  design of its own.
- **Health and alive-or-dead** for players and entities, and the armour of players and peds.
- **A short history of positions** and a numbered update, for hit rewind only.
- **The weapon table**, the clock, the weather, the population values.

That is arithmetic on a few hundred numbers: a small machine does it.

## 6. The wire: built to be optimised

A server holds **8 players for now** (`MAX_PLAYERS` in `romevi-session/src/limits.rs` stays).
Every part is still designed so that raising it later is tuning, not a rewrite:

| Principle | What it means here |
| --- | --- |
| Interest management | A game is sent only what is near its player: players, entities and events (a shot, an explosion), each kind with its own radius. Today a 96 m sphere, players only (`within_interest`); a grid of cells replaces the pair-by-pair comparison when counts grow |
| Compact binary updates | State travels as packed binary, not today's text. One update fits one datagram: the nearest and fastest-changing things first, the rest in turn |
| Deltas | A game is sent what changed since the update it last confirmed, not the whole state each time; a thing at rest costs nothing |

Which channel carries what:

| Channel | For | Carries |
| --- | --- | --- |
| **UDP** (`datagram.rs`, new binary lanes beside `MOTION`) | What needs speed; a lost one is replaced by the next | Movement, aim, vehicle state, the state of simulated entities, both directions |
| **TCP** (the push stream and `PUSH` packets: `push.rs`, `packet.rs`) | What must arrive, in order | Hits, damage, deaths, spawns, orders, explosions, entities created, deleted and handed over, seat changes, proposals |

Since protocol 17 both are one QUIC connection: "UDP" is its datagrams and "TCP" its streams,
and every host has them (the server listens on one UDP address only).

This is a new protocol version. `docs/framework/SECURITY.md`'s list "What the game sends"
grows by: the full state of its player, the state of entities the server told it to simulate,
its shots and hits, and proposals; and, to the portal instead of the server, telemetry. That
page, `docs/framework/README.md` and `docs/HOSTING.md` are updated when each part is built.

### Measuring bandwidth: the crowd test

A change to what views or syncs carry (what is sent, how often, how it is packed) quotes the
numbers of the crowd test, before and after, in its commit or pull request:
`cargo test -p romevi-server --lib app::tests::crowd -- --nocapture`. It is deterministic: the
server's own world and viewers on a clock the test turns, the games' own delta code, everyone
within 120 m of everyone (every view lists every other player), 10 s measured after 1 s. It
prints the view bytes a player is sent a second (datagram headers included), the sync bytes a
player sends, and the view fill: players listed, bytes and datagrams per view. Crowds: everyone
moving (a quarter running), half standing exactly still, half standing with a wobble (0.5 mm,
0.01 degree); "held" is whether still players are held back (`world/motion/idle.rs`). The
real-time load test (`app/tests/streets_load.rs`) measures the server's time and the streets on
top; quote it for changes to what a sync costs the server.

The numbers when still players were first held back (2026-12-17):

| Players | Crowd | Held | Out B/s/player | In B/s/player | Listed/view | B/view | Datagrams/view |
| ---: | --- | --- | ---: | ---: | ---: | ---: | ---: |
| 8 | moving | no / yes | 3,925 / 3,925 | 1,015 | 7 | 196 / 196 | 1.00 / 1.00 |
| 8 | half still | no / yes | 2,549 / 2,549 | 818 | 7 | 127 / 127 | 1.00 / 1.00 |
| 8 | half wobbling | no / yes | 3,492 / 2,818 | 953 | 7 | 175 / 141 | 1.00 / 1.00 |
| 32 | moving | no / yes | 14,347 / 14,347 | 1,014 | 31 | 717 / 717 | 1.00 / 1.00 |
| 32 | half still | no / yes | 8,262 / 8,262 | 818 | 31 | 413 / 413 | 1.00 / 1.00 |
| 32 | half wobbling | no / yes | 12,456 / 9,505 | 953 | 31 | 623 / 475 | 1.00 / 1.00 |
| 64 | moving | no / yes | 28,407 / 28,407 | 1,014 | 63 | 1,420 / 1,420 | 2.00 / 2.00 |
| 64 | half still | no / yes | 15,884 / 15,884 | 818 | 63 | 794 / 794 | 1.00 / 1.00 |
| 64 | half wobbling | no / yes | 24,551 / 18,471 | 953 | 63 | 1,228 / 924 | 2.00 / 1.30 |

A player at rest to the bit already cost two bytes a view; holding back takes a wobbling still
player from about 15 bytes a view to about 6 on average, refreshes included (a fifth to a
quarter less in these crowds). A moving player costs about 22 bytes a view to each viewer, so a
view of 63 moving players outgrows one datagram.

All of this lives in ROME VI's own code (the server and `romevi-client.dll`), not in
resources: it runs every frame and must be the same on every server. Resources set rules on
top of it through server events and calls.

## 7. Phases

Scope and order only. Each phase is playable by itself.

| Phase | Players can | What is built | May change after the game-network study |
| --- | --- | --- | --- |
| 0. See each other | See other players walk, run, aim and sit in vehicles, at the server's time of day and weather, in equally busy streets | The game sends its player's full state (`Action`, `Ride`, `Combat`); other players drawn with interpolation; clock and weather applied; the population convars; police off; telemetry | Only how stand-ins are created |
| 1. Fight | Shoot and punch each other, die and respawn | Numbered updates and position history; shot and hit reports; the hit-rewind rule and its convar; the weapon table; resource rules for weapon damage, friendly fire and safe zones; damage and death as orders; stand-ins harmless locally | No |
| 2. Drive | Share vehicles: drive, ride as a passenger, crash into each other, leave a car and find it again | The registry and ids; vehicles created by resources and proposed from traffic; the driver's game simulates; hand-over; binary entity updates on UDP with deltas; interest for entities; the script interface for entities | Yes |
| 3. Explosions, projectiles, fire | Use grenades, rockets and fire against each other; destroy vehicles | Explosions issued by the server with damage from distance; projectiles by launch and detonation; fire by order | Partly (projectiles) |
| 4. Resource-created NPCs and objects | Meet NPCs and objects that resources create | Peds with tasks, simulated by the nearest game; objects, doors, pickups | Yes |
| 5. Shared streets and scaling | See the same pedestrians and traffic; play with more players | Ambient population as registry entities; a grid for interest; raising `MAX_PLAYERS` (built: `sv_maxclients` up to 128) | Yes, most of all |

**Built.** Phase 0, as protocol 14: the game's full state (`romevi-client/src/game/local.rs`),
binary views with deltas and interest (`romevi-session/src/state/`,
`romevi-server/src/world/views/`; players enter at 250 m and leave at 275 m, pair by pair),
interpolation (`romevi-session/src/remote.rs`), stand-ins made through the game's async
creation natives (`romevi-game/src/entities/spawn/`, `romevi-client/src/game/making.rs`), clock, weather,
population convars and police off (`romevi-client/src/world/spawn/environment.rs`), and telemetry to the portal
(`romevi-client/src/platform/telemetry.rs`). The server keeps no wanted level any more. Not yet tried in
the game: see `docs/framework/README.md` and GAME.md.

Phase 1, server side: position history by the server's clock (which every view carries, so a
game's report names what it was showing), the shot packet (`fight.shot`), the hit-rewind rule
with `hit_rewind_ms`, the weapon table (`romevi-server/src/world/fights/weapons.rs`), the resources'
rules (`SetWeaponDamage`, `SetFriendlyFire`, `SetPlayerTeam`, `AddSafeZone`, `RemoveSafeZone`),
damage and death as orders on the push streams, and the events `romevi:playerDamaged` and
`romevi:playerDied` (`world/fights/`, `world/rules/fights.rs`). In the game: the orders are carried out and
the respawn resurrects (`romevi-client/src/combat/fight.rs`). The game's hit reports come from the
engine hooks (`romevi-client/src/combat/hits.rs`, unless `ROMEVI_GAME_HOOKS=0`); a game without them
reports none.

Phase 2, as protocol 15: the registry (`romevi-server/src/world/entities/`: ids from `1 << 20`,
never reused while the server runs; generations; the simulating player; seats; a grid of
128 m cells for interest; abandonment with `vehicle_abandon_seconds` and FiveM's orphan
modes), the decisions (`world/vehicles/`, with the `World` methods in `world/rules/vehicles/` and the resources' questions in `app/questions.rs`:
proposals and seats checked, put to the resources as cancellable events, checked again and
settled; hand-overs and given-up seats every 100 ms; the answers and orders on the push
streams), entities in views (`romevi-session/src/state/`
and `entity.rs`, `romevi-server/src/world/views/`: an entity at rest costs nothing, a change only
its changed parts; a view keeps to one datagram, the viewer's own vehicles first, then the
nearest weighted by how long each waited; the simulator is not sent its own motion), the
simulating game's reports in its syncs, the script interface (`romevi-server/src/resources/api/vehicle.rs`,
in `docs/HOSTING.md`), native calls naming a shared entity by id, and the game's side
(`romevi-client/src/world/vehicles/`: copies, reports, seats asked, cars proposed). Not tried in
the game yet; `docs/framework/README.md` lists what is unverified. Two differences from
section 6: creations, removals, hand-overs and seat changes do not travel as TCP events but in
the views, whose deltas are repeated until the game confirms a view that has them (on UDP
that is as reliable, and they arrive in step with the state they belong to); and the server
saves no vehicle (decision 11's experimental save is not built).

Phase 3, also protocol 15: a game claims what exploded, was launched or caught fire in it
(`blast.explosion`, `blast.projectile`, `blast.fire`; `romevi-session/src/blast.rs`); the
server checks basic sanity and the resources' rules (`SetExplosionAllowed`,
`SetExplosionDamage`, `SetProjectileAllowed`, `SetFireAllowed`, `AddNoBlastZone`), orders
the other games in range to show it (the orders `explosion` within 400 m, `projectile` near
the path, `fire` within 250 m), and computes the damage from distance with its table by
explosion type (`romevi-server/src/world/blasts/kinds.rs`; the game's own numbers, radii and damage, made by
`tools/natives/explosions.py` from the game catalog), judged at the claimer's time within the
rewind window. Fires are kept 20 s and burn a player who comes near for 6 s. Damage goes as
phase 1's orders with a `cause`; resources hear `romevi:explosion`, `romevi:projectile`,
`romevi:fire`, and can make their own (`AddExplosion`, `StartFire`, `SetPlayerOnFire`). In the
game (`romevi-client/src/combat/blasts/`): claims from the hooks, copies of projectiles from the
thrower's stand-in, the orders carried out, and the local player's explosion and fire damage
withheld for the server's.

Phase 3 with vehicles: a claim may name a shared vehicle by id, and the registry decides it
(`vehicle_claim` in `world/rules/blasts/`): only the game that simulates it may claim its
explosion or fire. The explosion makes it a wreck as that game has it, with no new generation
(`Registry::wreck_reported`), and raises `romevi:vehicleDestroyed`; a simulating game's report
that first shows it wrecked raises it too, and a wreck stays one. A vehicle's health is its
simulating game's word: the server computes no damage to vehicles (`vehicles_near` and
`damage_vehicle` in `world/rules/vehicles/` stay for the server's own word, unused). The game names the
vehicles it simulates in its claims (its copies, resolved to addresses by `combat/hits.rs`); copies
of vehicles another game simulates are vehicle copies of the hooks' policy (no damage, no fire
unless ordered, collisions kept), and a copy the server has as a wreck is wrecked by an
ordered, invisible `EXPLODE_VEHICLE` (with the hooks only).

Two decisions on phase 3's open questions. **Spread fire:** a game says when its player starts
and stops burning (`blast.burning`), and the server burns them while it lasts, blamed on
nobody; that covers fire that spread in that game and the server never saw. The server's own
exposure model stays for the fires it knows (a burn it starts runs its 6 s whatever the game
says), and `SetFireAllowed(false)` or a no-blast zone refuses the game's word too. **Hooks
off:** a game says once a session whether its hooks are on (`game.hooks`, off until said).
Without them it cannot withhold its own fire damage, so ordered fires burn its player by the
game's own damage and the server orders no burn damage to them; ordered explosions are shown
there at scale 0, so their damage stays the server's.

Causes: an explosion or a fire a game claims is checked for what set it off (`world/blasts/causes.rs`),
and `blast_claim_check` says what one that does not pass gets: `off`, `log` (the default, until it is
tried in the game) or `refuse`. What a rule finds goes to the server's log through
`Decisions::findings`, a line a player and rule now and then. A game is told that its claim was not
taken, never by which rule.

Phase 4, also protocol 15 (additive: vehicles' bytes are unchanged). Peds and objects are
registry entities (`world/entities/`) with a detail the views carry (part bit 6, which vehicles use
for their seats): a ped's weapon, relationship group, maximum health, flags (invincible, frozen,
task ended) and task with a number; an object's role (prop, door, pickup) and flags (frozen,
locked, hidden). The simulator rule extends phase 2's: a vehicle a ped drives goes with that
ped's simulator, a seated ped with its vehicle, other peds to the nearest player within 150 m,
kept within 80 m; physical props as vehicles nobody drives; frozen props, doors and pickups to
nobody. Views have radii and budgets per kind (`world/views/budget.rs`: 250/200/150 m; 40/35/25 % of a full
view). A ped's health is the server's: reports only lower it (`Registry::report`), the server's
own word (`SetEntityHealth`) raises a generation. Hits on peds and by peds (a game claims for the
peds it simulates, `fight.shot` with `shooter`) go through phase 1's `judge`, generalised to
`Fighter { id, dead, history, position }`, the ped's history kept at the server's clock from its
reports (`world/peds/`). Tasks are the resource's; the simulating game runs each number once and
says when it ended (`ped.task`). Relationship groups are a server table pushed to every game
(the order `relationships`). Pickups go through the cancellable decision flow (`Pending::Pickup`,
`world/objects/`): checked, put to resources, checked again, first taker wins, respawned or removed.
A resource's peds and objects leave when it stops; limits per resource are convars. In the game
(`world/peds/`, `world/objects/`): copies, tasks, reports, the hooks' policy extended with the peds this
game simulates (`Policy::set_simulated_peds`), door locks and pickup claims. Not done: weapons
given to peds, animations by name and adding relationship groups in the game (no usable native
traced); shared ambient population (phase 5).

Phase 4 follow-ups, decided after it was built: when a resource stops, everything it made leaves
the world, its vehicles too, unless the resource kept it by its orphan mode (`2`, set with
`SetEntityOrphanMode`; `Entity::kept`). A dead ped leaves after `ped_dead_remove_seconds` (60, 0
for ever; `Removal::Dead`), kept the same way. Doors are FiveM's door system: a resource adds a
map door by a hash it picks, the model and the place (`AddDoorToSystem`), and names it by that
hash (`DoorSystemSetDoorState`, `RemoveDoorFromSystem`); views carry the hash in the object's
detail. Copies of peds another game simulates walk after the views as stand-ins do
(`game::motion::walk`), instead of being put there each frame.

Phase 5, still protocol 15 (nothing of it had shipped). **Shared streets** (`world/streets/`, in the
server and the game): no game network layer was usable (section 4), so the streets are registry
entities like the rest, and the population is the games' own, at the owner's density. The server
gives out the map's 128 m cells: each cell within 160 m of a player in the world has one
populator, the nearest when given, kept within 240 m; games are told their cells
(the order `streets`). A game proposes what its population made in its cells (`street.propose`,
32 at most, a car with its driver) and deletes what it made in others'; the server accepts
(the order `streetAnswer`) unless it is not the game's cell (`Refusal::NotYours`, 11), a double within
2 m (`Refusal::Duplicate`, 12), out of reach or over the limits: per cell (`street_cell_peds` 12,
`street_cell_vehicles` 8, scaled by the population convars), per game (`street_player_peds` 48,
`street_player_vehicles` 32, counted over what it simulates) and 2048 in all. They are
`Origin::Street` entities: views mark them (the kind byte's high bit), the simulator rule hands
them to their cell's populator first, they leave 5 s after nobody is within 250 m (peds) or
300 m (cars), dead or wrecked after `ped_dead_remove_seconds`, and the resources hear of them only
through seats, deaths and wrecks (`GetEntityPopulationType` is 5 for them). A player who takes a
street car's wheel pulls the driver out and owns the car as one brought in. **Scaling**: the
registry indexes who simulates what (a view no longer walks every entity for it); the cells
reuse the registry's grid; `sv_maxclients` goes from `PLAYER_FLOOR` (1) up to `PLAYER_CEILING` (2048 since protocol 22;
128 when this was measured) with `MAX_PLAYERS` (8) the default, lowered only to what the portal's lease allows; every server setting is a
server.toml setting checked at start and on the console (each declared by its owner, listed in
`world::SETTINGS`). Measured
(`app/tests/streets_load.rs`, headless games over loopback TCP, release build):

| Players | Where | Syncs a second | Server time a sync | Of one core | In, a player | Out, a player | Street entities | Entities a view |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 8 | groups of 4, 600 m apart | 160 | 171 µs | 2.7 % | 7.6 KB/s | 10.5 KB/s | 251 | 126 |
| 32 | groups of 4 | 640 | 165 µs | 10.5 % | 10.0 KB/s | 14.9 KB/s | 1318 | 165 |
| 64 | groups of 4 | 1280 | 145 µs | 18.5 % | 10.0 KB/s | 14.7 KB/s | 2048 (the cap) | 128 |
| 128 | groups of 4 | 2560 | 165 µs | 42.1 % | 9.2 KB/s | 13.6 KB/s | 2048 (the cap) | 64 |
| 8 | all within 100 m | 160 | 122 µs | 2.0 % | 2.2 KB/s | 6.7 KB/s | 82 | 82 |
| 32 | all within 100 m | 640 | 89 µs | 5.7 % | 1.1 KB/s | 14.5 KB/s | 85 | 85 |
| 64 | all within 100 m | 1280 | 114 µs | 14.6 % | 0.9 KB/s | 21.5 KB/s | 88 | 87 |
| 128 | all within 100 m | 2560 | 200 µs | 51.3 % | 0.8 KB/s | 21.4 KB/s | 85 | 85 |

The time is measured inside the server's sync handler and includes waiting for the world's
lock (the test drives the games from several threads on the same 8-thread desktop CPU); the
bytes are the syncs and views on the wire (TCP; UDP carries the same bytes in datagrams), not the
push stream's events. A view is at most about one datagram (1000 bytes) of entities and lists at
most the 64 nearest players, so what a player receives levels off near 21 KB/s however many are
near; what a player sends is its own state and up to 16 reports of what its game simulates.
Limits seen: the streets' 2048 entities fill at 16 separate groups of players (more groups each
get fewer); a crowd's streets are as full as one game's population, since one game populates the
cells around it; every sync takes the one world lock, so at 128 players half a core goes to
syncs and the lock is the next ceiling.

Two limits the measuring found, fixed: a server took 64 connections at once, which is 32 players
(each has a session and a push stream), now `2 × 128 + 64`; and a view's wire carries 64 players
while the server remembered all it listed, so past 64 near players the deltas broke (the game
dropped the connection), now a view lists the 64 nearest.

Not done: interest between players is still pair by pair (at 128 players it is 16 thousand
distances a round, cheap beside the views); the game side is untried, in particular how a game
finds its own population.

Phase 5 follow-ups. **A crowd's streets are spread over its games** (`Registry::choose`): one
of the streets' own goes from its game to a game within `SIMULATE_RADIUS` that simulates at
least `SPREAD_MARGIN` (4) fewer entities and is under its `street_player_*` limit for the kind
(a car with its driver counts both), at most `SPREAD_PER_ROUND` (16) such hand-overs a round.
The margin is the hysteresis: a hand-over narrows the gap by one or two, so it never reverses
the next round. One whose simulator is gone or out of reach goes to the least-loaded game near
it (the cell's populator when as loaded, then the nearest); when every game near is at its
limit, to the nearest as before. Each game of a crowd now reports its share, not one game all
of them 16 a sync. Only populating stays with one game a cell. Finding the players near an
entity uses a grid of the players for the round instead of walking them all. **Resources can keep street
entities out** (section 3.5's "resources can refuse", for the streets): `SetStreetModelAllowed(model,
allowed)` keeps a model out while the resource runs, checked at once; and `romevi:streetEntity`
`{model, kind, position}`, cancellable, is raised for each proposal whose model is not refused,
only when a resource handles it (`Runtime::listens`). The proposals then go through the
resources' thread before they are settled, as a vehicle's proposal does; a refused car takes its
people with it and the other way round, answered `Refusal::Resource` (4), and the game deletes
what was refused.

**Hand-over and the streets' lessons** (protocol 20, not tried in the game yet). *A lost entity
goes to another game:* a game whose copy of an entity it simulates is gone (the game removed it,
or could not make it) says so once a generation (`entity.lost`); `Registry::lost` hands the
entity, with what is simulated with it (a car's peds, a seated ped's car), to nobody, and the next
round gives it to a game near it that did not lose it within `LOST_BLOCK` (30 s), so two games
never pass it back and forth; one of the streets' own that no such game can take leaves the
world, any other rests until a game may have it. A car a player drives stays with the driver's
game. *A local one stays until its copy is there:* a game no longer deletes its population in
another game's cell, nor what was refused as a double, over the limits or as another's cell, at
once: it waits until a copy of the streets' own of the same lane (a pedestrian, a car that
drives, a parked car) is made in that cell in this game, or 10 s at most, so the street does not
empty while copies load (one creation a frame). A resource's refusal still deletes at once.
*Driverless traffic is never shared:* a car proposed faster than 2 m/s with nobody of the
proposal at its wheel is refused (`Refusal::Driverless`, 14), the game never proposes one, and
one still empty and moving within 80 m of the player for 6 s is deleted in that game.
*Parked cars have their own lane:* `street_cell_parked` (16 a cell, scaled by
`population_traffic`) and `street_player_parked` (64 a game), apart from the traffic's limits,
both in settling a proposal and in spreading a crowd's simulation.

**Bounds of what a simulating game reports** (`world/entities/bounds.rs`, `world/motion.rs`). A
report is checked against what the server holds of the entity and of its game's player. A new
generation (a hand-over, a resource's change) starts the measure over, so what resources do always
counts, and a health the server's word gave is no rise. `entity_report_check`,
`vehicle_repair_from_game` and `silent_travel_check` say what one that does not pass gets; an entity
refused again and again goes through `Registry::lost`. All only log by default until they are tried
in the game. Nothing here sends a game a correction. A game that sends syncs without a pose is sent
an empty view and is in nobody's, so it needs no rule of its own.

**What a shot, a health, a model and a packet have to fit** (`world/rules/shots.rs`,
`fights/bounds.rs`, `entities/known_models.rs`, `world/budgets.rs`). A hit of a player's own is
checked against what their game shows of them, and never waits for it. Resources limit a weapon
with `Fight.SetWeaponAllowed`, `SetWeaponFireRate` and `SetWeaponRange`. A model a game brings in is
known from other players' streets (kept in the world file) or by a resource's word. Each kind of
packet has a budget. Each check has a setting that takes `off`, `log` or `refuse`, and logs by
default. A game is told that a hit was not taken, never by which of these rules.

**Ammunition** (protocol 39, `world/ammo/`, `romevi-client` `combat/ammo/`). The server holds each
player's rounds by ammunition type, the clip with the reserve, and keeps them per account in the
world file. Resources give and take rounds; the game shows them and fires at once, without asking
first. The order `ammo` carries changes, and totals only when a session starts. Rounds the game's
own world hands out are put to the resources (`Player.OnAmmoChanging`). Vehicles' weapons have no
end until a resource sets a number. Not tested in the game yet.

**The world's lock, measured and shortened.** Timing the steps of a sync at 128 players showed
the view (choosing what it carries and encoding it) took most of the time under the lock, and
waiting for the lock most of the rest; the simulator rule's search of players near each entity
and expiring were small. Now: the lock is held only to take what the view may carry
(`views::candidates`: the entities in reach, packed, and the players' poses); the view is made
after it is let go, under the viewer's own lock (`SeatLink::viewer` is an `Arc<Mutex<Viewer>>`,
taken alone or under the world's, never the other way round). An entity entry's size is counted, not
written (`entity_entry_size`), and once per entity; only the 64 players a view lists are packed;
the simulator rule's relevance checks use the round's grid of players (`Nearby`). The load
measurement now also reports the time under the lock (`Load::held`, and the console's
`status`). At 128 players, before and after (same desktop, same test): groups of 4, 238 µs a
sync and 61 % of a core, then 152 µs, 39 % and 56 µs under the lock (held 14 % of the time);
all within 100 m, 378 µs and 97 %, then 164 µs, 42 % and 31 µs under the lock (8 %). The
earlier table's lower numbers are from before the crowd's simulation was spread: each game of a
crowd now reports its share, so the server reads more reports (in, a player: 0.8 then 1.4 KB/s
in a crowd). One lock covers the world (`Hub::world`): the fight rules, the blast book, the
relationship groups and the models kept out of the streets sit in `World` with the players and
the registry; splitting the registry from the players was not clearly safe and was left.

**A resource's rules go with it.** The fight rules (weapon damage, friendly fire, teams, safe
zones) and the blast rules (explosion types, their damage, projectiles, fire, no-blast zones)
each remember the resource that set them last (`fights::Owners`); when it stops, they go back
to the defaults (`World::resource_stopped`). Rules its `onResourceStop` handler sets are not
taken; an explosion or fire it orders is.

Order: phase 0 comes first because nothing else can be seen without it. Fighting needs no
registry, since players are the only entities, and it puts decisions-as-orders in place.
Vehicles bring the registry, which phases 3 to 5 reuse.

## 8. Telemetry

Part of playing on servers. Its purpose is future anti-cheat development: knowing what real play looks
like before writing rules about it.

What is recorded, for each player:

| Data | Detail |
| --- | --- |
| Position and heading | A vector4, 10 times a second |
| Actions | Every one: shoot, aim, melee, reload, enter and exit a vehicle, interactions |
| Shots | Every shot's ray: origin and direction |
| Entity hits | Target, weapon, bone, distance |
| Damage and deaths | Given and taken |
| The server's decisions | What the server ordered on each of these, as the game received it |

How it travels:

- **ROME VI's own code in the game sends it straight to the portal**, as the signed-in
  player, in compressed batches once a minute. It does **not** pass through the server.
  Servers are untrusted (`docs/framework/SECURITY.md`, rule 2): data a server relayed could
  be forged to get a player banned.
- **Nobody turns it off** (the owner's decision of 2026-12-22): it is disclosed instead. The
  player reads what is recorded and accepts it in the launcher before their first join, and the
  hosting guide tells server owners. An owner cannot read it, redirect it or add to it. Nothing is
  recorded in the launcher's Developer mode, and nothing is sent for a server in development
  mode.
- **The portal stores it in object storage, not Postgres**, keeps it **90 days**, and deletes
  a player's telemetry with their account. **The privacy policy must say all of this** before
  it is switched on.

A batch that cannot be sent is dropped after a bounded number of tries: telemetry never
delays the game or the session.

## 9. Anti-cheat

Judging players is a program of its own, not in this repository. The server's side is built
(`guard/`, `app/guard/`): it runs that program in a process beside itself, tells it what it sees and
does, keeps the flags that come back by the owner's settings, and goes on by its own rules
when there is none. What an API action does to a player is told with it. A server records by
default and raises no flag.

What stays a rule of the server, or waits:

- **Walls**: built (`world/sight/`). The server keeps out of each game what its player cannot
  see behind the occluder boxes and the baked occlusion map, and checks a hit against them
  (`hit_cover`: `log` by default, `refuse` once the game's thin walls are checked). What is
  heard is shown through them within fixed ranges (`world/sight/loud.rs`: shots 250 m or the
  weapon's, moving engines 70 m, horns and sirens 150 m); a near voice carries its speaker's
  place; the players' and vehicles' looks follow the view (`world/views/scope.rs`). The map
  costs about 8 KB a 128 m tile of land plus 1.5 KB a 2 m layer of buildings (estimated: 60
  to 150 MB for the whole world) and `visibility_cache_mb` for the shared cache. A full
  2048-player server is estimated at one to two cores, spread over the sync handlers; not
  measured yet: `app/tests/occlusion.rs` has the timing run of a ray, for a release build.
- **Plausibility checks** beyond today's `world/motion.rs`: speed by mode and vehicle class, rate
  of fire, ammunition, a shooter's aim against their shot, an entity's speed and jumps.
- **Witness checks**: asking other players' games to confirm what one game reported.
- **Rate checks** beyond basic sanity.
- **What happens to a cheater**: reported to the portal, and banned globally, not server by
  server.

Until that program ships, a cheat can do to other players whatever a game's reports can express
within the rules above. The telemetry of section 8 is what this work is built on.

## 10. Decisions

Answered by the owner on 2026-12-13.

| # | Subject | Decision |
| --- | --- | --- |
| 1 | Players a server | 8 for now (`MAX_PLAYERS` stays). Everything designed for optimisation from the start: interest management, compact binary updates, deltas |
| 2 | Streets | Always shared. Population set by the server owner with convars (`population_crowd`, `population_traffic`, 0 to 1.5), applied by the framework in every game each frame, replacing the player's own runtime setting |
| 3 | Police | Off and not shared. Wanted level is the resources' business |
| 4 | Hit rewind | 200 ms by default; a server convar changes it |
| 5 | Walls | Built against occluder boxes and a baked occlusion map (`world/sight/`). Views leave out what a player cannot see; hits are checked (`hit_cover`) |
| 6 | Damage rules | A default weapon table; resources can set weapon damage, friendly fire and safe zones |
| 7 | Bringing things into the shared world | The player's game proposes, the server decides, resources can refuse |
| 8 | Cheaters | Reported to the portal, global ban; part of anti-cheat, later |
| 9 | Server machine | Small, with no game on it. No referee machines |
| 10 | Channels | UDP for what needs speed (movement, aim, vehicle state); TCP for what must arrive (hits, damage, deaths, spawns, orders) |
| 11 | Saving across restarts | The resources' business. A server-side save only as an experimental, off-by-default feature, to come back to |
| 12 | Explosion damage | Computed by the server from distance; a player an occluder box shields is not hurt (changed 2026-12-21) |
| 13 | Vehicle collisions | Each driver's game simulates its own car. A resource can turn collision off with natives; no host option |
| 14 | The game's own network layer | The build is frozen, so studying it is a one-time cost. Its use for entity sync depends on `docs/design/GAME-NETWORK.md` |
| 15 | Legacy client scripts | May create entities only their own player sees, never shared |
| | Anti-cheat | Not developed now (section 9) |
| | Telemetry | From the game straight to the portal; nobody turns it off, it is disclosed; object storage, 90 days, deleted with the account (section 8) |
