# ROME VI framework

The in-game half of ROME VI: the DLL the game runtime loads to put players online. It can also be
loaded into another game runtime as a mod, and then hosts itself (`docs/design/ROMEVI-MOD.md`).

It lives in this repository because it is built from the same crates as the server: the session
protocol, the Lua runtime and voice. One commit changes both ends, and `cargo test
--workspace` checks them together.

| Crate | Builds | What it does |
| --- | --- | --- |
| `crates/romevi-client` | `romevi_client.dll`, shipped as `romevi-client.dll` | Attaches to the runtime, talks to the launcher, joins the server, carries out the server's orders (spawns, natives, pages, in-game functions), draws the in-game UI, and lets the player sprint indoors (`world/indoors.rs`). |
| `crates/romevi-game` | library | What the framework knows about the game: the supported build, its script natives, the framework's script thread, the frame driver, the local player, the hooks on damage, explosions, fires, projectiles and shots. |
| `crates/romevi-prompts` | library | The key prompts, with no game: the framework's copy of the game's icon movie (a key cap for every key, PlayStation symbols, live icons), the bindings file read as the launcher writes it, and which key each pad button shows in menus, on foot and in vehicles. |
| `crates/romevi-abi` | library | The runtime's side of the contract: the host table, registers and UI frames, byte for byte. |
| `crates/romevi-script-plugin` | `romevi-lua.dll` | The Lua runtime of in-game functions (C ABI 4, `include/romevi_script.h`). The framework loads it when the server first sends an in-game function (`crates/romevi-client/src/ingame/scripts.rs`, `ingame/mailbox.rs`). |
| `crates/romevi-nui` | `romevi-nui.exe` (feature `engine`; `media` adds sound and video), library | The pages (NUI) of the server's resources: a browser engine (Servo) in a program beside the game, started locked down (`romevi-nui/src/launch/`), what its pages may load (`web.rs`), the picture it shares with the game, and the level of their sound. |

`GAME.md` describes the game build and every address the framework uses; `natives.md` lists the
script natives. `tools/framework-re` holds the scripts used to study the previous, source-less DLL.

## How a game session starts

1. The player picks a server in the launcher.
2. The launcher starts the game with the runtime, this DLL (`ROMEVI_CLIENT_DLL`), the server
   (`ROMEVI_SERVER`, as `host:port`) and a private pipe back to itself (`ROMEVI_LAUNCHER_PIPE`,
   `ROMEVI_LAUNCHER_SECRET`). When it started the anti-cheat beside the game, a separate program, it also
   names the pipe on which the DLL answers that (`ROMEVI_GUARD_PIPE`,
   `crates/romevi-client/src/platform/guard.rs`); without it the game runs the same.
3. The runtime calls `romevi_storage_context_v1` with the save scope, then `romevi_attach_host_v1`
   before the game starts. The DLL checks it knows this game build, fills in the settings the
   launcher left out and installs its frame driver.
4. Once the player is in the world, the DLL starts its own script thread and asks the launcher to
   join the server (`{"op":"join","address":…,"role":…,"protocol":…}`, `protocol` being the
   build's `romevi_session::VERSION`: a launcher refuses a server on another protocol with words
   for the player). The launcher signs the player in and opens the server's lease; the DLL joins
   with the ticket and lease it gets back, and with the server's key (`Joined.key`, 64 hex, the
   key the portal lists): it connects only to a server that proves that key. Without a key (an
   older launcher) it joins only a server on this PC, and otherwise says "Update the ROME VI
   launcher to join this server."
5. Once the player is in control for 2 seconds, the DLL ends every game script but its own, every
   frame: the game's story never runs online (free roam, see GAME.md). When nothing is left to
   end, it reports free roam to the server, which only then puts the player in its world.
6. While playing, the DLL pings the launcher every 2 seconds. When the launcher closes, the player
   leaves the server: online play needs the launcher open.

## Push stream

One QUIC connection to the server's UDP port carries a session (protocol 20; the messages in
`romevi-session`, the connection in `romevi-link/src/connection/`, over `romevi-quic`). It is
encrypted, and the game checks the server's certificate against the key the launcher gave before
anything is sent. Its streams and datagrams:

- **The control stream.** The session thread asks and the server answers: `JOIN` or `RESUME`,
  then the roster (`POLL`), the list of running resources, and packets (`PUSH`), the answer to a
  spawn among them.
- **The files stream** (`FILES`, opened by the `romevi-files` thread). The pages' files (`UI`
  for a page's index, `BLOB` for a piece of a file, at most 256 KiB), one request at a time.
  Both ends send its bytes after those of every other stream, so a page being downloaded never
  holds up a request, a push or a view; see [Pages (NUI)](#pages-nui).
- **Datagrams.** Every 50 ms the session thread sends the player's state (a sync) and gets back
  the players near them (a view, in up to nine datagrams, see [Other players](#other-players)).
  A lost one is not sent again: the next sync and view replace it.
- **The push stream** (`LISTEN`, opened right after the join and again after the seat is taken
  back). The server sends the player what it has for it the moment it has it: packets (`DATA`),
  its typed orders (`romevi-session/src/order/`) among them. Between two synchronisations the
  session thread waits on that stream instead of sleeping, so an order or a page message is handled as soon as it
  arrives, not at the next poll. On a local server an order reaches the game in about
  0.3 ms; the frame tick then acts on it at its next frame.
- **Voice**, when the server has it and the player has it on in the launcher, as datagrams of
  the same connection (lane 2): the game sends 40 ms Opus frames of the player's speech while
  they talk, and plays the frames the server hands on, each placed where its speaker stands.
  The voice's settings thread asks the launcher for the player's voice settings every second.

The connection says by itself that it is alive (every 2 seconds), and ends after 5 seconds
without an answer. The server closes it with a code when it removes the player (kicked 1,
banned 2, the story 3, the launcher lease ended 4, the seat taken back elsewhere 5, the server
stopping 6, too many connections 7): the game knows why at once, with no request of its own.

The push and files streams end when the seat is taken back on another connection or freed; the
game opens them again (at most once a second). Nothing on it is asked for, so a server cannot make the game
send anything by pushing.

`ROMEVI_KEYLOGFILE` set to a path makes the game (and the server) write the connection's TLS
secrets there, for a packet capture tool; the log warns when it is on. Never set it while
playing for real: anyone with that file can read the traffic.

### Losing the connection

When the session's connection drops, the game does not leave at once. For 60 seconds
(`romevi_session::RECONNECT_WINDOW`) the session thread tries to get back on, once a second, and a
notice over the game says "Connection to the server lost" and "Reconnecting… 42 s", counting the
seconds left (`romevi-client/src/net/reconnect.rs`). The framework draws that notice itself, a
dimmed panel in the middle of the frame with its text drawn by the system's font
(`pages/notice.rs`, `pages/compose/`): it shows when the server has no pages and when the pages'
host is down.

The notice and its time do not hang on the session thread. The thread says when something of the
server's came; the game's frame looks (`platform/server_watch.rs`, `net::reconnect::follow`), and
after 8 seconds of silence (`SILENT_AFTER`) the connection counts as lost, whatever the thread
does: waits on a server that is gone, hangs, or has ended. Time in which the game itself stood
still (a load) does not count. A thread that fails (a panic) leaves the session offline with a
reason.

Requests on the control stream stay in step (`romevi-link`, `connection/exchange.rs`): an answer
that comes after its 5 seconds is read and dropped before the next request goes, so it is never
taken for that one's. A server that lets two waits pass, or a control stream that ended, counts as
a lost connection.

1. It first takes its seat back with the session's token (`RESUME`): the same player id, and
   resources hear `Player.OnLeft(…, 'reconnected')` then `Player.OnJoining`. The server keeps a
   dropped seat for the same 60 seconds (its grace time is the game's window), so this works for
   as long as the game tries.
2. A seat whose launcher lease ended is freed at once (the network outage that dropped the game
   usually ended the launcher's lease too), and a restarted server has no seats: the server
   answers the token as unknown. The game then asks the launcher to join again (a new sign-in
   ticket and lease, the same profile), joins as a new player, and gives the old lease back.
   A server that proves another key than the one the game joined with (it moved, or lost its
   key) is joined the same way, with the key the launcher gets from the portal now; if that is
   not the server's key either, the game stops with "This server's identity does not match what
   the ROME VI portal lists. ...".
3. Back on, the notice goes, the seat starts outside the world again (free roam is reported
   anew), and the resources' pages and in-game functions start afresh. A kick, a ban, a server of another protocol version or
   the launcher closing end the tries at once.
4. Nobody comes on a server while the ROME VI portal cannot be reached, back on a seat neither.
   Before each try to come back the game asks the launcher (`{"op":"portal"}`). When the launcher says the portal cannot be reached (the
   refusal's code `portal_unreachable`, with `offline: true` when it found the player's own
   connection down; or its words, for launchers without the code), the game does not try: the
   notice stays and it asks again a second later. A launcher that does not answer within 10
   seconds, or an older one that does not know the question, does not hold the seat back.

The first join waits the same way: when the launcher says that the server did not answer it
(`server_silent`), the game asks it again every second for up to 60 seconds, saying "Connecting to
the server…", before it gives up with the launcher's words.

When the 60 seconds are over without getting back on, the game leaves the server as below with
"The connection to the server was lost." If a try is still under way 10 seconds after the window (a
join the launcher is slow to answer), the game's frame leaves all the same; it does not wait for a
session thread that is not trying. When the portal
could not be reached at the last try, it says so instead: "The ROME VI portal cannot be reached,
so the game could not join again.", or "Your internet connection is down, so the game could not
get back on the server."

**The build's protocol.** `romevi-client.dll` keeps the bytes
`ROMEVI-SESSION-PROTOCOL=<VERSION>;` in its data (`romevi_session::mark`, kept by a `#[used]`
static in `attach/exports.rs`). The launcher reads them from the file before it starts the
game, compares them with the protocol the server tells in its public answer, and says before
the start that a server of another protocol cannot be joined. A build without the mark (older
ones) is of an unknown protocol to the launcher, which then learns it from the join's
`protocol`. There is no negotiation: a game and a server talk only on equal protocols.

There is no single player and no in-game server browser: the game only ever starts into a server.
A game that is not on its server (the join failed, or the server or the launcher was lost for
good) does not go on alone: at its next frame it tells the launcher why
(`{"op":"offline","reason":…}`, the game's last request on the pipe), which shows it, and closes
with exit code 69 (`romevi-client/src/platform/fatal.rs`).

As a mod in another launcher's game it goes back to single player instead
(`frame/switch/dropped.rs`): the cover goes up with the reason, the game asks the launcher
(`{"op":"server-lost","reason":…}`), and the launcher answers with the order to leave, as when the
player leaves. The reason stays before the player for at least 4 seconds, and the overlay says it
once more in single player. When the launcher is gone, or too old for the request, the game closes
as above after those seconds.

The launcher shows the real connection: the game's `switch` request, once a second and from a
thread of its own, says `connection` (`connecting`, `connected` or `lost`) and, while it is lost,
`seconds_left`.

The server owns the session: it orders, the game carries out and answers, and the game never
asks the server to run anything. A server is not trusted with the player's computer. Both
rules, and where each is enforced, are in [SECURITY.md](SECURITY.md).

## The frame

The session thread talks to the server; the game's main thread acts, once a frame, in the order
`romevi-client/src/frame/schedule.rs` gives (pinned, so a change of it is seen in review):

1. It reads what it needs of the session under one lock (`Session::frame_view`: the status, its
   own player's id, whether it is in the world, the shared entities and the other players), so
   every step of the frame sees the same session. It keeps the notice
   of a lost connection. Offline, or not back within the reconnect window, the game leaves the
   server.
2. Its own player (`game/local.rs`), the key prompts' vehicle, the state the next sync sends, and
   free roam.
3. The server's orders for the player and the world's time and weather (`world/spawn/`), the
   map's places, the natives the server asked for (`natives/`) and in-game functions
   (`ingame/scripts.rs`).
4. The shared world, in this order: the game's population read from its pools, the streets, the
   vehicles, the peds, the objects, then the other players as stand-ins, then sprinting indoors.
5. Resources' interactions, menus and notices (`gameui/`).
6. The local player's hits, then the fight's and the blasts' orders, inside the game hooks' policy
   (`combat/`), and last the frame's telemetry.

## Orders for the player

`player:Spawn(position, heading)` and `player:SetPosition(position)` on the server reach the game
as the orders `spawn` (a place, a heading and a one-time token) and `teleport`
(`romevi-client/src/world/spawn/`). The frame tick puts the player's ped there with the game's
natives; for a spawn the session thread then answers with the packet `spawned` and the token,
and only then does the server show the player. An order that arrives before the player has a ped waits
for the next frame.

## Other players

Each frame the DLL reads its own player with the game's natives (`romevi-client/src/game/local.rs`):
position and heading, velocity, gait (still, walk, run, sprint), what they are doing (jumping,
falling, swimming, ragdoll, dead, aiming, shooting, in melee, reloading, climbing), their
character's model, the vehicle and seat they are in (with the vehicle's model, place, rotation
and velocity), the weapon in hand, health and its maximum, and where they aim (50 m along the
gameplay camera). Armour is not sent: this build has no native that reads it.

The session thread sends that state every 25 ms (as the server says; 50 ms to one that does not) and
gets back a view: the players within 250 m
(they stay in it until 275 m), nearest first, each with their state as the server keeps it.
Both are packed binary (`romevi-session/src/state/`): positions as floats, headings in
65 536ths of a turn, velocities in centimetres a second, and everything else only when it
changed since a sample the other side confirmed. A player standing still costs two bytes in a
view. A view carries the server's clock; the game shows the others 30 to 250 ms behind it (vehicles 50 ms less), as
their connection needs, interpolated between views and extrapolated at most 250 ms when one is
late (`romevi-session/src/remote.rs`). Views are read as they arrive, not only at the next sync.
Once a minute `framework.log` says how each is drawn: `playback delay: player 4 116 ms (a sample
every 50 ms, up to 55 ms late)`. `GET_ENTITY_HEADING` and `SET_ENTITY_HEADING` count radians.

Each player in the view gets a **stand-in** in this game (`romevi-client/src/world/others/`): a ped
of their model (the story player's when it does not load), made when they come into range and
deleted when they leave it. The game has no `CREATE_PED`; stand-ins are made through the async
creation natives the game's own scripts use (`romevi-game/src/entities/spawn/`, the recipe vicehook
found, see [GAME.md](GAME.md#making-peds-and-vehicles)). A stand-in is the framework's: a
mission entity that ignores the world's events, keeps its task, does not ragdoll and is
invincible, so the local game does not hurt it on its own. It is held to where its player is
every frame while its legs walk or run there (aiming, when its player aims); more than 6 m off it
is put there at once. A player in a
shared vehicle sits in this game's copy of it ([Vehicles](#vehicles)). A player who drives a
vehicle that is not shared (one the server refused, or while it decides) gets a private copy of
it that follows them, and their passengers sit in that. `ROMEVI_COOP_GUEST_ACTORS=0` turns
stand-ins off.

A stand-in looks after itself:

- **Its model.** The first pose a game gets of a player who just spawned is the server's spawn
  pose. It carries the model of that player's last sample (none before their first), so a
  respawn does not change how the others see them. A new stand-in waits up to 60 frames for a
  sample that names its player's model before it falls back to the story player's. When its
  player's model changes, the new model is loaded first and the stand-in is then made again
  with it; until then the old ped stays. A model that has not loaded after 300 frames is left
  alone for 300 frames, and the log says so once.
- **Put in place.** Once it is made and on foot, it is put at its player's place and heading
  once before it is walked: a made ped lands on whatever ground it finds, sometimes below.
  `own` also makes it visible and resets its alpha.
- **Made again when gone.** A stand-in whose ped was in the game and no longer is (cleaned up,
  swept, removed by anything) is noticed on the next frame, rests 30 frames and is made again.
  The same goes for a car copy that a stand-in drives. A ped that never was a live entity of
  the game is not made again: the log says so once, and its check line shows it.
- **The log** (`framework.log`). Each making has its own number, so making lines come again for
  a new making: `stand-in of player 3 (making 2): making it (model …) at [x, y, z]`, then `…: it
  is in the game (…)`. A removal says why: `stand-in of player 3 (making 1): removed (no longer
  in the server's view)` or `(not in the server's world)`. A stand-in that left the game says
  `stand-in of player 3: it is gone from the game (made 1 times so far); making it again`.
  A model change says `…: its player's model is … now (it was made as …); making it again with
  it`. Ten seconds after a stand-in is made, and then once a minute, a check line says what the
  game has of it:
  `stand-in of player 3 check: wanted [x, y, z], is at [x, y, z] (d m), d m from this player;
  valid yes; in the ped census yes, population type 7; mission entity yes; visible yes; on
  screen yes; alpha 255; health 200; outfit XXXXXXXX; last told: walk; newest sample of its
  player 120 ms old; making 1`. A `census check:` line for the stand-in comes with it.
- **Views.** Once a minute the log counts the server's views:
  `views: N taken in the last minute, M could not be read; K players and E entities listed`.
  When more than 40 in a row cannot be read, it warns once: `the server's views cannot be read
  (41 in a row): other players stand still`. It says when they can be read again.

## Vehicles

Vehicles are shared (phase 2): the server keeps a registry of them and decides who sits where
and which game simulates each; the games simulate and show (`romevi-server/src/world/entities/`,
`world/vehicles/`, `world/rules/vehicles/`). The DLL's side is `romevi-client/src/world/vehicles/`:

- **Copies.** The views list the shared vehicles near the player (250 m in, 275 m out, as for
  players), as entities with a server id (from 1 048 576), a model, a body (position,
  rotation, velocity, engine and body health, engine, lights, siren and wrecked flags), the
  player whose game simulates it, a generation, and who sits in which seat. Each gets a copy in
  this game, made with the same async creation as stand-ins. A copy this game does not simulate
  is put where the views have it each frame (interpolated 100 ms behind, as players are) and is
  invincible here; with the game hooks it is also a vehicle copy of the hooks' policy, which
  withholds damage and fire on it unless ordered (it still hits what it runs into). Its health
  and wreck are its simulating game's word, from that game's reports: once the server has it
  as a wreck, the copy is wrecked too (with the hooks, by `EXPLODE_VEHICLE`, unheard and
  unseen, run as an order). Only what changed travels: a vehicle at rest costs nothing in a view, and a
  view keeps to about one datagram of entities, sending first the vehicles this player drives or simulates, then
  the nearest; what did not fit comes in the next views.
- **Simulating.** The game of the vehicle's driver simulates it; when the driver gets out it
  keeps it until they are 200 m from it or gone, then the nearest player within 150 m takes it.
  The simulating game's copy is left to the game's physics, and its state goes with each sync
  (only the vehicles that changed since the server confirmed a sync, at most 16). Each
  hand-over, and each change a resource makes, raises the generation; the simulating game takes
  the server's state up once when it sees a new one, and the server drops reports of an older
  one.
- **Bringing a car in.** At the wheel of a car that is not shared (one from traffic), the game
  proposes it (`vehicle.propose`: model, state, the driver's seat). The server, and the
  resources through their `Vehicle.OnProposed` hook, decide; the order `proposal`
  `{reference, entity, code}` answers. Accepted, the car itself becomes the shared vehicle
  (this game simulates it); refused, it stays the player's own, is not proposed again, and the
  others see it as before shared vehicles (a private copy each).
- **Seats.** Getting into a shared vehicle, or moving to another seat, is asked
  (`vehicle.seat`); the order `seat` `{entity, seat, granted, code}` answers. Refused, the player
  is stopped (`CLEAR_PED_TASKS`) or taken out (`TASK_LEAVE_VEHICLE`). Out of the vehicle the
  server still seats them in for half a second, the game says so (`vehicle.leave`); the server
  also gives the seat up on its own when the player's state shows them in no vehicle for a
  second (after 5 seconds of grace from the grant). The order `seatOrder` `{entity, seat}`, sent
  when a resource calls `player:PutInVehicle(vehicle, seat)` or `player:LeaveVehicle()`, puts the
  player in that seat, or out when `seat` is null.
- **Natives.** A resource's native call (`player.Native.<Domain>.<NAME>(...)`) may name a shared
  vehicle (a `Vehicle` object, sent as its id); the game runs it on its copy
  (`romevi_session::native_args::resolve_handles`), and refuses the call when it has none.
- **Collisions** are the game's: copies collide with each other and with the local player.
  Resources turn that off per vehicle with the native `_SET_ENTITY_GHOSTED`, in each player's game
  (`player.Native.Entity._SET_ENTITY_GHOSTED(vehicle, true)`; see HOSTING.md).

Refusal codes: 1 no such vehicle, 2 seat taken, 3 locked, 4 a resource refused, 5 too many
vehicles (4 brought in per player, 4096 in all), 6 not in the world, 7 too far (10 m), 8 no
such seat (or a proposal not for the driver's seat), 9 the resources were busy, 10 not a valid
state.

Not tried in the game yet: making and placing copies, `GET_VEHICLE_PED_IS_ENTERING` and
`GET_SEAT_PED_IS_TRYING_TO_ENTER` for the seat asked, stopping or removing a refused player,
reading a simulated vehicle's state, `_SET_ENTITY_GHOSTED`, and wrecking a copy with
`EXPLODE_VEHICLE` (whether it wrecks a copy the hooks keep from harm, and does no harm
around it). Copies are placed with their
heading only (pitch and roll come from the game's physics).

## Peds and objects

Phase 4 (`romevi-client/src/world/peds/`, `world/objects/`; the server's `world/peds/`, `world/objects/`).
Resources create shared peds and objects on the server; views carry them like vehicles, with a
detail part each (a ped's weapon, relationship group, maximum health, flags and task with its
number; an object's role, prop, door or pickup, flags: frozen, locked, hidden, and a door's hash
in the door system).

- **Peds.** Every listed ped gets a copy (the game's ped creation, as for stand-ins). A copy
  this game does not simulate moves as a player's stand-in does (`game::motion::walk`): held to
  where the views have it, interpolated, its legs moved by `TASK_GO_STRAIGHT_TO_COORD` at the gait
  its speed gives (walk below 2.5 m/s, run below 5, sprint above), a new task at most every
  250 ms; it is put there at once when more than 6 m off, dead or frozen. It keeps its task, does not ragdoll, is
  invincible, blocks the world's events, and is a stand-in of the hooks' policy; it dies when
  the server says so.
  A ped this game simulates takes the server's state up on a new generation (place, health,
  armour), starts each new task number once (`TASK_STAND_STILL`, `TASK_WANDER_STANDARD`,
  `TASK_GO_TO_COORD_ANY_MEANS`, `TASK_FOLLOW_TO_OFFSET_OF_ENTITY`, `TASK_ENTER_VEHICLE`,
  `TASK_LEAVE_VEHICLE`, `TASK_COMBAT_PED`, and `PLAY_ENTITY_SCRIPTED_ANIM` for an animation
  once its dictionary is loaded; a target out of this game's reach waits), says when a go-to,
  getting in, getting out or an animation ended (`ped.task`), and reports position, heading,
  velocity, health and death. Weapon (given with the game's give task,
  `VI_GIVE_ITEM_TO_PED_ASYNC` through `romevi-game/src/entities/spawn/`, then
  `SET_CURRENT_PED_WEAPON`), group (`SET_PED_RELATIONSHIP_GROUP_HASH`), maximum health and
  freezing are applied to every copy; the server's relationship table (the order `relationships`) with `SET_RELATIONSHIP_BETWEEN_GROUPS`.
  A ped seated by the server is put in the vehicle's copy (`SET_PED_INTO_VEHICLE`).
- **Hits.** The hooks' policy knows the peds this game simulates: the local player's damage to
  one, and one's damage to the local player, a stand-in or another shared ped, is blocked and
  claimed (`crate::combat::hits`); a ped's claim goes out as `fight.shot` with `shooter`, from where the
  ped was. A `damage` order whose target is a ped's id sets that ped's health here, or kills it.
- **Objects.** A prop's copy is made with the game's object creation (`VI_CREATE_OBJECT_ASYNC`
  through `romevi-game/src/entities/spawn/`, as stand-ins are); a physical one this game simulates is
  reported, the others are put where the views have them. A door is the door system's: views
  carry the server's hash for it (of its resource's name and the name the resource gave it in
  `Door.Add(name, model, position)`) beside its model and place. This build has no door system
  of its own, so the game finds the door by model and place (`GET_CLOSEST_OBJECT_OF_TYPE`, then `_GET_DOOR_FROM_ENTITY`; a 32-bit model may
  be the game's own hash for a map door, `_GET_DOOR_FROM_HASH`; see
  [NATIVES-TRACED.md](../design/NATIVES-TRACED.md)) and applies its lock with
  `_SET_DOOR_LOCK_STATE`. A pickup in reach (1.5 m, on foot, alive)
  is claimed (`pickup.take`, again after 2 s without an answer); the order `pickup`
  `{entity, granted, code}` answers; a taken one is hidden (`SET_ENTITY_VISIBLE`,
  `SET_ENTITY_COLLISION`).
- **Reports.** Vehicles, peds and props this game simulates share a sync's 16 reports; when
  there are more, they take turns.

Not tried in the game yet: any of it. In particular: making ped copies and object copies
(the object's cells are those vicehook made objects with), ped copies walking after the views
(`TASK_GO_STRAIGHT_TO_COORD`, `SET_PED_KEEP_TASK`, `SET_PED_CAN_RAGDOLL` on them), the tasks'
natives and their arguments, whether a simulated ped's
fights reach the hooks as damage with the ped as inflictor, `GET_ENTITY_HEALTH` on peds, weapons
(the give request is the one vicehook gave weapons with; the key is a `WEAPONSPEC_` name's hash,
and a weapon taken away stays with the copies), animations (the block
`PLAY_ENTITY_SCRIPTED_ANIM` takes is mapped from the code: dictionary and secondary bit sure, the
clip, blends and flags less so; see
[NATIVES-TRACED.md](../design/NATIVES-TRACED.md#the-animation-block)), relationship groups
(`ADD_RELATIONSHIP_GROUP` takes its name as a number in the table, so groups are not added; the
table is applied between groups the game has), doors (traced, untried; see
[NATIVES-TRACED.md](../design/NATIVES-TRACED.md#what-the-game-must-confirm)), and
hiding pickups.

## Shared streets

Phase 5 (`romevi-client/src/world/streets/`, `game/census.rs`; `romevi-game/src/entities/pools.rs`; the server's
`world/streets/`). The game's own population fills the streets, and the server shares it: two
players together see one crowd.

- **Settings.** `street_cell_peds 0` with `street_cell_vehicles 0` turns sharing off, whatever a
  routing bucket says: each game's population is its own. A routing bucket whose population a
  resource turned off is empty: its games are told so (`empty`), set every density to 0, and
  sweep away what their own population made.
- **Cells.** The server tells each game the 128 m cells it populates (the order `streets`
  `{on, empty, size, cells, peds, vehicles}`), whenever they change. Until it does, or with `on`
  false, the game's population is its own.
- **Finding the population.** Every 250 ms the framework reads the game's vehicle and ped pools
  directly (the census: guarded reads, no native, no game lock). Each entity's kind byte and own
  handle are checked against its slot, and the census is refused, and logged once, when the
  slots marked live differ from the pool's count, when the count changed while read, or when most
  slots fail their checks. Only the game's ambient population is dealt with: population types 2
  to 5, two censuses in a row, never the player's ped, car or last car, the cars the player
  kept, any copy or stand-in (by address), nor what `IS_ENTITY_A_MISSION_ENTITY` says a script
  owns. An entity's script value is made the way the game's natives make one, under the native
  lock, and kept only when it names the same entity back. Nothing probes the world with
  `GET_CLOSEST_*`.
- **Proposals.** What is in the game's own cells, within 140 m, is proposed (`street.propose`,
  at most 32 a packet, nearest first): kind, model, place, rotation, velocity, health. Parked and
  empty cars are proposed like any other; a car with nobody in it, its engine off and at rest
  carries `status::PARKED`, which the game that simulates it keeps while that holds. A car comes
  with every seat's occupant (`GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS`, `GET_PED_IN_VEHICLE_SEAT`
  per seat, each occupant found in the census), each naming the car's reference and its seat; a
  car someone not of the population sits in is left alone. A car nobody sits in that moves
  faster than 2 m/s is never proposed (the game's traffic before it got its driver; the server
  refuses one as driverless, 14); one still so within 80 m of the player for 6 s in a row is
  deleted (`streets/ghosts.rs`). What is in another game's cell waits for its copy
  (`streets/cover.rs`): it is deleted once a copy of the streets' own of the same lane (a
  pedestrian, a car that drives, a parked car) is made in that cell in this game, or after 10 s,
  so the street does not empty while the copies load. The order `streetAnswer` `{accepted:
  [[reference, entity]], refused: [[reference, code]]}` answers: an accepted one becomes the copy
  of the shared entity once the views list it (`vehicles::adopt`, `peds::adopt`, before the
  frame's copies are made); one refused by a resource (4) is deleted at once; one refused as a
  double (12), as another game's (11) or over the limits (5) waits for a copy as above (someone in
  a car with the car); one refused otherwise stays the game's own and is not proposed for 30 s.
  Someone in a car is refused as the car was. What the census no longer finds is forgotten.
- **Limits.** Someone in a car counts with the car: a cell's and a game's pedestrian limits
  count pedestrians on foot only; the server's limit (half the world's entities) counts all.
  Parked cars have their own (`street_cell_parked`, `street_player_parked`), apart from the cars
  that drive.
- **Lost copies.** A copy of a shared vehicle or ped this game simulates that the game removed
  (`DOES_ENTITY_EXIST` false), or could not make, is made again, and the server is told once a
  generation (`entity.lost`): it hands the entity to another game near it, never back to one that
  lost it within 30 s, and one of the streets' own that no other game can take leaves the world.
  The log says `gone from this game, which simulated it`.
- **Deleting.** Every deletion is checked at a census a second later: one still there is made
  the framework's (`SET_ENTITY_AS_MISSION_ENTITY`) and deleted again; one still there after that
  is left alone. The log counts each outcome.
- **Nothing being made is swept.** While a stand-in, a car copy of a stand-in or a copy of a
  shared ped or vehicle is being made (its model loading or its creation running), the game may
  already have its entity, and it is not the framework's yet. Nothing within 5 m of such a
  place (over the ground) is proposed, deleted or swept. A deletion found at its check to be
  the framework's own by then (its address is a stand-in's or copy's, or it is near something
  being made) is dropped and not deleted again. The log counts it as `spared as the framework's
  own`.
- **Spread.** Where players stand together, the server hands street entities from the game
  that proposed them to the others of the crowd, to even out what each simulates; a game takes
  one up as it takes any hand-over (a new generation naming it the simulator).
- **Appearance.** A proposal carries how the entity looks, as far as natives in the table read
  it (`Ambient::appearance`): a pedestrian's outfit (`_GET_EQUIPPED_OUTFIT_FOR_PED`), a car's
  dirt (`GET_VEHICLE_DIRT_LEVEL`). The server keeps what each kind has (dirt 0 to 15). A game
  asks for the appearance of each copy of the streets' own it makes (`street.appearance`, at
  most 64 ids; the order `appearances` `{looks: [[entity, outfit, dirt]]}` answers, for the
  streets' own of the asker's routing bucket only), and gives it to the copy once
  (`_SET_PRESET_OUTFIT_FOR_PED`, `SET_VEHICLE_DIRT_LEVEL`). By disassembly, the outfit setter
  looks the outfit up and refuses one the game does not know (it returns false and changes
  nothing), and every one of these natives checks its entity. A
  car's colours, livery and parts are not in it: the game that simulates the car says them
  (`vehicle.parts`, [ARCHITECTURE](../design/ARCHITECTURE.md)). A pedestrian's other looks stay each
  game's own.
- **Views** mark the streets' own (the kind byte's high bit, `entity::STREET`; `Shared::street`).
  A street car's driver this game simulates is told `TASK_VEHICLE_DRIVE_WANDER` once a
  generation; a pedestrian it simulates gets the server's task, wander.

- **Refused at the source** (an experiment, off by default). With the developer switch
  `ROMEVI_POPULATION_AT_SOURCE` set before the game starts, the game's own population creators
  are patched (`romevi_game::hooks::population`) and the streets hand them a rule each tick
  (`streets/source.rs`): `observe` only counts what the game makes and checks the peds' fields;
  `empty` also has the game not make its own pedestrians or cars (types 2 to 5 and 2 to 3) in an
  empty routing bucket or at a density of 0; `cells` also not in cells another game populates.
  Not in the world, nothing is refused. Everything above runs as without it; a
  `population at source (MODE): ...` line every minute compares its counts with the streets'
  deletions.

Verified without the game: the pool, entity, seat-component and native-lock layouts by
disassembly of the supported build (`GAME.md`, "The entity pools and seats" and "The native
lock"); the census's self-checks, the seat lookup and the lock rule by unit tests over fake
memory; the server's handling of settings, empty buckets, every seat, parked cars and limits by
its tests, and its cost with car parks and full cars by the load test; the appearance kept
per kind and answered per bucket by tests.

To be confirmed in the game: the `census:` diagnostic in `framework.log` (pool counts, the
population types the game uses, seat components, memory against `GET_ENTITY_COORDS` and
`GET_PED_IN_VEHICLE_SEAT`); that types 2 to 5 are the population and nothing a script made; that
the ped pool the seats name is the pool table's; whether a plain `DELETE_ENTITY` removes the
game's own (the log's counts); how deleting in other players' cells and sweeping an empty
bucket look; adopting the game's own ped or car as a copy; the drivers' wander; how many
script values the game can hold for its population; and whether the outfit the getter reads is
one the setter puts on (the log counts outfits put on and refused) and shows on the copy (the
getter and the setter go through different ped components).

## Fights

The server is the referee (`romevi-server/src/world/fights/`, with its `World` methods in `world/rules/fights.rs`). The DLL's side is
`romevi-client/src/combat/fight.rs`:

- **Hits.** `fight::report` queues a shot of the local player's (weapon, ray, and the player and
  point it hit, as the game saw it); the session thread sends it (`PUSH`, `fight.shot`) with the
  server's time of what the game was showing (`Session::shown_at`, from the views). The game
  hooks feed it (`romevi-client/src/combat/hits.rs`, below) unless `ROMEVI_GAME_HOOKS` is `0`. The game
  never names an amount.
- **Orders.** The order `damage` `{target, attacker, weapon, damage, health, dead, bone}` comes on
  the push stream to the target's game, the attacker's and every game that has the target in
  view. For its own player the DLL sets the ped's health (`SET_ENTITY_HEALTH`, 0 kills); a
  stand-in that dies stops being invincible and is set to 0. A stand-in stays dead while its
  player's state says dead, and is made again once they are alive. The order `refused`
  `{target, code}` tells the shooter a hit was not taken.
- **Respawn** is the server's spawn order (`spawn`): `RESURRECT_PED` first, then the
  place and heading.

### Game hooks

`romevi-game/src/hooks/` patches the game where it damages, explodes, burns and shoots; the
addresses and the evidence are in [GAME-HOOKS.md](../design/GAME-HOOKS.md). They are in
unless `ROMEVI_GAME_HOOKS` is `0` (default `1` since 2026-12-25; before that no launcher set it, so no
shot reached a server).

| Hook | Where | Can |
| --- | --- | --- |
| Damage | the entry of `DamageInfo::Compute` (`+0x172B5C0`), which every damage passes | observe, block, change the amount |
| Explosions | the 21 calls to `AddExplosion`, 4 direct calls to `CreateExplosion` | observe, block, change the damage scale |
| Fires | the 26 calls to the four fire creators | observe, block |
| Projectiles, shots | projectile set-up (3 calls), what fires a prepared shot (2 calls) | observe |

What a hook does follows the framework's `Policy` (`hooks::with_policy`). The default allows
everything and records nothing. Stand-ins take no damage in this game, and deal none, unless
ordered. Copies of shared vehicles that another game simulates take no damage and catch no
fire unless ordered, but still hit what they run into. The server's orders go through
`hooks::ordered` and per-victim passes.

`combat/hits.rs` is the fight's use of the hooks:

- each frame it makes the stand-ins the policy's stand-ins, and the copies of shared vehicles
  this game does not simulate its vehicle copies (each resolved to its address through the
  game's own entity lookup); the vehicles this game simulates go, by address, to `combat/blasts/`,
  which names them in its claims;
- it turns the local player's shots, and the damage they did to stand-ins, into
  `fight::report`s;
- each `damage` order gets a pass, so the damage it causes is let through.

All of it was found statically. GAME-HOOKS.md section 7 lists what the game must still confirm.

Telemetry records the shots and hits the game reports, the damage it takes and gives, its
deaths, and the server's decisions (damage, death, refused hits).

## Explosions, projectiles and fire

The server decides them (`romevi-server/src/world/blasts/`, with the hub's side in
`world/rules/blasts/`); the DLL's side is `romevi-client/src/combat/blasts/`, fed by the game hooks (so
not with `ROMEVI_GAME_HOOKS=0`):

- **Claims.** An explosion the hooks see that was not a server order and not a stand-in's is
  claimed (`PUSH`, `blast.explosion`, with the server's time of what the game was showing),
  except one within 5 m and 2 s of an explosion the game already had (its chain). A projectile
  set up with the local player as owner is followed: two frames' places give its velocity (or,
  after 10 frames, the camera's direction at 30 m/s), and it is claimed (`blast.projectile`)
  with the game's own number for it; its detonation's claim names that number. A fire is
  claimed (`blast.fire`) unless it is within 10 m and 20 s of a fire or explosion the game
  already had, or near a copy in flight: fire spreads in each game by itself. The game shows
  its own at once.
- **Orders.** The order `explosion` `{kind, at, scale, owner, weapon, projectile}`:
  `ADD_OWNED_EXPLOSION` from the blamed player's stand-in (`ADD_EXPLOSION` without one; scale 0
  when the hooks are off, so it only shows), and the copy of the projectile it detonates goes
  (`_REMOVE_ALL_PROJECTILES_OWNED_BY_PED`, when that thrower has no other copy in flight).
  The order `projectile` `{id, owner, weapon, at, velocity}`: a copy from the thrower's stand-in
  (`SHOOT_SINGLE_BULLET_BETWEEN_COORDS`, no damage); none when the thrower has no stand-in
  here, since a copy without an owner could not be told from a projectile of this game's.
  The order `fire` `{at, owner, player, vehicle, weapon}`: `START_ENTITY_FIRE` on the local
  player or the stand-in, `START_SCRIPT_FIRE` on the ground. The order `blastRefused`
  `{claim, code, id}` tells the claimer what was not taken. All of it runs in `hooks::ordered`.
- **Damage** to players is the server's: it orders it as `damage` (with `cause`), and
  the local player's own explosion and fire damage is withheld (`Policy::withhold_blasts`):
  damage whose weapon is one the game may give explosions and fire (`WEAPON_EXPLOSION`,
  `WEAPON_FIRE`, `WEAPONSPEC_EXPLOSION`, `WEAPONSPEC_FIRE`), or that comes within 90 frames of
  an explosion within 30 m or a fire within 8 m of the player, or while the player is on fire
  (`IS_ENTITY_ON_FIRE`), and that no other ped dealt. Which weapon the game really gives is to
  be confirmed in the game (GAME-HOOKS.md section 7).
- **Burning.** While the local player is on fire (`IS_ENTITY_ON_FIRE`) the game's burn damage
  to them is withheld, and the game tells the server when it starts and stops
  (`blast.burning`): the server burns them while it lasts (12 points a second), which covers
  fire that spread here and that the server never heard of. A fire the server knows burns a
  player it reaches for 6 s whatever the game says.
- **Hooks on or off.** Once a session the game tells the server whether its hooks are on
  (`game.hooks`). Without them nothing is claimed or withheld: an ordered explosion is shown at
  scale 0 (the server's damage orders are its only harm), and an ordered fire burns the local
  player by the game's own damage, so the server burns them in no order of its own.
- **Shared vehicles.** The vehicles this game simulates are named by the server's id: an
  explosion whose source (or owner) is one claims it (`vehicle`), never as another's chain,
  and a fire on one is claimed on it (`on` `vehicle`). The server takes them only from the
  simulating game; the vehicle's explosion makes it a wreck (resources' `Vehicle.OnDestroyed`
  hooks run), and its health is that game's word. A `fire` order naming a vehicle starts the fire
  on this game's copy of it.

Telemetry records the claims as actions (15 a launch, `arg` its speed; 16 an explosion, `arg`
its type; 17 a fire, `arg` 0 the ground, 1 the player, 2 a shared vehicle, 3 anything else;
`entity` the shared vehicle, when one is named) and the orders as decisions (11 an explosion
shown, 12 a projectile copy, 13 a fire, 14 to 16 an explosion, launch or fire refused, `code`
the reason). These are new codes in the existing record kinds, which the portal takes without a
change to the batch format.

## The server's world

The server sends the order `world` (schema 2, `romevi-session/src/shared_world.rs`) when the push
stream opens, every minute and when its owner changes a setting. Every frame the DLL
(`romevi-client/src/world/spawn/`):

- holds the game's clock and sets it to the server's (which runs 30 times real time);
- sets the server's weather, when it has one;
- sets the pedestrian and vehicle densities to the owner's `population_crowd` and
  `population_traffic` (0 to 1.5, 1 the game's own; they replace the player's own density
  setting on a server: the runtime leaves it off when online);
- scales the fuel every vehicle's engine takes from its tank to the owner's `vehicle_fuel_use`
  (0 to 10, 1 the game's own; `romevi_game::fuel` replaces the engine's calls to the game's
  "take from this tank"; at 0 a leak takes nothing either), and gives the game's own back when
  the session ends;
- turns the police off: no wanted level, the server keeps none.

The natives it uses are the table's (`romevi-natives/data/natives.tsv`), each run under the
fault guard; a native that is refused is logged once by name (`... failed in this game`), and one
that faults ends the game like any other (below).

**Routing buckets.** A resource may put the player in another routing bucket (a world of its own
on the same server: `player:SetBucket(bucket)`). The order `world` is then the bucket's: it names it
(`bucket`, absent for 0), its clock and weather (`frozen` when its clock stands still: the DLL
holds it at `seconds`), and densities of 0 when the bucket has no population. The server sends it
again at once when the player changes bucket or a resource changes the bucket's settings; a new
bucket or weather is set in the same frame, not at the next second. On a change of bucket
(`net/session/inbox.rs` compares the `bucket` before and after) the DLL leaves the old bucket's world: the
views stop listing its players and entities, so their stand-ins and copies go as anything out of
range; the cars the player brought in, which a copy keeps when they leave the view, are not kept
(`vehicles::moved`: copies are marked not the player's own, and those let go of in the 2 s before
the change are deleted); and the streets forget what they kept of the old bucket
(`streets::moved`: the game's own refused population, the drivers told to drive, the street
entities dealt with). The server sends the new bucket's cells.

## Sprint indoors

A feature of the DLL itself, on every server, with no key bindings, no settings, no toggles and
no server setting: servers cannot turn it off. It runs on the game's main thread every frame the
player is in the server's world (`romevi-client/src/frame/schedule.rs` calls `world::indoors::tick`
after the stand-ins), with the game's own natives: no memory patch, no hook. It has no server
part, packet or protocol change. **Launch single-player** starts the plain game with no framework, so it is not there.

**Sprint indoors** (`romevi-client/src/world/indoors.rs`, the flags in `game/ped_flags.rs`). The game holds a ped to a walk indoors with
two ped config flags: `PCF_CanSprintInInterior` (535) is kept on and
`PCF_EnableShopSpeedRestrictions` (507) off on the local player's ped. Four times a second
(250 ms) the DLL reads each with `GET_PED_CONFIG_FLAG` and sets it with `SET_PED_CONFIG_FLAG`
only when the game's scripts changed it (a safe house, a respawn); a new ped is checked at once.
Nothing is restored: there is no off. Before the first use, each id is checked against the game's
own table of flag names (`ePedScriptConfigFlags`, records of the case-kept joaat of the name, the
value and a zero: 535 at image `+0x61F1DB4` with `0x3651C2F2`, 507 at `+0x61F1C64` with
`0x711A97FB`); a record not as expected leaves that flag alone and is logged once (`sprint
indoors: the game's flag table is not as expected`). Other players' stand-ins get both flags when
they are made (`world/others/stand_in.rs`, `own`), so a player who sprints indoors is not held to a walk in this game
and pulled forward every few metres. The gait is already sent with the pose, so others see the
sprint.

The two flag ids and the four-times-a-second check come from an MIT-licensed project; its
notice is in `crates/romevi-client/NOTICE.md`.

## Key prompts

The game shows a pad button's picture wherever it names a button. The framework shows the
player's own key there instead, following the launcher's controls page while the game runs
(`romevi-client/src/prompts/`, the pure part in `crates/romevi-prompts`, design and the title's
three points in `docs/design/KEY-PROMPTS.md` and [GAME.md](GAME.md#hooks)).

- At attach it hooks the UI runtime's movie address function and its class lookup. When the
  game's store hands the icon movie over, the framework keeps it; when a movie loads it, the
  framework answers with its own copy, built once (more only when the keys of a grouped icon
  change): the title's icons, the PlayStation symbols, one key cap per key and the live icons.
- A live icon asks every frame which class to show (`romevi_probe.I<N>`); the lookup answers from
  atomics: the look (Button prompts: automatic, keys, Xbox, PlayStation), the situation (menu
  and map from the host, the vehicle and seat from natives once a frame) and the table of the
  cap each pad button shows in each situation, made from the bindings file.
- The bindings file is the one the launcher writes (`LARP_MNK_BINDINGS`), read every 300 ms and
  applied once two reads agree. Its `Prompts` line chooses the look; without one,
  `LARP_PROMPTS`; without either, automatic. Without the file nothing is redirected.
- The device used last: a key, mouse button, wheel or pointer move in the framework's input
  poll; XInput pads (the system's `xinput1_4.dll`); other pads as raw HID reports on a
  message-only window, Sony's (vendor `054C`) as PlayStation. Raw input is taken only for game
  pads and joysticks, and only when nothing in the process has it.

| Switch | Default | What it does |
| --- | --- | --- |
| `ROMEVI_KEY_PROMPTS` | `1` | `0` leaves the runtime's prompts as they are: no hook is placed. |
| `ROMEVI_PROMPTS_TRACE` | `0` | `1` logs what the hooks see to `framework.log` (`prompts trace: ...`): the hook sites, each movie request, icon lookups (first time, then counted every 30 s), the situation and the device. With `ROMEVI_KEY_PROMPTS=0` the hooks are placed and only log. |

Anything unexpected at a hook site refuses the hooks before anything is written
(`prompts: not placed, the runtime's prompts stay: ...`); a movie that cannot be built is served
as the runtime serves it (`prompts: the icon movie not built ...`).

## The game's own UI for resources

`romevi-client/src/gameui/` shows what resources ask of the game's own UI (`Interaction`, `Menu`,
`Dialog`, `player:Notify`, `player:SetObjective`; `docs/design/GAME-UI.md`). The server keeps everything
(`romevi-server/src/world/gameui/`) and sends a game `ui.*` packets: the interactions near its player,
the menu to show, notices. The game reports only what the player did (`ui.used`,
`ui.menu.selected` with the opening's serial and the row, `ui.menu.closed`, `ui.dialog.answer`),
and the server checks each report before a resource hears it.

- **Interactions** are made in the game only while the player is within their radius (taken away
  0.75 m further out), with the interaction manager (`_REGISTER_STANDALONE_INTERACTION` with the
  plain kind, the words through the title's interaction text function) or, for `facing = false`,
  a button prompt on the game's use action. A press is reported once until the key goes up; a
  button prompt's hold is measured here. Each made one is checked every second and made again
  when the game lost it.
- **The list menu** is run here: the framework reads the menu buttons, keeps the highlight, turns
  pages and opens categories (`romevi-client/src/gameui/runner.rs`), and lends the game eleven rarely shown labels for
  the rows' words while it is open (`romevi_game::ui::list_menu`). It closes as `busy` when the
  runtime says the game's own menu or map is up. A dialog is shown on it, its text as a card.
- **Notices** are posted through the title's notice functions (SixM's recipe); the objective line
  borrows a twelfth label.
- Every title function is checked against its bytes first (`romevi_game::ui::code`); one that
  does not match makes its feature unsupported, which the game tells the server once a session
  (`ui.support`).

| Switch | Default | What it does |
| --- | --- | --- |
| `ROMEVI_UI_POSITION_PROMPTS` | `0` | `1` shows every interaction at a place as a button prompt rather than through the interaction manager. |

## Telemetry

What the player does is recorded and sent straight to the portal, never through the game
server (`romevi-client/src/net/telemetry/`; the format, endpoint and answers are the portal's
`docs/telemetry.md`). It is part of playing on servers: neither the server nor the player turns it
off, and the player accepts it in the launcher before their first join. The launcher says no until
then and while its Developer mode is on; a server without a portal id (development mode) gets no
token, so nothing is sent for it. The order `world` still carries `telemetry`, always true; a
server of an older version may say no. The launcher passes its answer as `ROMEVI_TELEMETRY` (`0`
declined, `1` allowed; missing, from an older launcher, counts as allowed), and answers it live
on the pipe (`{"op":"telemetry-consent"}` → `{"telemetry": bool}`), which the telemetry thread
asks every 5 seconds and again before each batch leaves; an older launcher that does not know
the request leaves the choice the game started with. Either side off: nothing is recorded, the
records and batches held are dropped, no token is asked for (a held one is forgotten) and
nothing is sent; when the player turns it back on, recording starts again in the same session.
While the player has it off the launcher also refuses `{"op":"telemetry"}` with
`telemetry_disabled` without asking the portal, so a game that ignored the choice gets no
token. The server is not told the player's choice: it never claims telemetry per player. The DLL
records the player's position and heading ten times a second, their actions (shooting, aiming,
melee, reloading, jumping, climbing, ragdoll, weapon changes, entering and leaving vehicles),
each frame they shoot as a ray along the camera, and the server's orders it carries out
(spawns, teleports, damage, seats granted and refused). A vehicle is named by the server's id
when it is shared (0 when it is not); moving to another seat is recorded as leaving one seat
and entering the other. Decision codes: 1 damage, 2 death, 3 respawn, 4 hit refused, 5 seat
granted, 6 seat refused, 7 position set, 11 to 16 the blasts' (above), 17 a vehicle brought in
(accepted), 18 one refused (`code` the reason), 19 a seat ordered by a resource (`value` the
seat, -2 out), 20 a vehicle's simulation taken (`value` 1) or given up (`value` 0), 21 a
pickup granted, 22 a pickup refused (`code` the reason), 23 a door's lock applied by the
server's word (`value` 1 locked, 0 unlocked), 24 a shared ped's simulation taken or given up,
25 a task started on a shared ped this game simulates (`value` its number, `code` the task: 0
stand, 1 wander, 2 go to, 3 follow, 4 enter a vehicle, 5 leave one, 6 animation, 7 combat), 26
a shared object's simulation taken or given up, 27 the cells of the streets this game populates
(`value` how many, `code` 1 shared, 0 not), 28 pedestrians and cars of this game's population
taken for the streets (`value` how many in one answer), 29 one refused (`code` the reason: 5
limits, 11 another game's cell, 12 a double). Action codes beyond the portal's: 18 a pickup
claimed, 19 a shared door opened near the player (`arg` 1 when it was locked here), 20 the
player dealt with one of the shared streets' own (`entity` it; `arg` 1 got into a street car, 2
hurt a street pedestrian). Shared peds
and objects are named by the server's id (`entity_kind` 2 and 4); a hit on a shared ped, and
the damage and death the server orders for it, name the ped. A
background thread makes a batch about every minute, compresses it
(zstd) and sends it with a telemetry token it asks the launcher for (`{"op":"telemetry"}` on
the launcher's pipe); it keeps at most 10 unsent batches. The batches name the server by its portal
id, which the launcher passes as `ROMEVI_SERVER_WORLD` (the token's own `srv` claim when it is
missing). When the launcher cannot give a token (signed out, or a launcher that does not know
the request yet) the DLL keeps recording and asks again a minute later; until then nothing is
sent.

## Natives the server runs

A server script's `player.Native.<Domain>.<NAME>(...)` (or
`player.Native.Await.<Domain>.<NAME>(...)`, which waits for the answer) reaches the game as a
packet (`ToClient::Native`, the native by its hash, with the resource that asked). The session
thread queues it (`romevi-client/src/natives/requests.rs`); the frame tick runs the queue inside the
framework's script scope, at most 256 a frame: the native is looked up in the build's table
(`romevi_natives`, the same file the server checked the call against), refused if the
table refuses it (a native with no name there, one known to crash, or one that takes a script
array), its arguments laid out
as the script VM lays them out (an entity and a vector two cells each; a pointer parameter only
ever a string or a buffer made here, never a number the server sent; a number for a one-cell
`int`, `Any` or handle cut to 32 bits, and refused if it points into memory in use, but for an `int`
the handler reads as a whole number and nothing else, `romevi-natives/data/plain-numbers.tsv`), its
handler checked to identify itself, and called under a guard (`romevi-game/src/image/guard.rs`). A
native that faults may hold the game's native lock (`romevi-game/src/image/lock.rs`), and then no native
could run again and the game would freeze, so after any fault the game ends at once
(`platform::fatal::end`): `framework.log` names the resource, the native with its arguments, the
fault and whether the lock was still held, the server is told, and the launcher shows the player
a short reason. Where the lock is read is checked once, on the first framework frame: the lock is
taken through the game's own function, and its owner compared with this thread's index as read
(TLS slot 13, named by the game's own loader stub). `GET_CLOSEST_VEHICLE`'s own fault near a
vehicle without a seat component is repaired in the game (`romevi-game/src/image/repair.rs`). What it returned, or why
it failed, goes back with the next `PUSH` when the server asked for an answer.

The memory involved is fixed. A 32-bit number can only point below 4 GiB, and before each call
the game asks Windows whether it points into memory in use there, and refuses it if so
(`romevi-game/src/image/memory.rs`). The low 4 GiB are not reserved up front: the game allocates
there itself. Each call, the server's, the in-game functions' and the framework's own, is laid
out in one arena of 128 KiB that ends at a page nothing may touch and is emptied after the call
(`romevi_natives::Scratch`); it fits the largest call the table allows. Should it run
out anyway, the game tells the server which resource and native it was running (`game.ended`),
leaves, and closes with exit code 70, rather than drop calls (`romevi-client/src/platform/fatal.rs`).

## In-game functions

A server resource's `InGameFunction(function(...) ... end)` (`romevi-script/src/ingame/`) reaches
every game at join, and when the resource starts, as a `fn.define` packet: the function's source
text, the server script's file and the line it starts on, the globals of the server script that
hold it, and a hash of the three. The server takes the text out of the script and checks it:
compiled on its own it must make the same code, and a function that uses a local variable of the
server script is refused with the variable's name. A run (`fn.run`, from `fn:Run(player, ...)` or
`fn:RunForAll(...)`: the hash, a task id, the arguments as JSON) is queued by the session thread
(`romevi-client/src/ingame/mailbox.rs`) for the frame tick, which turns the API objects among the
arguments into this game's handles for them (`romevi_session::native_args::resolve_arguments`; nil
when the game does not have one) and hands everything to `romevi-lua.dll` through
`romevi-script-loader` (`functions.rs`). There each resource has a Lua state of its own
(`Sandbox::for_game`); the function is compiled from its text on its own line under the script's
name, so an error names the server script's file and line, and runs as a thread: `Thread.Wait(0)`
is the next frame, and all runs together get 2 ms a frame. A native it calls goes to the DLL and back
at once, as bytes and not as JSON (`romevi_natives::bridge`), in one buffer kept for all calls; a run
that waits costs a frame nothing. What it returns goes back as
`fn.done`, an error or a limit as `fn.failed`, and `Server.Report(data)` as `fn.report`, all with
the next `PUSH`; on the server they end or feed the run's `Task`. `fn.send` (`task:Send(data)`)
gives a running function data for its `Server.OnMessage` handler; `fn.cancel` (`task:Cancel()`)
stops it; `fn.forget` (the resource stopped) drops the resource's state.

The keys an in-game function reads (`Key.IsDown`, `Key.WasPressed`, `Key.WasReleased`) come from
the runtime's input poll (`romevi_input_v1`), nothing while the game is not in front, its menu is
open or a page has the keyboard. Its page calls (`Nui.Send`, `Nui.SetFocus`) go to the page
directly from the game, and a page call it registered for (`Nui.OnCallback` in the game) is
answered in the game instead of being sent to the server.

## Pages (NUI)

A resource's page (`ui_page`, see `docs/HOSTING.md`) is drawn over the game. Nothing of a page
runs in the game's process:

```text
server ── files stream: UI / BLOB (files by hash) ▶ romevi-client.dll ── page, messages, input ─▶ romevi-nui.exe
       ── push stream: DATA (messages, focus, replies) ▶   (session and files threads)              (Servo, one view,
       ◀─ PUSH (callbacks) ────────────────────────────                    ◀─ callbacks ──────────   a frame a resource)
                                                    compose/   ◀── picture (shared memory, BGRA premultiplied)
                                                         │ romevi_present_v1: draws it into the frame
                                                    game runtime ── romevi_input_v1: keys and mouse ─▶ DLL
```

1. **Files.** The session thread lists the running resources every 5 seconds and hands each new
   or changed one to the `romevi-files` thread. That thread has the connection's files stream:
   it asks `UI <name>` and downloads what its cache lacks (`<home>/server-pages/<server>/`, every
   file under its BLAKE3 hash), a piece at a time, and gives the session thread each page once
   all of its files are on disk. The files stream's bytes go after everything else on the
   connection, at both ends, so neither the player's motion nor a request or a push waits for a
   page. When the stream ends (the connection was lost and taken back), the thread stops and a
   new one opens a new stream; pages already shown stay unless the server's version changed.
2. **The host.** With the first page, the DLL starts `romevi-nui.exe` (in `nui\` beside the DLL,
   or `ROMEVI_NUI_HOST`) locked down: an AppContainer, a restricted token, a job and process
   mitigations (`romevi-nui/src/launch/`; `docs/framework/SECURITY.md` says what each holds,
   and what Wine and Proton lose). It is handed two anonymous pipes and the unnamed shared
   picture, nothing else, and ends with the game. Each page is a frame of one off-screen view,
   at an address of its own, `https://<resource>.<server>/`. There is no web
   server: the engine asks the host about every request (`romevi-nui/src/web.rs`), the host asks
   the DLL for a page's file (`FromHost::Read`), and the DLL reads it from the cache if the page
   lists it, checked against its hash. Every other address is refused but for the sites a
   page's manifest lists (`ui_sites`). The host runs in the above-normal priority class
   (`launch::Priority`, set before its first instruction; a failure to set it is logged and
   it runs at normal): it is a background process without a window, and beside a game that
   fills every core it got no processor time at normal priority, so pages lagged and the
   watchdog took it for hung. The job's processor cap stays: priority decides who runs first,
   the cap how much the host may take in all. The cap is half of the PC's processors, at least
   two processors' worth, a hard cap (`launch::Limits`): with a quarter, a page whose script
   works 50 ms in a row (a menu that opens or re-renders) froze for 100 to 270 ms about once a
   second beside a game that fills every core, although the host used under one processor of
   its two (see "The engine" below for the measurements). The two threads in the game that
   carry words between it and the host (`romevi-nui-in`, which hears the host, and the
   supervisor `romevi-nui`, which writes to it) run above normal priority too, as the game's
   own threads do, so they do not wait for a time slice when the game fills the processor.
   **Watchdog.** A thread of the host (`romevi-nui-alive`) says `FromHost::Alive { turned_ms,
   phase }` once a second: how long ago its main loop last finished a turn, and the step it is
   in (`start` until its first turn is done, then `spin`, `serve`, `messages`, `write`,
   `paint`, `read`, `rest`; `ipc::PHASES`). The DLL ends the host when no word came for 60 s
   after its start or its loop did not turn in that time, when no word at all came for 45 s
   ("got no processor time or froze"), or when words come but the loop has not turned for
   20 s ("the host's main loop stopped for N s while <step>"). A loop that has not turned for
   3 s is logged every 10 s with its step, and once it turns again, so a starved host can be
   told from a stuck one. A panic in any thread of the host reaches `framework.log` as a
   `page:` line. The DLL also restarts a host that ends (an exit before its loop's first turn
   is logged as a failed start, with its code named) or has a page that stopped answering
   (left out until its resource sends it again). Failures never turn the pages off for the
   game: after five in ten minutes the next start waits 60 s, each failure after that twice as
   long, up to 5 minutes, and a host that runs 5 minutes clears the count
   (`pages/host/watchdog.rs`, `Backoff`). Only a host that cannot be started at all turns them off.
   Pages arrive one after another as they download, so a start waits until none has come for
   300 ms (3 s at most) and shows them all at once. The host has the network only when a page
   lists sites, and that is fixed when it starts: a page that lists sites, arriving while the
   host runs without it, is held, and once the pages stop arriving and the host has finished
   starting, the host is asked to quit and started again with every page. Every other page goes
   to the running host at once. One host runs at a time: the DLL waits for one to be gone
   before it starts the next, and drops what an earlier host asked for.
3. **Talk.** `Nui.Send` reaches the page as `postMessage`, which the page's `Nui.onMessage`
   handlers get; the page's `Nui.call(name, data)`, from a small script put first in every HTML
   file (`assets/bridge.js`), goes to its own address (with a secret only that page has, its body
   in a header), is held by the host until the server's `Nui.OnCallback` handler answers, and
   travels as a packet (`PUSH`). It leaves when it is made: between two of its 50 ms turns the
   session thread waits for the server's pushes 5 ms at a time and sends the pages' waiting
   callbacks after each wait (`net/session/play.rs`, `CALLBACK_LOOK`), instead of at its next
   turn (25 ms later on average on every click). Packets from the server come over the player's push stream (`DATA`) the moment the server has them; see "Push
   stream" below.
4. **Picture and input.** The runtime knows nothing of pages. It calls two hooks of the DLL
   (its seam table: `docs/UPDATING-BASE.md` in romevi-client-artifacts). `romevi_present_v1`,
   once a frame on both of its present paths (with frame generation too), hands over the
   Direct3D 12 device, its open command list and the back buffer (a render target), after the
   game's picture and before the runtime's own panels: `pages/compose/` copies the newest picture
   into a texture when it changed (through a ring of four upload buffers of the picture's size,
   each written again only four pictures later, instead of a new one per picture) and blends it
   over the whole frame (premultiplied alpha; on
   HDR10 converted to PQ at the runtime's paper white). It draws nothing when every page is
   transparent and none has the focus, and the objects the list uses go to the runtime's `keep`,
   which holds them until the list has run. The optional `romevi_present_world_v1` comes before it
   with the same struct, when the back buffer has only the game's picture and not yet its HUD and
   menus: the pages in the world are drawn there, behind what the game drew nearer
   (`pages/compose/depth/`), unless they already are in the game's own picture
   (`pages/compose/scene/`). A page in the world that nobody can see (behind the camera, out of the
   distance it is drawn at, on no surface) is painted twice a second at most: the game says so in the
   page's shared memory each frame (`pages/dui/unseen.rs`, `Shared::set_unseen`), and the host goes
   back to the full rate the moment it does not. What is just beside the picture counts as seen, and
   so does a page for a second after it went out of sight. `romevi_input_v1`, on every input poll, gives the
   keys, mouse and wheel; the DLL forwards them to the host while a page has the focus and
   answers who has them: `Nui.SetFocus(player, true)` gives the keyboard,
   `Nui.SetFocus(player, true, true)` the mouse as well. Pages that were not drawn in the last few frames hold neither, whatever their
   focus; nor does a page that is not there yet, nor any page while the host's loop does not turn
   (it starts, hangs or is gone). Once a page gives the keyboard back, the log says how many key
   presses were sent to it, how many reached it and how many of them a text field: counts, never
   which keys. A runtime without the hooks shows no pages, and the game is otherwise unchanged.

**Strict handle checks.** The host's AppContainer has strict handle checks on: any use of a
closed handle ends it (`0xc0000008`). They stay on unless the player turns them off: the switch
`ROMEVI_PAGES_STRICT_HANDLES` (default `1`; the launcher sets it from Settings, "Strict handle
checks for server pages") is read when the DLL starts a host and passed to
`romevi_nui::launch::start` (`Options::strict_handles`); `0` adds
`STRICT_HANDLE_CHECKS_ALWAYS_OFF` to the host's mitigations. Some graphics drivers (seen with
NVIDIA's OpenGL driver) use an event handle they already closed while they set up OpenGL, which
with the checks on crashes the host as it starts, often enough that its starts wait (the
back-off above) and pages are gone for minutes at a time. Off,
that call fails as in any other program and the pages go on; what is given up is one layer of
defence in depth (a stale handle use is no longer stopped on the spot), and the rest of the
sandbox is unchanged. Turn it off only when pages keep crashing with `0xc0000008` in
`framework.log`, which says at each host start which way it is.

**The drawing layer off (a safe start).** `ROMEVI_DRAWING_LAYER=0`, read once at attach
(`platform/settings.rs`), turns off everything the framework draws over the game:
`romevi_present_v1` returns at once (no pages, no pages in the world, no name plates, no
notices, no voice sign, and no frame is counted), and the pages' host is never started, so a
page a resource sends is not shown. `framework.log` says so once, at attach. The launcher sets
it for a safe start, after the game failed to start several times in a row; anything else
leaves it unset, and the layer is on.

**The engine.** `romevi-nui.exe` runs Servo 0.9 (the `servo` crate) off-screen with a
transparent background. Everything outside `romevi-nui`'s `main.rs` is engine-neutral (files,
callbacks, messages, picture, input, sound level), so another engine is a change to that one
file. Its main thread does a turn every few milliseconds: the engine runs what it has, the
pages' loads are answered, the game's words (input among them) are handed over, its own words
written, and a new picture painted, read back and handed to the game when the engine has one;
then the game's words that came meanwhile are handed over and the engine runs once more before
the 2 ms pause, so a click that came during a paint reaches its page in the same turn.
`ROMEVI_NUI_STATS=1` makes it log, every 5 seconds, the pictures a second and where their time
went (painting, reading back, handing over), the longest turn of its main loop, and the time
from input handed to the engine to the next picture handed over (average and longest), as
`page: pictures: ...` lines in `framework.log`. The same switch has the game count its side
(`pages/stats.rs`; nothing is counted without it) and log every 5 seconds a line
`pages (NUI) numbers: ...`: the game's input polls and presents a second, the pictures put
into its frames a second with the time of each upload (average/longest), the copies lost (the
host wrote over a picture while it was copied), the pages' callbacks with the time from the
page's call to the server and to its answer, and the processors' worth the host used of what
its cap allows.

Pages' console lines are named by `romevi-nui/src/console.rs`: the engine gives a line's text without
its page, so the bridge in each page marks what the page writes with its resource and the place of
the call. Warnings and errors always go to `framework.log`; `ROMEVI_NUI_CONSOLE=1` adds the rest.

What to change when one of the numbers is high:

| Number | Then |
|---|---|
| host "reading back" over 6 ms a picture on average | Read through a pixel buffer object in `Canvas::read_direct` (`canvas.rs`): ask this turn, map the next. |
| host "longest turn" over 50 ms while processors used is under half the allowed | The engine itself stalls: profile the host. |
| host processors used within 10 % of allowed | A page uses its whole share: name the page (the host's per-page script threads) before changing the cap. |
| polls a second under 45 and the pointer feels late | A pointer thread in the framework (`pages/host/input.rs`): while a page has the mouse, sample position and buttons every 8 ms, through the same `Polled` state. |
| uploads longest over 4 ms, or copies lost over 2 a second | Look at the upload on the present path (`compose/upload.rs`) first; changed-area pictures only after that. |
| callbacks "answered" over 60 ms on a local server | The server's script is slow for that callback: a resource matter. |
 `cargo run -p romevi-nui --example drive` drives
it without the game; `--load 7` keeps 7 threads busy beside it, above normal (as a game that
fills the processor raises its own; `--load-priority highest` puts them at the host's own
level), and `--priority normal` starts it the old way, for comparison. `--latency <n>` presses
the left button n times at a point of the page and prints the median and longest time until a
picture changed there (`examples/pages/work/` flips its colour on every press). On an 8-thread PC, 7
busy threads at the host's level leave it about 19 pictures a second and a loop that never
waits more than a fraction of a second; at normal priority it says nothing for 17 seconds and
then makes a picture every few seconds. 8 threads spinning on all 8 cores above normal no
longer stop the pages: a page that moves a square makes 61 pictures a second (its animation
frames at most 20 ms apart), and 47 a second with the 8 threads at the host's own level.
(Written before the cap became half of the PC: with 8 such threads the host showed the page
once and never animated it. Rerun on 20 December 2026 with the same host, that no longer
happens at either cap, so it came from something else on the PC that day.)

The cap was measured with a page that works as a busy menu does
(`romevi-nui/examples/pages/work/`: every 250 ms it rebuilds 300 rows, about 50 ms of script,
and counts its animation frames), at 1920x1080 on an 8-thread PC, 13 s a run:

| PC | Cap (`--processors`) | Pictures a second | Longest gap between animation frames, each second |
|---|---|---|---|
| idle | 2 of 8 (the old default) | 53 | 65 to 72 ms |
| idle | 1 of 8 | 44 | 100 to 130 ms |
| 8 busy threads | 2 of 8 (the old default) | 37 to 43 | 70 to 296 ms, most seconds over 120 |
| 8 busy threads | 3 of 8 | 53 | 70 to 74 ms (one 107) |
| 8 busy threads | 4 of 8 (the default now) | 51 to 54 | 68 to 82 ms (a few 110 to 121) |
| 8 busy threads | 8 of 8 | 53 | 70 to 81 ms (one 116) |
| 6 busy threads | 2 of 8 | 43 | 82 to 162 ms |

65 to 75 ms is the page's own 50 ms of work and a frame: the best it can do. The host used
0.75 of a processor in the "8 busy, cap 2" runs, far under its cap; Windows holds a hard cap
per scheduling interval, so a thread that needs 50 ms in a row is paused once its interval's
share is used. A light page (one moving square) is not hurt by either cap: the cap hurts pages
when they work.

**Sound and video.** Built with the `media` feature, Servo plays `<audio>`, `<video>` and
WebAudio through GStreamer 1.26, inside `romevi-nui.exe`: nothing of it runs in the game. The
package has the program in `framework/nui/` with the GStreamer libraries beside it, its plugins
in `plugins/` and their licences in `licenses/gstreamer/` (`scripts/Get-GStreamer.ps1` fetches
GStreamer's own packages, checks them against pinned SHA-256 hashes and gathers these). The
program takes plugins from that folder only. They decode the open formats (VP8, VP9 and AV1
video; Opus, Vorbis, MP3, FLAC and WAV sound); AAC sound and H.264 video are decoded by
Windows' own Media Foundation decoders, and no patented codec is shipped (no FFmpeg, no
openh264).

H.264 has no Windows decoder among GStreamer's plugins (its Media Foundation plugin decodes
AAC and MP3 only; its Direct3D decoders carry their own H.264 decoding and need a graphics card
that does it), so `romevi_nui::h264` is one: `romevih264dec`, a small GStreamer element around
Windows' H.264 decoder transform (`CLSID_MSH264DecoderMFT`), built into the program and
registered in its own process before the engine starts (no plugin file). It gives the decoder
a Direct3D 11 device, so it decodes on the graphics card when it can (DXVA) and on the
processor otherwise, and copies the NV12 pictures out. It is registered only if Windows has
the decoder: `mfplat.dll` is loaded by name, never linked, so the program still starts on a
Windows N edition without the Media Feature Pack, where an MP4's picture stays blank and
`canPlayType` says so. `framework.log` says which it is (`H.264 video: Windows' decoder, on the
graphics card`). `ROMEVI_NUI_H264=software` keeps it off the graphics card, `=off` turns it off
(for testing, or a driver that decodes badly).

`romevi_nui::ogg` works around a GStreamer bug that played some Ogg sounds far too fast or cut
them short: the engine's media source makes `oggdemux` work in push mode, where it reads the
end of a file for its duration and seeks back, and a page it took in after that check is
never cleared, so the stream starts at the file's last timestamp (GStreamer 1.26.11 and 1.28).
`romevioggdemux`, registered above `oggdemux` in the same way, is GStreamer's own `oggdemux`
fed one whole Ogg page per buffer, so nothing follows the page that ends the check.

The pages' sound follows the game's (`romevi_nui::audio`): every 200 ms the DLL reads the
game's Windows audio session (volume, mute, and whether it is sounding) and whether the game's
window is in front, and the host sets its own session to match: the game's volume, muted with
the game, and, out of the front, silent when the game is silent there. A page cannot change
that level: it belongs to the host's process. A page's sound stops when its resource stops (the
bridge in its frame closes its WebAudio and stops its media, then the frame goes) and when the
game leaves the server (the host ends).

The bridge (`assets/bridge.js`) also does `loop`, and `play()` after `ended`, itself: this
Servo plays an element once, and an MP3 that reaches its end with `loop` set aborts the host
(an assertion in GStreamer's `decodebin3`). It hides `loop` from the engine, and starts an
ended element again by loading it afresh.

The picture is read back from the engine and copied twice on the CPU (engine to shared memory,
shared memory to an upload buffer for the frame's texture) only when it changed. That is simple, works the same
under Proton, and costs nothing while pages are still; sharing a GPU texture with the runtime
is the next step if animated full-screen pages prove too slow. `pages/compose/`'s test draws on
Direct3D 12's software device (WARP) and reads the frame back.

## Build and test

```powershell
cargo test --workspace
cargo build --release -p romevi-client
```

The release build writes `target/release/romevi_client.dll`. The NUI host, with sound and
video:

```powershell
.\scripts\Get-GStreamer.ps1 -Runtime target\nui-runtime   # once: the SDK, and what the program loads
cargo build --release -p romevi-nui --features media
copy target\release\romevi-nui.exe target\nui-runtime\
```

`cargo run -p romevi-nui --features media --example drive -- target\nui-runtime\romevi-nui.exe
<resource folder> <page> out.png` plays the game's part against it, starting it locked down as
the game does. `cargo run -p romevi-nui --example probe` tries the sandbox itself: what a page
that took over the engine would try, and what held.
