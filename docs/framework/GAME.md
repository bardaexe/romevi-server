# What the framework knows about the game

Everything here was recovered from the previous prebuilt client DLL (protocol 10,
manifest of 2026-12-06), which shipped without source. Addresses are offsets from the game
executable's image base. They hold only for the executable whose BLAKE3 is

`b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93`

and whose mapped image is at least `0xABC4000` bytes (it maps `0xB06D000`). The framework refuses any other build.

Checked against that executable on 2026-12-11: all 80 natives identify themselves at their
offsets, the three hook sites hold the expected bytes, and the replaced call at `+0x29ED097`
calls `+0x3DEC110`.

## The runtime's contract

The runtime (`romevi_host.rs` in the runtime repository) loads the DLL named by
`ROMEVI_CLIENT_DLL` before any game thread starts and calls, in order:

1. `romevi_storage_context_v1(online, world, len)` when exported: 0 accepts the save scope
   (`online` 1 with the server's 32-hex world id, or 0 with none for single player).
2. `romevi_attach_host_v1(&HostV1)`: register hooks now; this is the only time it is allowed.
3. `romevi_ui_v1` / `romevi_ui_bitmap_v1` each frame, when exported (see `crates/romevi-abi/src/lib.rs`).

## Hooks

| Kind | Where | Expected bytes | Purpose |
| --- | --- | --- | --- |
| entry | `+0x2362D70` | `56 48 83 EC 20` | Once per game update: sample the local player for the server. |
| entry | `+0x24A5900` | `41 57 41 56 41 55` (push r15, r14, r13) | Script thread step; when its return address is `+0x21F1FE9`, run guest spawning on the script thread. |
| call replace | `+0x29ED097` → `+0x3DEC110` | the original call | Script scheduler: run framework natives after the game's scripts each frame. |
| pointer slot | `+0x62F3388` | a pointer to code (the game's or a runtime's hook) | The key prompts: the UI runtime's movie address function. The framework's function calls what it held first, then answers the icon movie with its own copy. |
| entry (detour) | `+0x58F2B90` | `56 57 53 48 83 EC 60`, or a runtime's `E9` / `FF 25` jump | The key prompts: `ApplicationDomain.getDefinition`; icon classes are looked up as the framework's live classes, which fall back to the asked name. |
| call replace | `+0x2A52FBC` → `+0x59AB40` | the original call | The key prompts: the icon of a control in a line of text, which the title makes by class name without the lookup above; it is made as the live class, or as asked when that cannot be made. |
| function | `+0xEBBA60` | code | The key prompts: the UI runtime's string assign, called to write the answer. |

## Script natives

Game functions are the title's script natives, called through their handler with a native call
context:

```text
struct Call { args: *mut u64 /* 24 slots */, results: *mut u64 /* 4 slots */, argc: u32, result_slots: u32 /* 4 */ }
```

A native only works on the game's script thread, inside a script's scope (`+0x4F61F00` is the
current-thread slot the previous framework saved and restored around its calls).

Before using a native, the framework reads its first 1 KB and finds `83 79 10 NN`
(`cmp dword [rcx+10h], NN`, the handler's own argument-count check); a native whose count is not as
expected is not used. The catalogue (`0x18077CAE8` in the old DLL): see [natives.md](natives.md).

## Local player

- `+0xAB56E38`: pointer to the local player (16-byte aligned, in user space).
- Player `+48`, 80 bytes: kind byte `3` at `+0`, facing vector x/y at `+32`/`+36` (unit length,
  0.05..1.1 accepted; heading = atan2), position at `+64`/`+68`/`+72` (f32) plus 16-bit sector
  indices at `+76`/`+78` (world x = f32 + 32 × sector).
- The sampler re-reads the pointer after the copy and drops the sample when it changed.

## The framework's own script thread

Natives must run inside a game script. The previous framework started one of its own, the
"native owner", and ran every feature from it:

1. Each frame, after the game's scripts (the call replaced at `+0x29ED097`), check the game is
   ready: the dword at `+0x98C1938` is `1`.
2. If no owner exists yet, and the game's script factory is the synchronous one (the qword at
   `+0x6C32278` equals image base `+0x29DE990`), start a script through the script-start native
   at `+0x3DDF420` and keep its thread id.
3. Look the thread up (`+0x4F61F30`, thread id → thread) and accept it only while its state is
   `1` with priority `100` (the qword `0x64_00000001` in the thread).
4. Enter its scope: remember the current thread id (`+0x4F61F00(&id)`), make the owner current
   (`+0x66080(thread, 0, &saved, 1, 0)`), check the current id is now the owner's.
5. Run the feature ticks, in order: spawn, player activation, hiding single-player missions,
   other players' avatars, phone, map, road measurement.
6. Leave (`+0x65FD0(&saved)`) and check the current thread id is the one remembered in step 4.
   A mismatch stops every native tick for the rest of the session.

ROME VI's frame driver (`attach/tick.rs`) does the same and also ends its thread itself for a
switch to another server. When the look-up of step 3 no longer finds the thread (the game ended
it, for example when it ends its scripts), a fresh one is started at the next frame, at most
five times within 30 seconds (`attach/lost.rs`); more often, or any other failure of the frame,
ends the session as a frame that keeps panicking does. What the old thread had made its mission
entities is no longer the framework's: `platform/recycle.rs` notices the new thread, and the
shared vehicles, peds, objects and the other players' stand-ins make their copies the new
thread's own again (`Ownership`). Whether the game ends the thread by itself on a server still
needs checking in the game.

## Starting as a continued game

Each online run gets a fresh, empty save folder from the runtime, so the game's save provider
reports no save and every join starts the story as a **new game** (the manager's address text
`americas://Story000/startContent?MODE=Current&NEWGAME#Code`); the story's opening mission is
then ended as the next section says.

The content manager's start `+0x1B6B6B0` (the manager in `rsi`) reads the launch kind
(`call +0x5946390`, dword `+0x694A030`) and the save count (dword `+0x9DF77D0`). Only with kind
1 and a save does it set the manager's "continue" byte `[mgr+0x1B1]` and, through `+0x2AFD480`,
the load-on-start byte `+0x78B27F0`. It builds the start address with `+0x2AFD3E0(out,
"Story000", newgame = [mgr+0x1B1] ^ 1, 1)` and starts the content with the same flag
(`+0x2AFC890` at `+0x1B6B7A7`). The manager's update (`+0x2AFE6FA`) starts a save load when
`+0x78B27F0`, `[mgr+0x100]` or `[mgr+0x199]` is set, and otherwise goes on without one.

- **The continued start** (crash guard `forced-save-continue`, `romevi-game/src/guards/forced_save.rs`):
  the 14 bytes at `+0x1B6B6FB` (`cmp eax,1; jne +0x1B6B717; cmp dword [+0x9DF77D0],0; jle
  +0x1B6B717`) become a jump to `cmp eax,1; jne; mov byte [rsi+0x1B1],1; jmp +0x1B6B717`. The
  continue byte is set whatever the save count, the load-on-start call is skipped, so the
  address has no `&NEWGAME` and no load is asked for. **On only with the development probe's word
  `forced-save`** (`ROMEVI_WORLD_PROBE`) until the in-game tests show the join completes as
  before: what the story script does without `&NEWGAME` and with no save data cannot be read
  statically. Without the word the log says the guard is skipped for that reason.
- **The story save refused** (`romevi-game/src/saves.rs`, always): `_REQUEST_AUTO_SAVE`'s call to its
  worker (`+0x4460FCE`, `E8 8D 0C 02 00` to `+0x4481C60`) and `_REQUEST_SCRIPT_SAVE`'s
  (`+0x446119E`, `E8 4D 06 02 00` to `+0x44817F0`) are replaced by one that answers 0, what the
  workers answer while a load is pending (the byte `+0x9DF77C0`). The pause menu's save row
  starts one with no native: its page calls `+0x28BBCF0` (0 saves, anything else loads) at
  `+0x2351A26` (`E8 C5 A2 56 00`); that call answers 0 for a save and passes a load on. After a
  refused save the framework's own notice says for a moment that the game can't be saved on a server
  (`romevi-client/src/pages/notice.rs`). The log
  says `saves: _REQUEST_AUTO_SAVE answers "not now"`, one line for each.

  **What was read** (static; not tried in the game). Everything the game stores goes through
  one queue of jobs: `+0x58E20F0` is the only function that puts one in the ring at
  `+0x78CCCA0`, called from 23 places. A job has its kind at `+0xC` and its work in its vtable.

  | Job | Kind | Started by | What it does |
  |---|---|---|---|
  | `+0x289FA50` | 0x10 | `_REQUEST_AUTO_SAVE` | stores the auto save |
  | `+0x28B80B0` | 0x0C | `_REQUEST_SCRIPT_SAVE` | stores the story save |
  | `+0x2899EB0` | 0x0B | the pause menu, `+0x28BBCF0(0)` | stores the story save |
  | `+0x289F070` | 0x16 | `_QUEUE_SAVEGAME_OPERATION(0 or 1)` | copies the story's data to one of two snapshots in memory, marks it at `+0x78B2678`; none of its steps reaches the storage |
  | `+0x289EA00` | 0x19 | `_PLM_QUEUE_SAVEGAME_OPERATION_WITH_PARAM` | puts a snapshot back into the game |
  | `+0x59EB0C0` | 0x18 | `_PLM_QUEUE_SAVEGAME_DELETE` | drops a snapshot |

  Only the first three and `+0x289F070` run the steps that gather the story's data
  (`+0x289A320`, `+0x289A3F0`), and each of the first three has one starter. So the game's code
  starts no story save without a native or the pause menu; on the way out (`+0x28B7C10`) it only
  finishes one under way. The queued operations are the missions' checkpoints (69 calls in 13 of
  the game's scripts) and are left alone.

  Not story saves, and left alone: the player's settings and profile (`+0x27D7F00`,
  `+0x27D7F30`, started by the settings' own update `+0x1D24C80`). They make the containers
  `SettingsProfileSettings` and `Player` in a run's save folder, so that folder is not empty.
- The story's ending below stays: it makes free roam whatever the story script does, and it is
  the fallback while the continued start is off.

## Free roam: ending the game's story

A fresh online save starts the game's story. The previous framework's `story_isolation.rs`
(`leonida-client.dll` 0.1.15, sha256 `2a24efd2…edc0f`: readiness `0x1801EA860`, sweep `0x1801EB980`,
settle timer `0x18019E1E0`, thread list `0x1801A1270`) kept it from running by ending every
other script thread each frame. That also ended the story's own script, which the pause menu and
the map need, and cut missions off instead of letting them leave, so the game still held one as
current. `crates/romevi-game/src/script/story.rs` keeps the readiness gate and keeps the story out the
game's own way:

1. **Ready**, all at once:
   - the position native 91 gives (three f32 packed into the first result slots: x, y in slot 0,
     z in slot 1) is finite and within 50 m of the local player's pose in memory;
   - native 78 answers nonzero;
   - native 80, called with the player index native 39 gives (≤ 255), answers nonzero;
   - natives 79 and 90 answer zero.

   All take no arguments except native 80 (one). The old framework called their handlers directly
   at `+0x4501320` (39), `+0x3CD2F10` (91), `+0x3CCE040` (79), `+0x3CD48C0` (78), `+0x4503310` (80)
   and `+0x445FE00` (90).
2. **Settled** 500 ms after the game asked to take its loading screen down (the join hold holds
   the screen and notes the ask: `docs/design/GAME-HOOKS.md` section 8), so the opening
   mission's cutscene never plays; or else, when the screen could not be held or the ask never
   came, once ready for 2 seconds without a break. From then on it stays settled.
3. **Plan**, every frame once settled, inside the framework's scope: read the game's script
   threads (its id -> thread table: size at `+0x98C1840`, `{u32 id, u32, u64 thread}` entries at
   `+0x98C1848`) and take those with an id, other than the framework's, whose state is 1 or 2:
   - **keep** the game's story script `story000` (hash `0x5B5EEFFE`) and every thread of the
     other kind (vtable `+0x655EFE0`: the per-entity animation scripts, such as `B407AF85`).
     `story000` runs the pause menu and the map: of the programs that run as threads, only it
     imports their script library (`17CA1D94`: `_LAUNCH_GAME_MODE`, the page callbacks, the
     "map" and "pause_menu" apps) and the pause-map messages (`0E8E47D1`). Ended, the map does not
     open;
   - **ask** each other script thread (vtable `+0x6308290`: the missions, the shop, ...) to exit,
     once per thread: `_REQUEST_THREAD_EXIT` (`0xA8529B93821B9BCE`, handler `+0x4461290`, worker
     `+0x44815E0`) only sets the thread's exit request (thread `+0x3A8 = 3`), which the game's
     scripts poll with `IS_THREAD_EXIT_REQUESTED`; they clean up (the current mission, cutscenes,
     the UI state) and end themselves. The game's own script launcher (`08D17348`) does the same:
     ask first, end as the last resort;
   - **end** (native 95, the thread id) a thread still alive 10 s after it was asked, logging
     `free roam: script XXXXXXXX did not leave when asked; ended`. After each, check the
     framework's thread is still state 1, priority 100, with a context. If the game will not take
     the exit request (another build), the thread is ended at once.
4. **Isolated** after two plans in a row find no script thread alive but `story000` and the
   framework's; a script that appears later makes it not isolated until it is gone.

**The game's own respawn is held.** `story000` runs the player's life too, a state machine of the
launcher library (`08D17348`, built at code offset `0x8CB854`): playing (update `0x8CC4C7`), dead
(`0x7F8F21`), the respawn (six states: a place looked for, the player resurrected and moved, a scene,
the fade in), and a last state that gives back the controls, the clock, the fade and the effects
(`0x8CE0E3`). Dead shows the death screen (`0x7E258F`), which shows for 3.5 s, fades to black and is
over about 7 s after the death; the respawn follows. A player who is alive again before that goes
straight to the last state and is not moved. `romevi-game/src/respawn.rs` changes seven places of that
code on a server, all or none, each checked byte by byte: dead never goes on to the respawn, the death
screen does not fade by itself, and alive again there is no fade. So the server's spawn alone brings a
player back, also with `death_system` off. It is checked once a second and logged as `respawn: ...`. The
way to single player starts the game anew, where nothing is changed. Read in the script's code; not yet
seen in the running game.

From the first plan on, the game may start no script by name but `story000` (which also covers
the framework's own start of its copy), the pause menu's Photo Mode and the one street event this
game may host ("Street events" below). Every start by name goes through one call:
`START_NEW_SCRIPT_WITH_NAME_HASH` (`+0x3DDF420`) calls its worker `+0x3DDF4F0` at `+0x3DDF4AB`
(`E8 40 00 00 00`; name hash in `ecx`, the boxed arguments in `rdx`, the entry key in `r8d`;
the new thread's id in `eax`). That call is the worker's only reference in the image.
The entry key says at which of its entries the program begins; a street event has one entry for
each of its places on the map. The thread keeps it at `+0x2E8` (its start, `+0x1C18340`, copies
the start's descriptor there). Before a thread starts, `+0x3DEBBD0` looks the key up in the
program's entries (their count at program `+0xC8`, the entries at `+0x100`, 12 bytes each: key,
code offset, argument cells) and starts nothing when there is no such entry, or when the boxed
arguments do not fill exactly its cells. So a program whose entry takes an argument, as every
street event's does, cannot be started without one: the native answers 0.
`romevi-game/src/hooks/starts.rs` replaces it during attach, hooks switch or not: a refused start
answers 0, which the game's scripts already treat as "no thread", and each refused hash is
logged once (`free roam: start of script XXXXXXXX refused`). The story does not move on when a
mission leaves (leaving is not completing), so it tries the same mission again: expect one such
line for the opening mission `72E73A29`. Starts by delegate (`+0x3DDF3E8`) start a thread of the
caller's own program and are left alone. If the runtime refuses the replace (the bytes differ),
one warning says so and a script that starts later is asked to leave like the others.

A program the start hook lets through (the story, Photo Mode `E1B6886F`, one the development
probe names) may start at most 3 times within 1 s (`romevi-game/src/hooks/start_limit.rs`).
Past that its starts are refused, answering 0 the same way, until it has not asked for a whole
second; the first refusal of such a burst logs `free roam: script XXXXXXXX asked to start N times
in a second; refused until it stops`. A script that restarts another in a loop fills its own call
stack, and the game then ends itself at `+0x3DE5877` or `+0x3DE5D73` (both `add rcx,0x38; cmp
rcx,[rbp+0x58]; jb; int3`, frames of `0x38` bytes). Every refused start, by the policy or by the
limit, is also counted per program: one refused 120 times within 10 s logs once `free roam:
script XXXXXXXX keeps asking to start (restart loop)`. Both tables follow at most 64 programs,
the one seen longest ago replaced when full, so the hook allocates nothing.

Only then does the client report `LOADED <epoch> free-roam`. The server lets no one into its world
without it, and removes a player whose game has not reported it within 5 minutes (`ERROR story`).

In free roam the local player is kept in the game's `PLAYER` relationship group
(`frame/player_group.rs`): once a second `GET_PED_RELATIONSHIP_GROUP_HASH` reads the player's
ped, and `SET_PED_RELATIONSHIP_GROUP_HASH` sets `PLAYER` (`0x6F0783F5`) back only when it reads
another group. A body a script gives the player (a new model) can start in another group; then
nobody can be hit or shot, and the enter button takes a back seat instead of the driver's. The log
says `local player: relationship group XXXXXXXX set back to PLAYER` the first time, then each time
the count doubles.

## Street events

The game's own street events are script programs with one entry for each of their places. The
game's chooser runs inside `story000` and asks to start them through the start hook by itself, as
often as every frame. `romevi-game/src/script/events.rs` answers from a table of reviewed programs
(`tools/events/events.tsv`) and from what the server said last (`romevi-client/src/world/events/`,
the orders `worldEvents`, `eventAnswer` and `eventEnd`): this game may host, the kind is on, the
place is free. One event is hosted at a time. The start hook notes the thread; the frame tells the
server (`event.report`), watches the thread and says when it is gone. A refused or
ended event is no longer kept, so free roam's own pass asks its thread to exit and ends it after
its 10 s. The log says `world events: hosting ...`, `... is told to leave (...)` and `... is over`.
No program is on yet: those nobody has tried start only with `events` in `ROMEVI_WORLD_PROBE`.

What the script makes is found at the census of the pools: peds, vehicles and objects (pool kind 4)
near the player that are not of the ambient population and whose `GET_ENTITY_SCRIPT` is the event's
program (`world/events/share.rs`). Two censuses must find one before it is proposed (`Share` in
`event.report`), and its shared copy is then the script's own entity. While the event runs the
framework only reads it for the reports: it sets no task, seat, health, freeze or place, and does
not make it the framework's mission entity (`leave_to_script` of the peds, vehicles and objects).
Which of its people sit where is told when it changes (`Seats`). After the event the framework
takes them over from where they stand.

When the start hook is not in (another build), the game says so in `event.report` and
hosts nothing.

## Game systems, and the place categories the framework holds

The server's `features` order (schema 2, protocol 20) carries each game system by its setting's
name (`romevi_session::features::SYSTEMS` lists them with their defaults). Once free roam has
begun, `romevi-client/src/world/systems/` carries them out from the frame (right after the
places' step):

- **Keys** (`controls.rs`): `phone`, `phone_camera`, `weapon_wheel` and `emote_wheel` off,
  and the story's character wheel always (it is no game system since protocol 30; the switcher of
  resources, `gameui/switcher/`, reads its key before it is disabled), run
  `DISABLE_CONTROL_ACTION(0, action, true)` every frame for
  `INPUT_PHONE` (`0x4CF871D0`), `INPUT_PHONE_CAMERA_TAP` (`0x360F061B`), `INPUT_OPEN_WHEEL_MENU`
  (`0xAC4BD4F1`), `INPUT_SHOW_SWITCH_CHARACTER` (`0xF72F6DE8`) and `INPUT_OPEN_EMOTE_WHEEL`
  (`0xE2B557A3`): each the joaat hash of the action's name. The game UI for resources disables
  `INPUT_PHONE` the same way while a menu is open. A phone already out stays out.
- **Law and stunts** (`law.rs`): `police_incidents` off runs `_SET_FORCE_SUPPRESS_INCIDENTS(true)`,
  `_SET_INVESTIGATIONS_SUPPRESSED(true)` and `SET_CREATE_RANDOM_COPS(false)`; `stunt_jumps` off
  `SET_STUNT_JUMPS_CAN_TRIGGER(false)`. Told on the change and again every second while off,
  the opposite once when turned on; never touched while it was never off. The first two natives
  carry proposed names (the game's scripts call them together); their effect is unchecked.
- **The player's game settings** (`frame/game_settings.rs`): while the game is in a server's world,
  the three calls of the game's "reduced damage for this vehicle" (`+0xDBC220`, the only reader of
  the setting `reducedPlayerVehicleDamage`) are answered by `reduced_vehicle_damage`
  (`romevi_game::reduced_damage`). The kill shot and crash cameras do not start
  (`romevi_game::shot_cameras`): the cinematic controller's calls at `+0xC7590A`, `+0xC75920` and
  `+0xC75936` to its kill shot and crash steps are skipped unless such a shot already plays, and
  the kill context (`+0x4196FA0`) is told it is not valid. The Settings screen's builder gets no
  row for the three settings (`romevi_game::ui::settings_rows`, the call at `+0x239DFFF`; settings
  are known by their field's name hash). No setting is read or written. Unchecked in the game.
- **Aim help** (`frame/aim_assist.rs`, `world/systems/aim.rs`, `romevi_game::aim_assist`): the field
  `aimAssist` of the features (absent: nothing is done) with the system `aim_assist`. See
  [Aim help](#aim-help).
- **The gas stations' Repair row** (`frame/game_settings.rs`, `romevi_game::repair_service`): while
  `vehicle_repair_service` is off on the server, the call of `_ITEMDATABASE_IS_KEY_VALID`'s handler
  (`+0x3E8E030`) to the item database's check (`+0x20A0480`) answers "not valid" for the Repair's item
  key `0xC0381474`, and the game's own answer for every other key. The call's place (`+0x3E8E056`)
  and its bytes (`E8 25 24 21 FE`) were read in this build's image: the call is replaced only
  when exactly those bytes are there. On another build nothing is patched, and while the switch is
  off the stations' shop service is not started in that game (`gas_probe`), which `framework.log`
  says once. Seeing the repair (`world/vehicles/condition_service.rs`): a copy at a station whose
  Repair the player may have bought, shown whole or with its health jumped to full, is said
  repaired (`vehicle.repaired`) and left whole for the server's answer. Unchecked in the game.
- **Combat roll** (`world/roll/`, GPL, with the pose in `romevi_game::roll`): `combat_roll` on
  (off by default) makes Jump while aiming (`IS_PLAYER_FREE_AIMING`, `IS_CONTROL_JUST_PRESSED`
  of `INPUT_JUMP`) a one-second roll. The body glides along the way it moves (or faces), moved
  with `SET_ENTITY_COORDS_NO_OFFSET` each frame; eleven lines ahead of it
  (`START_EXPENSIVE_SYNCHRONOUS_SHAPE_TEST_LOS_PROBE`, `GET_SHAPE_TEST_RESULT`) and the ground
  (`GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD`) stop it at walls, steps over 0.45 m, drops over
  0.7 m and unknown ground. Jump, attack, sprint and crouch are disabled through the roll, aim
  for its first 72 %, while the body is turned back to where it aimed and the aim flag is held
  up for the others. The tumble is worked out from the local skeleton's own bones (legs, arms,
  spine and the bone shared by the torso and hips found by their lengths) and handed to the pose
  hooks as the local player's own target with the stand-ins' (`world/body_poses/show.rs`), so it
  needs the rig learned (the roll has the hooks watch the local skeleton
  every second). A Jump kept for a queued roll that is then refused is given back with
  `TASK_JUMP`. None of it has been checked in the game yet: the actions' hashes for sprint and
  crouch, the headings' unit, the line test's out-arguments, and whether the pose data's
  base bone turns the whole body (the post-compose correction of the code it was ported from is
  not taken).
- **Police** (`world/spawn/police.rs`, with the world's settings each second): `police` off holds
  the wanted level at 0 (`SET_MAX_WANTED_LEVEL(0)`, and `CLEAR_PLAYER_WANTED_LEVEL` with the
  local player's ped: this game's wanted natives take the player's ped, not a player index). The
  game's own maximum is read once (`GET_MAX_WANTED_LEVEL`) before it is first forced; `police on`
  gives it back once and leaves the game's police alone: each game's own, not shared.

- **The character** (`body.rs`, every frame): `stamina` off reads
  `_GET_STAMINA_DEPLETION_MULTIPLIER`, sets it to 0 with `_SET_STAMINA_DEPLETION_MULTIPLIER` (the
  value it had is kept) and refills spent stamina with `_RESTORE_PED_STAMINA` (maximum from
  `_GET_PED_MAX_STAMINA`, value from `_GET_PED_STAMINA`); on again, the kept drain is given
  back. Focus has no switch: in free roam on a server both special ability slots (0 and 1) that
  `IS_SPECIAL_ABILITY_ENABLED` says are on are disabled with
  `_SPECIAL_ABILITY_SET_DISABLED(ped, slot, true)`, every frame (the owner's decision: no
  player may slow a shared world; the shared clock keeps time at full speed besides). Kept per ped: a new ped starts as the game made it. The underscored
  names are proposed ones; their effect needs checking in the game.
- **Trunks** (`trunks.rs`, at each census of the vehicle pool, `game/census.rs`): `trunk_loot`
  off gives every car the census finds, once (by pool handle), the loot table `joaat("empty")`
  (`0xBBD57BED`) with `SCRIPT_OVERRIDE_ENTITY_LOOT_TABLE_PERMANENT`, at most 32 cars a census,
  through the car's script value (`hooks::entity_value`). Permanent for that car; on again, the
  cars seen are forgotten. That the table exists and keeps a trunk empty needs checking in the
  game.
- **The radio** (`radio.rs`, the hashes in `radio_lists.rs`): `unlock_radio` on opens the station
  and the track lists a new game keeps locked, eight lists a frame, with
  `UNLOCK_RADIO_STATION_TRACK_LIST` and `_UNLOCK_RADIO_STATION`; only what reads locked, and
  exactly that is locked again with `LOCK_...`. The radio manager is `[+0xAB5CDF8]`: station
  pointers at `+0x40`, their count at `+0x840`, the open ones' at `+0x964`. A station's data (at
  its `+0x360`) has its hash at `+8` and its flags at `+1`: bits 2 and 3 are 1 when locked, bit 4
  hides it from the wheel (radios of places); its track lists' count is at `+0x3C`, 12 bytes each
  from `+0x40`. A track list's flags, at `+1` of its data, are 1 in bits 0 and 1 when locked. In a
  memory image of the game in free roam: 141 stations, 23 not hidden, one of them locked, and 66 locked
  lists on the others. Unlocking a list also puts its hash
  in an array of the audio's own (count at `+0x75A0E3C`, pointer at `+0x75A0E40`); the audio's
  reset (`+0x2430230`) locks each of them again and empties it, and no other code was found to
  read it. All the same, nothing is opened unless the game's story saves are refused
  (`romevi_game::saves::refused`).
- **Bodies** (`bodies.rs`, at each census of the ped pool): `body_loot` off marks everyone dead
  (`IS_PED_DEAD_OR_DYING`) or knocked out (`IS_PED_INCAPACITATED`) as fully looted
  (`_SET_ENTITY_FULLY_LOOTED`, bit 16 of the entity's `+0xEC`, which about 25 places of the game's
  interaction and loot code test), and takes its own marks off when they are up again or the
  system is on. `weapon_drops` off answers no at `+0x1A4C6C0(ped handle)`, the question the game
  asks before a ped's weapons fall: from the request when it goes down (`+0x14FD3BE`), from the
  deferred drop (`+0x43C185E`) and in the drop (`+0x1A4BFDC` in `+0x1A4BFB0`, which goes through
  every weapon of its inventory). It also skips the one call (`+0x25236E1`) to the drop of a weapon
  shot out of a hand (`+0x5BB2250`). `SET_PED_DROPS_WEAPONS_WHEN_DEAD(ped, reasons, on)` sets
  (`on` true) or clears bits of a byte that are reasons **not** to drop: 1 when dead, 4 when
  knocked out, 2 when shot out of the hand (what 8 is for is not known); the native's name says
  the opposite. `MAKE_PED_DROP_WEAPON` and its GUID form do not ask the question. Read from the
  code; not seen in the game.
- **The world's items** (`world_loot.rs`, a look at the object pool every half second while off, with
  `romevi-game/src/entities/world_loot.rs`): `world_loot` off hides (`SET_ENTITY_VISIBLE`) every
  object of the map whose model gives something of worth, at most 64 a look, and closes one the
  game had made a pickup already (`SET_PICKUP_NOT_LOOTABLE`). The models come from the game's own
  tables: 2,051 model records, of which those with one of nine pickups count, and the models with
  one of five loot configurations; guns have no record, so the fifteen stand-ins the map lays them
  out with, and any object of the map that is a weapon by its component, count too. The game's step that makes an object something to take
  (`+0x2F7C7C0`) passes over a hidden one, so it is stopped there. The map's safes and lockboxes
  get the state `empty_safe` (`_SET_ROBBERY_SAFE_STATE`), the one the game's scripts give a robbed safe; state 0
  gives them back their own contents. Only objects of the map (owner 12 or 15) that nobody holds
  are touched. The log counts what was done and names, by owner, objects of the same models that
  were left. **The stores** have systems of their own (`gun_shop_loot`, `jewelry_store_loot`,
  `shop_loot`), told by the inside the item stands in: its model key is looked up in
  `world_loot/stores.txt`. **Cash registers** (`register_loot`) and locked cash drawers (with
  `safe_loot`) have their money set to none with `_SET_ENTITY_ROBBERY_INFO`, and set back
  (`world_loot/tills.rs`). The server resolves what follows `world_loot`
  (`romevi-server/src/world/features/follows.rs`); the game is told each as it is to be. Read
  from the code, the scripts and a dump; not seen in the game.
- **The HUD** (`hud.rs`, once a second, with `romevi-game/src/hud.rs`): `money_hud` off hides the
  cash and the bank, `health_hud` off the health bar, `stamina` off the stamina bar; the focus bar is always hidden. The HUD manager
  (pointer at image `+0x78AEED0`) holds a node of visibility rules per element (pointers at
  `+0x20`, by slot); one rule of each node is an "any of" condition (vtable `+0x61B0E60`) with an
  array of conditions and its 16-bit count at `+0x10`. Hiding writes that count as 0; showing
  writes back the game's count. Slots, rule counts, the rule and the number of conditions per
  element are KeepMyHUD v1.0.1's (cash 5/1/0/14, bank 7/2/1/13, health 62/2/1/10, stamina
  63/3/2/11, focus 60/3/2/9). Every pointer, kind, slot, count and the vtable are checked first, and only the
  game's count or 0 is ever changed. The pause map's cash and bank are not touched.
- **The game's screens** (`screens.rs`, once a second, with `romevi-game/src/screens.rs`):
  `game_hud` off takes the movies named `hud` out of the game's UI draw list, `minimap` off those
  named `minimap`. The list is `{u32 capacity, u32 count, u64 items}` at `+0x74F76A8`; its
  register (`+0x102D800`, grows it when full), unregister (`+0x102D8E0`) and draw pass
  (`+0x542F160`) all hold its lock `+0x74F7688` (enter `+0x4B40`, leave `+0x4D9DAB0`, `rcx` the
  lock). A movie has the vtable `+0x61B4FA0` and its name's `char*` at `+0xB8`. The edit runs
  under the lock: the movies taken out are kept aside, the gap closed; given back they go to
  their old places in their old order, as far as the capacity lets (a movie whose object is no
  longer a movie of that name is dropped: the game freed it). The unregister is never called (it
  frees the movie). Its bytes, which name the list, the lock and both functions, are checked
  before anything is read. Each movie name is logged once when first seen (`screens: the game
  draws "name"`); the dump had 12: `hud` (4), `minimap` (2), `generic_movie` (6). Outside free
  roam or a session, every movie kept aside is given back.
- **The death look** (`effects.rs`, every frame, with `romevi-game/src/effects.rs`):
  `death_filter` or the whole `death_system` off, while the local player is dead (`IS_ENTITY_DEAD` of `PLAYER_PED_ID`) and for
  5 s after, every running effect of the death look is stopped. The running effects are a list:
  first node at `+0xAB76268`, end `+0xAB76270`, next at `+0x108`, group u32 at `+0xEC`
  (`+0x29101F8`), hash the u32 two pointers deep from the node's first field (`+0x28E0047`),
  walked at most 256 nodes. The stop `+0xB2C820(hash, group)` queues the stop under the effects'
  own lock. The death look is taken to be every effect of group `0xC` and the hashes `27728287`
  and `27B86BE7` of group 0: to confirm in the game. At each death the running effects are
  logged (`systems: death: effects running: hash/group, ...`).
- **The minimap kept on** (`minimap.rs`, once a second): `minimap_auto_hide` off tells
  `_SET_SHOW_MINIMAP_OVERRIDE(true)` (handler `+0x44C3CF0` -> `+0x44ED850`, a byte at `+0x488` of
  the object `+0x178A960` gives) on the change and every second; on again, `false` once. A
  player whose own minimap setting is 2 (off) is left alone: the setting is the u32 at `+0x330` of
  the block the vtable slot `+0x48` (`+0x5073A10`, `lea rax,[rcx+0x848]`) of the object at
  `[+0xAAD3CE0]+8` gives (0 always on, 1 dynamic, 2 off: to confirm in the game). The override is
  the path that shipped; whether it keeps the minimap on needs checking in the game, and if not,
  the fallback is writing that setting.
- **The story's doors** (`doors.rs`, every 2 s, with `romevi-game/src/doors.rs`):
  always open on a server, no switch. The step reads the door map at `+0x7C22880` (u32 group count, groups at `+8`; a
  group is 16 control bytes, bit 7 empty, then 16 slots `{u64 hash, u64 record}`, 272 bytes; at
  most 4096 groups). A record (vtable `+0x633F2B0`) has its hash at `+0x10`, what
  `_GET_DOOR_FROM_HASH` gives and the door natives take, and its flags at `+0x34`, bit 0 locked.
  The flags are worked out from thirteen layers of (mask, value) at `+0x40 + 8 * layer`, the
  highest layer that has a bit deciding it, so writing `+0x34` does not last. Each locked door is
  asked once with `_SET_DOOR_FLAG_ENABLED(door, 0x10, false)`: its worker `+0x3CDE210` sets bit 0
  (`+0x30AA6B0` maps `0x10` to it) in layer 4, the scripts'. In the memory of a running game 373
  of 411 locked doors were locked by lower layers and should open; 38 were locked by layers 5, 6
  and 8 and should not. Doors the server locks with the `Door` class are left. Outside
  free roam the same native locks exactly the doors asked. Needs checking in the game.
- **The census**: when one of those five systems changes, and at each death, one line lists the
  movies, the running effects, the minimap setting and the count of locked doors (`screens:
  movies [...]; effects ...; minimap setting N; locked doors N`).

- **The game's prompts** (`prompts.rs`, once a second): each `*_prompt` system off runs
  `_MODIFY_PLAYER_UI_PROMPT(PLAYER_ID(), action, 0, true)` for each of the game's player-action
  ids it names (calling a vehicle `00E75FEE 9AF25B12 7E51FE40`, a trunk's thirteen, ...: the
  table is in the file); on again, the same with `false` once. Never touched while never off.
  The natives table names the last argument `disabled`; which value means off, and what the
  third argument chooses, are unchecked in the game.
- **Personal vehicles** (with the places' holds, `world/places/categories.rs`):
  `personal_vehicles` off holds the category `C7C927AF` (the hash of "playervehicles") as the
  framework holds the cash machines'; what that takes away in free roam is unchecked.
- **The Wasted screen** (`wasted.rs`, every frame, with `romevi-game/src/wasted_screen.rs`):
  `wasted_screen` off, while `IS_PED_DEAD_OR_DYING(PLAYER_PED_ID(), true)`, sets the switch of a
  hook put in at attach on the function that runs each render phase (`+0x43C3890`, entry
  `8B 51 18 48 8B 41 08`): the entry jumps to a stub near the title that returns at once for the
  HUD's phase (30, the record's `+0x1C`) while the switch is set, and otherwise runs the moved
  bytes and goes on. `ANIMPOSTFX_STOP_ALL` takes the red screen. Cleared the frame the player
  lives, the switch is on, or free roam ends. Ported from FasterMP; unchecked in ROME VI.

`robberies` is carried in the order but changes nothing yet: the robberies are programs of their
own, which free roam refuses.

**A far teleport** (`world/spawn/trip.rs`, carried out by `travel.rs`). A teleport order to a
place 150 m or more away goes in stages; nearer ones are one `SET_ENTITY_COORDS` as before. The
body (the player's ped, or the car they drive) is held with `FREEZE_ENTITY_POSITION`, put 300 m
above the higher of the two ends over the start for 1 s, then over the target, with
`SET_FOCUS_POS_AND_VEL` and `REQUEST_COLLISION_AT_COORD` loading it. Once
`HAS_COLLISION_LOADED_AROUND_POSITION` reads true for 0.5 s (and at least 1 s above it; at most
15 s) it is put on the target, and once `HAS_COLLISION_LOADED_AROUND_ENTITY` reads true for 0.5 s
(at most 5 s) it is let go and `CLEAR_FOCUS` gives the streaming back to the player. A new
teleport, a spawn, leaving the server's world or the body disappearing ends a trip where it is.
Each stage is logged in `teleport:` lines.

**The framework's own holds.** `_SET_HELD_LOCATION_CATEGORY(category, held)` is the game's own
way of taking a category of places off the map: a hold belongs to the thread that set it, and a
category stays held while any thread holds it. The story holds 14 categories and never releases
them in free roam; the places' step releases each in the story thread's own scope
(`world/places/holds.rs`). A category whose switches are all off (`world/places/categories.rs`):

| Category | Hash | Governed by |
| --- | --- | --- |
| atms | `1C7A8485` | `atms` |
| shops | `3BCF3E4C` | any of the nine shop switches |
| realestate | `8A6A62BF` | `real_estate` |
| activitylocations, activitylocation | `BD25851A`, `9559B6BD` | `activities` |
| basketball | `602F31AB` | `activities` |
| collectibles | `9E20C73C` | `collectibles` |
| stunts | `84ED18E1` | `stunt_jumps` |
| photoops | `ACEB78B8` | `photo_ops` |
| rentals | `2C71251F` | `rentals` |

is not released, and is held by the framework's own thread too (`world/places/own.rs`), in its
own scope, once; turned on again, that hold is released once. The names are ours: the joaat hash
of each word matches the category. The other five categories the story holds (`255E422A`,
`C8D95C91`, `676EB230`, `47D19306`, `D52D0355`) have no name and are released as
before. The holders' read every 5 s sets the framework's own entries aside from the story's (its
thread id is the framework's) and notes them: an own hold a later read no longer lists (a new
session, the thread started again) is made again. Logged as `places: holding atms (1C7A8485)
(own): atms off`. Whether a hold also stops a cash machine or a shop from working, or only takes
its icon off the map, needs checking in the game.

**Two readings of a listed category.** The native's name and the two lists fit two readings:
a listed category is *held* off the map (the framework's reading above), or the category's world
system is *switched on* while it is listed (then the story switches 14 systems on, and taking its
entry away switches one off). Both cannot be right, and only the game tells them apart: at one
cash machine with `atms on`, then `atms off` on the console, note the icon on the pause map, the
prompt at the machine, whether its menu opens, the `places:` lines and what
`_GET_HELD_LOCATION_CATEGORY(0x1C7A8485)` answers. The answer is one constant,
`LISTED_MEANS` in `world/places/categories.rs` (`Listed::Held` today, unseen in the game). If
the machine works with `atms off` and is dead with `atms on`, it becomes `Listed::Enabled`: then
the story's entries are left on while a switch is on, taken off in the story's scope while all
its switches are off, the framework lists a category itself while a switch is on (so a switch
turned on again works after the story's entry went), and the five unnamed categories are left as
the story lists them. That turns every governed switch the other way round, the shops', the
rentals' and the rest's too, and each needs a look in the game again. If the icon follows the
switch but the machine can be used either way, the lists are only the map's, and closing the
machine needs the game's prompt for it switched off as the prompt systems are (its action id is
not known yet).

## Aim help

Read in the image of build 1.0.2.1 and a memory dump. A player's settings for it are the group `targeting`
(six fields: `lockOnModeOnFoot`, `aimAssistModeOnFoot` and four whose names are not known). They are left
out of the Settings screen (`settings_rows::TARGETING`) while the server decides and this game carries it
out; none is read or written.

| What | Where | What the framework does |
| --- | --- | --- |
| The lock-on mode in force | `+0x954900`: the forced mode (`+0x6D31898`, -1 for none), else the player's setting | `SET_PLAYER_TARGETING_MODE(mode, false)` on a change and every second while forced, `-1` once to give it back (`world/systems/aim.rs`). Modes: 0 full, 1 assisted free aim, 2 free aim |
| The strength, 0.0 to 1.0 | `+0xE9F1F0`: a table by the player's level. Six callers: the stick near a target (`+0x422B537`, `1 - a * b * strength`), what the stick's curves are built with (`+0x422F2E6`, `+0x422FDB4`), two questions that are "no" at 0 (`+0xE9EFE8`, `+0xC4700D`), and `+0xB3B2E` | All six calls replaced: 0 when off, the server's percent with a preset, the game's own times the percent with `player` |
| Bent shots | `EnableBulletBending`, byte 7 of the preset's data (`+0x52E3B10` gives the data in force), read at `+0x25281F2` and `+0x352FA86` only. On in all three presets | Off: both calls get 1064 zero bytes of ours. The game's data is not written |
| Seconds a player's own setting adds to the lock | `+0x3518D00`, its one call at `+0x35180E5` | 0 when off or with a preset |

The three presets are blocks of `CPlayerPedTargeting__Tunables` (`+0x9E33DA8`). Their lock holds 2.5 s
(full), 0.33 s (assisted free aim) or not at all (free aim). Free aim alone is therefore not "no help": the
stick is still slowed and shots are still bent.

Each part (`romevi_game::aim_assist::install`) checks the first bytes of its function and every call it
replaces, and leaves all of them when one is different. A part that is not in answers as the game does; the
log says so at the start (`aim assist hook ...`) and again when a server asks for it (`aim assist: ...; NOT
carried out`), and the player's rows stay in the Settings screen. A server that does not send `aimAssist`
(before 1.0.2) changes nothing.

Seen in the game (build 1.0.2.1, a scripted gamepad): the forced mode goes to 2, 1 and 0 with off and
free aim, assisted free aim and full; the player's own values keep their bytes; the rows Targeting, Aim
Assist Strength, Shooting Assist and Drive-By Assist are gone while the server decides and there with
`player`. The same push of the stick across a person 8 m away turned the camera by 0.031 to 0.032 rad/s with
the help off, 0.022 with free aim at 100 %, and also 0.022 at 50 %: that slowing is even over the whole way,
so it follows one of the two questions that are "no" at 0, not the factor `1 - a * b * strength`. At 0 % it
was as fast as off.

Not proven in the game: that no shot is bent with the help off. Shots 0.6 m and more beside the person went
straight, but they did so with free aim at 0 % too, so nothing was bent in either case. The lock of the two
assisted presets was not seen: the person stood behind the corner of a wall in that part.

Not known: whether the sticky reticle (`StickyAim...`) and melee's turn to the opponent are left with the
help off; neither was traced.

## Making peds and vehicles

The game has no `CREATE_PED`, no `CREATE_OBJECT` that gives an object, and no
`GIVE_WEAPON_TO_PED`. Its scripts create entities, and give items, with async natives that
return a task; the entity is in the task once the game finishes it, some frames later.
`romevi-game/src/entities/spawn/` does it the way vicehook found for this build (MIT, Ethan Aldrich:
`external/vicehook`, `docs/SPAWNING.md` and `src/spawn.cpp`):

- `VI_CREATE_PED_ASYNC` (`0x84FAC91ED5FE7B56`, `+0x4BC8CF0`), 14 cells: the 64-bit model key,
  position, heading in radians, `1, 0, 1`, an unread cell, a per-call number (0), `-15793149`,
  `1`, two cells `0, 0`, and the calling program's token for the ped task type
  (`0x50C400F33D4A0D55`).
- `VI_CREATE_VEHICLE_ASYNC` (`0xE964952958DEF7B3`, `+0x4A80260`), 14 cells: a 96-byte block
  (model at `+0x00`, `-1` at `+0x1C`, position at `+0x20`, heading at `+0x30`, flags `0x10100`
  at `+0x38`, `-1.0` at `+0x54`), a cancel token (0), and the token for the vehicle task type
  (`0xB160382E3F59FF92`).
- `VI_CREATE_OBJECT_ASYNC` (`0xB5D931480F975EE7`, `+0x4C129C0`), 11 cells: the model key,
  position, `0, 1`, an unread cell, `0, 0, 0`, a cancel token (0), and the token for the object
  task type (`0x5A67CA801EB43EC7`).
- `VI_GIVE_ITEM_TO_PED_ASYNC` (`0xF6B90B9A3B4F8493`, `+0x4A87F20`), 10 cells: the ped, a
  48-byte request in six cells (item key at `+0x10`, mode 2 at `+0x18`, amount -1 at `+0x1C`,
  reason `joaat("Default")` at `+0x24`, the rest 0), a cancel token (0), and the token for the
  give task type (`0x8DD851918FCDCCA4`). A weapon's key is the hash of its upper-case
  `WEAPONSPEC_` name. The task holds no entity: its error at `+0x20` is 0 when given.
- The token: the program is the framework's own script thread's (thread `+0x270`, the program
  object the game binds a thread's context to: `+0x4F67770` copies it to the context's
  `+0x20`), the same whichever of the game's worker threads ticks. The program's type ranges
  are 24-byte entries (count `+0x144`, entries `+0x148`): `{module, _, first token, end}`; a
  module's type records, 136 bytes each with the type hash at `+0x10`, are at
  `[module + 0x30]`. The token is the matching record's number.
- The calling program, as the game finds it: the create and give natives turn the token into a
  task type through the worker thread's script context (the game's thread block, TLS slot 13,
  `+0x1478`), whose method at vtable `+0x20` (`+0x3DD2E0`) walks the context's stack of script
  frames down from `[ctx + 0x48]` to the first live one (`[frame + 0x18]` not 0) and gives its
  program (`[frame + 8]`); `+0x192D3C0` and `+0x4BEC380` call it. The framework's scope runs no
  script code, so that stack is empty (the dump shows `[ctx + 0x48]` one frame below the stack's
  base, with nothing live below) and the walk finds no program: this is why every give and
  creation failed with "the game's script program could not be found". For the length of the
  native call the context gets one frame of the framework's program as its top
  (`spawn::ScriptFrame`: `+8` the program, `+0x10`/`+0x18` the context's stack addresses
  `[ctx + 0x28]`/`[ctx + 0x30]`, `+0x28` -1), checked through the game's own lookup first, and
  its old top back right after. The rest of those natives' code (six calls deep) reads only the
  context's thread (`[ctx + 8]`).
- The task is held with the engine's strong-handle helpers: pin `+0x381A110 (holder, task)`,
  release `+0x205D410 (holder)`. The pin selects the strong-handle table of handle mode 2
  (`+0x644B10` with mode 2 puts `[+0xABC3B80 + 0xA0 + 2 * 8]` in the thread block's `+0x1470`
  for the pin only), so the held task is found each frame through that global (`+0xABC3C30`),
  whichever thread polls: slots `[+0x1610]`, stride `[+0x161C]`, slot
  `(handle >> 4) & 0xFFFFFF`, low 56 bits. Status byte `+0x12`: 3 running, 5 done; error at
  `+0x20`; the entity's two cells at `+0x28`. A task is released only once done (an early
  release corrupts the heap); one not done after 300 frames stays held.

Every read goes through the runtime's checked read and every call into the engine through the
fault guard, so a wrong guess fails the creation, not the game. ROME VI has not run this in the
game yet: the script program the framework's thread runs must have the create task types among
its records, which vicehook's scripts did. If it does not, stand-ins are not made and the log
says `this script program has no create task type`. A fault inside the create native itself
(were the frame not enough) ends the game, as any native's fault does, naming the native.

Stand-ins are deleted with `DELETE_ENTITY`, which takes the entity by address: the DLL passes it
the address of its own 16 bytes holding the entity (`game/calls.rs`, `Game::delete`). The one
animation native, `PLAY_ENTITY_SCRIPTED_ANIM(entity, &block)`, is called the same way, with
the framework's own 0x90-byte block (`spawn::ScriptedAnim`; its fields are in
[NATIVES-TRACED.md](../design/NATIVES-TRACED.md#the-animation-block)).

## The character switch and the game's portraits

The game's switch is a part of its HUD page (`hud`), in the bottom right corner: two square tiles side
by side, each with a portrait, a line and a ground that are light when the tile is marked, and a dark
cover when it is not to be had. The page fades them in and out and blurs what is behind them. Every
part of a tile is bound to a field of `UiHudDataProvider._characterSwitchData`, an object the scripts
give the UI. A tile's picture is a texture dictionary and a texture, so any picture in the game's store
can be on it. What is fixed is the number: the page has two tiles, written out one by one, and the
object has one set of fields for each, named for the story's two characters. There is no list, no
count and no name in either. (The game has the same tile as a component of its own,
`character_switch_single`, bound to nobody. No page uses it.)

So a server's characters are on the game's own tiles (`romevi-game/src/ui/switch_tiles/`, used by
`gameui/switcher/tiles.rs`), on the story's key (`INPUT_SHOW_SWITCH_CHARACTER`, right on the D-pad), as long as one or two are
to be seen at once. A longer row is drawn by us, in the same corner, measures and colours, and moves with
the highlight when there are more characters than room (`gameui/switcher/layout.rs`).

**The buttons are the story's two.** Its switch is an interaction on the player (`0x044558E2`), whose
definition names the action `INPUT_SHOW_SWITCH_CHARACTER`. The game's control table has that one on right of the
D-pad with a hold, and `INPUT_SWITCH_CHARACTER` (`0x970EED9E`) on RB; its layout for the left hand has the
second on LB. The story's own help says "Hold `INPUT_SHOW_SWITCH_CHARACTER` and press `INPUT_SWITCH_CHARACTER`
to switch characters" (label `9A6EF5ED`), so the switch itself is an option on RB beside the tiles. The switcher
takes both from the game's actions and nothing from the D-pad beyond the first. Read from the game's files, scripts and memory on
2026-12-30.

What the tiles need:

- The object is found by its name in the UI's table of sources, and followed with the game's own
  function, since the scripts' memory may move it. Each field written is told to the UI, as the
  scripts do. The classes of both objects are checked every time.
- `_visibleSwitchCharacters` is 3: 0 and 1 hide a tile, and 2 puts the mark of the story's two
  characters' relationship between them.
- The story's script fills the tiles or takes them down every frame. Two of its functions are made to
  return at once, on a server only (`switch_tiles/story.rs`), checked as the held respawn is.
- Under each tile the page shows a face: the temperament of the story's character (0 burnt out, 2
  furious, 3 grim, 4 calm, 5 to 7 lost for good; with 1 its movie does nothing and the face before
  stays). It means nothing for a server's characters and no value takes it away, so its two elements
  (`OBJ_Temperament`) are made invisible with the UI's own function (`switch_tiles/moods.rs`). An
  element is found from the UI's root through each one's list of children, by name.
- The page has no names, no line and no count. A script may ask for each (`switcher:SetOptions`); they are
  drawn by us left of the tiles, and are off without its word.
- The screen effect of an open switch is the story's. Its slowed time, and the lowered sound (audio flag 38)
  that goes with it, are not there, because the world is everybody's and goes on.
- With `game_hud` off, or where a check fails, one or two tiles are drawn by us too
  (`switcher: drawn by us`). What we draw has no blur behind it, and fades in 0.2 seconds.

Read from the game's files and scripts on 2026-12-28, and the object was read in the running game. Our
characters were seen on the tiles on 2026-12-29.

Its portraits are the game's own. `_STREAMING_PRESET_REQUEST(0xE5D3FEB6)`, then, once
`_STREAMING_PRESET_ARE_ASSETS_READY()`, `_STREAMING_PRESET_RENDER_CHARACTER(name, ped, variant)`
photographs a ped; `_STREAMING_PRESET_GET_CHARACTER_TEXTURE(name)` gives 0 until the picture is
there, then a key that the sprite natives take with the texture `0xA6700457`. Seen in the game on
2026-12-28:

- `name` is any number: it need not be a character of the story's.
- Any ped works, the player's own too, and one that `SET_ENTITY_VISIBLE` hides.
- The picture is square: head and shoulders in studio light, with nothing behind them.
- Every variant from 0 to 3 gives one, each in a pose of its own.

**The game holds eight of them and no more.** It draws each into one of eight pictures (128 bytes each from
`+0x766AD08`, the state at `+0x78`: 3 is free or done, 5 held), which stays taken as long as the portrait is in its
table (`+0x7666A28`). The ninth order waits for ever; seen in the game on 2026-12-29. No native gives one back. A
portrait whose order names a folder goes another way: it is read back from the graphics card, its picture is free at
once, and a job (`+0x2619E30`) writes a PNG. `romevi-game/src/ui/portraits.rs` gives our orders a folder's name as
they enter the table (`+0x308240`). Once the writer (the object at `+0x7666A48`, worked once a frame by `+0xE13020`)
has read the picture back, a thread of ours takes the pixels and the job is never started, so no file is written. The
job has a low priority: while the game streams it waited up to 15 seconds, and no other portrait was made meanwhile.
The portrait is then a picture of ours in the game's picture store, which has room for 9000. The phone's owner has theirs the same way.

**The studio works one order after another**, and up to eight wait in its queue (the object at `+0x875B5A0`: orders of
160 bytes from `+0x60`, how many at `+0x568`; in an order the name at `+0x8` and the state at `+0x18`, set by
`+0x58BEAB0`). State 3 waits until the person and the studio's own scene are ready: 1.3 seconds at least, 1.6 in the
middle. The scene says so for about 0.16 seconds once a second, the first time after 1.5, so a person whose parts are
not loaded then waits a whole second more; which one that will be cannot be told beforehand (the bit the studio asks,
`+0x3D` of the drawing, goes on and off while a person waits). The variants 0 to 3 take equally long and differ in the
pose. After five seconds it gives the order up (state 8), with no picture and no answer to the script. States 4 to 6
photograph and read back in about 0.3 seconds. Measured in the game on 2026-12-29.

**People without a body.** A portrait covers 35 to 50 % of its picture. About one person in ten came out as a few
specks, the hair alone or the shoulders alone, and stayed so however often it was photographed, shown, or dressed again.
What tells them apart is the count at `+0x2C4` of the ped's appearance: the parts left of the random clothes the game
starts a person in, which the look's pieces take the place of one by one. When the last one goes the body is no longer
drawn. It was 0 for all 57 bad pictures and for none of about 200 good ones, and is mostly 0 within 0.3 seconds of the
dressing. The switcher makes another person at once (`world/look/sitter.rs`). As a second check a picture must be covered
where the face and the shoulders are. Why the last part matters is not known. It matters only in the portrait studio:
in the world the count reaches 0 too (shared peds, 13 of 480 dressings; the player's own look, 3 of 50), and the person
is drawn whole all the same (looked at on 2026-12-29: five shared peds, and the player twice), so nobody is made again
there.

Where the pixels cannot be had, the game's own picture is shown and six looks at most have one. The switcher then
asks for the texture again as it draws, says in the log when one is gone (`switcher: the game lost the portrait`), makes it again
twice, and then shows its outline.

## Which bone a hit struck

Found statically on 2026-12-14 (disassembly of the supported executable); **not yet seen in the
game**. Code: `romevi-game/src/hooks/decode.rs` (`bone_of`), the table in
`romevi-session/src/bones.rs`.

**Bone tags are `joaat` hashes of the bone names**, 32 bits (not the 16-bit tags of the previous
game). The game's own defaults show it: the `DamageInfo` constructor's caller defaults the bone
to `0x8133DE19` = `joaat("SKEL_Pelvis")`, and `GET_PED_LAST_DAMAGE_BONE` (handler `+0x4BDCFE0`,
worker `+0x4BDD7A0`) writes `0x6686685C` = `joaat("SKEL_ROOT")` before it looks.

**The damage carries a component reference, not a bone.** `DamageInfo+0x68` (8 bytes) is set by
`+0x16A100(out, entity, boneTag)`: it finds the entity's physics instance (`+0x4E258F0`), the
tag's bone index (`+0x10A630`), and that bone's component (`+0x540C4C0` → `+0x4EE3C10`), and
`+0x4E25B10` writes `{u32 instance level handle = [instance+0x10], u16 component, u16 0xFFFF}`.
None is `0xFFFFFFFF_00000000` (the constructor `+0x1F9DE60` writes that first).

**The game turns it back into a tag with `+0x302820(out, reference)`**, the function
`GET_PED_LAST_DAMAGE_BONE` uses on the ped's last-damage reference. That reference (`+0x520` of
the ped's damage record) is copied from `DamageInfo+0x68` (`+0x1A21633` → setter `+0x1A21740`),
and `+0x1F9DFE0`, beside the damage constructor, also passes a reference through `+0x302820` and
compares the result to `SKEL_L_Hand`, `SKEL_R_Hand`, `SKEL_R_ForeArm`, `SKEL_L_UpperArm`,
`SKEL_L_ForeArm`. `+0x302820`:

1. `level = [+0xABBF348]`; entry `= [level+0x28] + (handle & 0xFFFF) * 16`; the u16 at entry `+8`
   must equal `handle >> 16`; the instance is `[entry]`. A component of `0xFFFE` is a special
   kind (refused here).
2. `+0x193D70`: the component counts only when `[instance+0x10] == handle`.
3. When the instance's kind (`[instance+0x155]`) is 2, 3 or 11 to 16: `type = [instance+0x1A8]`;
   bone index = i16 at `[type+0x28] + component * 0x50 + 0x48`; tag = u32 at
   `[type+0x20] + boneIndex * 0x70 + 8`. Other kinds go through `+0x51EE050` (kind 4 only, a
   descriptor at `[instance+0x160]`), which the framework does not follow: those give no bone.

The hook reads this at `Compute`'s entry with guarded reads, while the damage is under way, so
the instance is alive. It works for every damage the hook sees, whoever dealt it: the local
player's, and that of shared peds this game simulates, on players' stand-ins and on shared peds.
A blocked damage (to a stand-in) still has its reference: it is set before `Compute`.

`+0xABBF348` is past the previous minimum image size, so the minimum is now `0xABBF400`.

**The bone table** (`bones.rs`) lists the tags found as constants in the executable, each named
by the bone name whose `joaat` is that tag:

- Lists of a ped's bones in `.rdata`: `+0x633B968` (`SKEL_ROOT`, `SKEL_Spine0` to `SKEL_Spine6`,
  `SKEL_Neck0` to `SKEL_Neck2`, `SKEL_Head`), `+0x6723618` (`SKEL_Spine_Root`, the spine to
  `SKEL_Spine6`, `SKEL_Neck0` to `SKEL_Neck4`, each arm's upper arm, forearm, hand and clavicle,
  each leg's thigh, calf, foot and `Toe0`), `+0x65A8B60` and `+0x651F3C0` (the neck to
  `SKEL_Neck5`, the limbs, pelvis, head), `+0x6DF59F0` (limb chains with `Toe1`, `ToeBase`,
  `FingerBase`, `Finger01`).
- Code constants (the tag's bytes in `.text`): every finger bone `SKEL_{L,R}_Finger{0-4}{0-3}`
  (6 to 19 times each), `SKEL_Jaw` (3), and the roll bones `RB_{L,R}_ArmRoll`,
  `RB_{L,R}_ForeArmRoll`, `RB_{L,R}_ThighRoll` (twice each, on both sides). For scale, `SKEL_Head`
  appears 239 times, `SKEL_ROOT` 174.

This skeleton differs from the previous game's: the spine runs `Spine0` to `Spine6` and the neck
`Neck0` to `Neck5`; the previous game's `SKEL_Neck_1` does not appear at all. The skeleton asset
itself (in the encrypted RPF9 archives) was not read, so a bone that no code or table names is
missing: its hit gives `part` nil. `SKEL_ROOT` is left out on purpose (no part). Weaker
candidates left out: `SKEL_Spine7` (5 code constants), `SKEL_Neck6` (3), `RB_L_ThighTwist`,
`TW_R_Hip` (1 each, likely chance).

Parts: `SKEL_Head` and `SKEL_Jaw` head; the six neck bones neck; `SKEL_Spine_Root`, the seven
spine bones and both clavicles torso; `SKEL_Pelvis` pelvis; upper arm, forearm and their roll
bones the side's arm; hand, `FingerBase` and the fingers the side's hand; thigh, calf and the
thigh roll the side's leg; foot, `ToeBase`, `Toe0`, `Toe1` the side's foot.

To confirm in the game: shoot a stand-in or shared ped in the head, chest, a hand and a foot, and
read `hit.bone`/`hit.part` in a resource's `Player.OnDamaged` / `Ped.OnDamaged` hook. A hit that
gives `bone` 0 means the reference did not resolve (an instance kind not followed, or a component
the game left unset); a nonzero tag with `part` nil is a bone missing from the table.

## The entity pools and seats

The shared streets find the game's own population by reading its entity pools directly, with
guarded reads, no native and no game lock (`pools.rs`, `game/census.rs` in the client). Read on
2026-12-14 with a disassembler:

- **The pool table** at `+0xABBE7C0` holds a pointer per entity type (2 vehicles, 3 peds). The
  seats name peds in the pool whose pointer is at `+0xABB6918`; that this is the table's ped
  pool is to be confirmed in the game (the diagnostic says). A pool's header: the first slot at `+0x00`, the
  slot size (u32) at `+0x08`, the capacity (u32) at `+0x0C`, the slots in use (u32) at `+0x10`,
  a u32 word per slot at `+0x28` and the live mask (u32) at `+0x30`. A slot is live when its
  word has every bit of the mask; bits 17 to 26 of the word are its generation.
  `_GET_NUM_FREE_SLOTS_IN_PED_POOL` (`+0x4E4BC50`, from its handler `+0x4BCB700`) returns
  `capacity - in use` from `+0x0C` and `+0x10` of the pool at `+0xABB6918`.
- **An entity** has its kind byte at `+0x30`, its own handle at `+0x9C` (slot, type in bits 17
  to 21, the generation in 22 to 31) and its population type in bits 18 to 21 of the u32 at
  `+0xE8` (`GET_ENTITY_POPULATION_TYPE`'s worker `+0x3C2FD10`; the script value is a table at
  `+0x6536C64` of this). `SET_ENTITY_AS_MISSION_ENTITY`'s worker (`+0x1852BB0`) takes over
  population types 2 to 5 as the population's own; the framework calls those, and only those,
  the game's ambient population.
- **The seat component** of a vehicle is found by its handle at `+0x4EB3780`: the table at
  `+0xABBF3B0`, 0x238 bytes per entity type; a column count (u32) at `+0x14`, the seats' column
  (u8, `0xFF` none) at `+0x77`, a u16 index per slot and column at `[+0x20]` (`0xFFFF` none),
  and the column's store `{base, stride}` at `[+0x30] + column * 16`. The component holds the
  vehicle at `+0x08` (the low four bits are tags) and sixteen seats from `+0x84`: seat 0 is the
  driver's (the script's -1). `+0x4DB6390` reads a seat: `0x1FFFF` is empty, any other value is
  a ped's slot (bits 0 to 16) and generation (17 to 26) in the pool at `+0xABB6918`.
  `GET_PED_IN_VEHICLE_SEAT` (`+0x4AAE900`) checks the lookup for none. Some vehicles have none.
- **A census** reads a pool's header, its slot words in one read, and `0xF0` bytes of each live
  slot; an entity is kept only when its kind byte and its own handle are those its slot implies.
  The census is not trusted, and nothing is done with it, when the slots marked live differ from
  the pool's count, when the count changed during the read, or when more than half the marked
  slots (and more than four) fail their checks. The log says why once each time the reason
  changes.

To confirm in the game: `framework.log` gets a `census:` line soon after the player is in the
world and once a minute after, with each pool's capacity, count, kept and skipped entities and
population types, the vehicles with and without a seat component, and whether the seats' ped
pool is the pool table's; then `census check:` lines comparing the position read from memory
with `GET_ENTITY_COORDS` for the player's ped and vehicle, and the driver read from memory with
`GET_PED_IN_VEHICLE_SEAT`. Each says `DISAGREE` or `MISSES` when they do not match.

## The native lock, and GET_CLOSEST_VEHICLE

Every native handler takes the lock at `+0xAAD44E0` first (`call +0x4B40`) and lets it go last
(a tail jump to `+0x4D9DAB0`), as `GET_CLOSEST_VEHICLE`'s handler (`+0x4A824C0`) shows. The
lock is a u64 whose high 32 bits are the owner's thread index (`0xFFFFFFFF` free) and whose low
32 count the waiters; its depth (u32) is at `+0x10`. A thread's index is the u32 at `+0x1454` of
the game's thread-local block, -1 until its first lock (in practice the thread's id). Taking the
lock again from the owner adds one to the depth; letting it go takes one and frees the lock at
0; a thread that finds it taken spins, then waits in `+0xA7C330` (`WaitForSingleObject`).

The block is not in the first slot of the thread's TLS array: `+0x4B40` calls a stub of the
game's loader, 0x10000 below the image, `mov rax, gs:[0x58]; lea rax, [rax + 0x68]; ret`, and
reads `[rax]`: slot 13. Read from slot 0, every thread's index is 0, so a native that faulted
holding the lock looked as if it had let go, and the next native on another pool thread waited
forever (the clothing probe of 2026-12-15, in `_REMOVE_CONFLICTING_OUTFIT_COLLECTION_ITEMS`). The
framework (`romevi_game::lock`) follows `+0x4B40`'s call to the stub and decodes the slot from
it, checks that slot's index against the thread's id, and, on the first framework frame, takes
the lock through `+0x4B40`, compares the owner it set with the index it reads, and lets it go
through `+0x4D9DAB0`; `framework.log` says `the game's native lock is checked`, or that it does
not read as expected.

After any fault inside a native, or in the framework's own call under the lock, the game ends
(`platform::fatal::end`): the native may hold the lock, and if it reads let go what the native did is half
done. The log names the resource, the native with its arguments, the fault, and whether the lock
was still held (only believed once the check agreed); the launcher shows the player a short
reason. The lock is not let go.

`GET_CLOSEST_VEHICLE`'s worker (`+0x4AB3780`) runs a filter (`+0x4AAD3A0`) on each vehicle it
finds. The filter looks up the seat component (`call +0x4EB3780` at `+0x4AAD519`) and reads
`[component + 8]` at `+0x4AAD563` with no check: a vehicle without one faults there under the
lock. The framework replaces that call, hooks or not: when the lookup finds nothing, it gives a
blank component whose vehicle is a blank entity of kind 0. The seat count (`+0x4DB6280` through
`+0x4DB62B0`) then gives 0 without reading further (`+0x4DB6310` gives nothing unless the kind
is 2, `+0x562160` nothing unless it is 2 or 3), the seat loop does not run, and the filter
judges the vehicle by its own fields (`+0x4AAD5FE`), as one with every seat empty.

A census entity gets its script value the way the game's natives make one: under the native
lock, `+0x1FBBAC0(vehicle, out, 2)` (`GET_CLOSEST_VEHICLE`'s worker at `+0x4AB3878`) and
`+0x2A6520(ped, out, 2)` (`GET_PED_IN_VEHICLE_SEAT`'s worker); mode 2 makes one when the entity
has none. The value is kept only when the game's lookup (`+0x7BA630`) names the same entity back.

To confirm in the game: a resource's `GET_CLOSEST_VEHICLE` near a vehicle without a seat
component (which models have none is to be found in the game) gives a result instead of ending the game, and `framework.log` says
`GET_CLOSEST_VEHICLE is repaired` at start.

**Seats and gearboxes a native reads unchecked.** `SET_PED_INTO_VEHICLE` (worker `+0x4C03030`)
checks the seat number but not the seat component it looks up (`call +0x4EB3780` at
`+0x4C030B4`, then `mov rcx,[rax+8]`); `TASK_WARP_PED_INTO_VEHICLE` (worker `+0x2145EF0`) the same
(`+0x2145F82`, `mov rcx,[r14+8]` at `+0x2145F93`). Before either runs, the framework looks the
vehicle argument up with the game's own lookup (`+0x7BA630`) and reads its seat component from
the game's tables (`romevi_game::pools::seat_component`): a vehicle without one refuses the call
(`SET_PED_INTO_VEHICLE: argument 2 (...) from <resource> is refused: this vehicle has no seats`);
a value that names no vehicle goes to the native, which tests that. `TASK_ENTER_VEHICLE` reaches
the lookup only through `+0x1A5F680`, which tests what it found, so it is not held. The seat
number itself is held to -2 to 14 (the seat component keeps sixteen, the driver's first).

`_GET_NUM_AVAILABLE_VEHICLE_GEARS` (worker `+0x4AAEC10`) and
`_SET_VEHICLE_MAXIMUM_AND_MINIMUM_GEAR` (worker `+0x4A9CD60`) look the vehicle's gearbox up
(`mov ecx,[rax+0x9c]; call +0x5056860`, which answers 0 for a handle of another kind than
`0x40000` or a slot without one) and read through the answer unchecked (`mov eax,[rax+0xe4]`;
`lea rcx,[rax+0x10]; jmp +0x24E58A0`). The crash guards `vehicle-gears-count-no-gearbox` and
`vehicle-gears-set-no-gearbox` replace each worker whole from its entry (16 and 18 bytes; the
rest of the worker must be this build's too) by a stub that does the same steps with the null
test the game leaves out: no gearbox answers 0 gears, or sets nothing.

`SET_PED_MAX_HEALTH` (handler `+0x4BD9830`, worker `+0x1A448F0`) looks the person's health record up
(`+0x5049640`), has one made when there is none (`+0x52A0C0`) and reads it unchecked at `+0x1A44954`.
The maker may refuse: the kind of person takes none, the person is on its way out, or the store is
full. The crash guard `ped-max-health-no-record` tests the answer there and takes the worker's own way
out (`+0x1A44975`): nothing is set. `SET_ENTITY_HEALTH` on a person does the same at `+0x191D9E0` (worker
`+0x191D9B0`, maker `+0x1A61C00`; guard `ped-health-no-record`).

Why the maker makes none for these people is not known: it has several ways to refuse, and the marks it
asks for first (`+0x4EF4040`) were not set on any of 27 found so on 2026-12-24. They stayed without one for
the three seconds they were watched. `romevi_game::ped_records` reads whether a person has a record; a shared
copy that has none is left alone and made anew.

## The engine's crash guards, and the creation sets

Beside the guards ported in `guards/sites.rs`, `guards/engine.rs` puts in guards for crashes of
the game's own engine code, each checked against this build's bytes (and the bytes of every way
out it takes) and skipped when they differ. Each pointer test is the same piece of code
(`guards/plausible.rs`): not below 64 KiB, 8-aligned, in the lower half of the address space;
a vtable must lie inside the game's image.

Every known crash, guarded or not, with where it faulted, its cause and how it is checked, is in
[CRASHES.md](CRASHES.md), written from `romevi-game`'s crash catalogue (`src/crashes/`). When a
native faults at one of its offsets, the framework's log names the crash.

| Guard | Where | What it does instead of crashing |
|---|---|---|
| `listener-list-first`, `-second` | the listener list's two loops (`+0x4E98E10`, `+0x4E98E60`) | passes an entry that is not plausible or whose vtable is outside the image |
| `dependency-walk-empty-slot` | the dependency walk (`+0x395D5B2`) | reads an empty slot again (64 times, `pause` between: the adder `+0x4ECE180` counts the slot before it stores it), then passes it without the decrement |
| `instance-reference-missing` | the instance reference's fast path (`+0x33820A`) | answers the null the lookup found, without raising its count |
| `instance-reference-callers` | the caller at `+0x51F3713` | leaves through its own early exit on a null answer (the other caller, `+0x1B55BA6`, has no room for the jump) |
| `instance-release-null` | the release (`+0x51F3820`) | returns at once on a null |
| `stream-reference-dead-handle` | the stream reference's liveness test (`+0x4E7F19C`) | marks a dead handle empty (`0xFFFF`) and leaves through the function's epilogue |
| `deferred-command-queue-full` | the command queue's entry (`+0x2425D0`) | drops a command the full ring has no room for, counted |
| `ped-array-first`, `-second` | the ped array's two loops (`+0x6F9AD6`, `+0x6F9C4C`) | passes a ped that is not plausible or whose vtable is outside the image |
| `pending-creation-set-full` | the creation sets' insert (`+0x20A34A0`) | drops a new id when its set is full, counted |
| `new-object-component-copy` | the two calls of the queued job that makes an object from an entity (`+0x389746D` to the component lookup `+0x4F56F90`, `+0x3897478` to the copy `+0xF7F7D0`) | a new object without a component list finds no component, and no copy is made without a target |

`new-object-component-copy` is put in another way (`guards/near_calls.rs`): instead of a jump
over the game's code, the two five-byte calls are made to call stubs of our own, placed within a
gigabyte below the image so the calls reach them. Nothing after the calls changes, so a thread
inside the lookup or the copy while the guard goes in returns to the code it left. Each call must
go where this build's goes, and the instructions around them (`mov rcx,[rdi+0x28]` and the
moves into `rcx` and `rdx` before the copy) must be this build's, or it is left out.

The two counting guards count in memory of their own that lives as long as the process (the
environment variable `ROMEVI_GUARD_COUNTERS` holds its address, so a reload of the framework
finds the same counters); the frame logs the counts once a minute when they grew
(`crash guards: N game commands dropped ...`).

The creation sets (`entities/pending.rs`): the manager pointer at `+0x99AAD30` holds three sets
of `{u32 capacity, u32 count, u32 ids[100]}`, objects at `+0x2F60`, peds at `+0x30F8`, vehicles
at `+0x3290`. The frame reads them once a second and logs `creation: N vehicles wait to be
created (limit 100)` when a set passes half, and again with its peak when it falls under a
quarter. The framework starts no further creation of a kind while that kind's set holds 80 or
more (`game/making.rs`, `PENDING_SET_HEADROOM`); they wait their turn.

To confirm in the game: every guard says `the guard is in` at start; no crash at the sites above
in play with other players, model changes near traffic and a hundred and more vehicles made at
once.

### Guards put in by a near jump

Our absolute jump takes 14 bytes, more than many places of the game's code have in whole
instructions. `guards/near_jumps.rs` puts a guard in by a `jmp rel32` (5 bytes, the rest of the
replaced instructions filled with `nop`) to a stub placed within a gigabyte below the image, as
`near_calls.rs` places its stubs; the stub goes on with absolute jumps. The rules are those of
every guard: only over this build's exact bytes, with the bytes after them and at every way out
checked too; written while every other thread is stopped and none is inside the bytes; a near
jump to a copy of the stub is in from an earlier load and left as it is, any other jump is
another hook's. A branch from elsewhere into the middle of the replaced bytes is what no byte
check can see: each guard's file says what is known of that at its site.

The guards of this kind are listed in `guards/missing_parts.rs`, each in its subject's file. Each
counts what it caught in the engine's counter memory (one u64 per guard after the engine's two),
and the frame logs a guard's count at the first look and when it grew
(`crash guard NAME: N caught since the game started`).

| Guard | Where | What it does instead of crashing |
|---|---|---|
| `entity-update-no-object` | the entity update (`+0x395D732`) | an entity whose object pointer is nothing but its tags goes past the call that reads it, as an entity marked to be passed over does |
| `wheel-car-instance-missing` | a wheel's lookup (`+0x1119BD`) | a car without its instance has nothing found |
| `siren-control-part-missing`, `-2` | two setters of a car's controls (`+0x3D20500`, `+0x121DDE0`) | return at once without the control part |
| `attach-mark-part-missing` | the fastening's mark (`+0x128ACF0`) | returns at once without the part |
| `new-entity-bone-missing` | a new entity's bone number (`+0xBA4B32`) | an empty bone pointer takes the way of a model without that bone (-1) |
| `ped-writhe-part-missing` | `IS_PED_IN_WRITHE` (`+0x44F41A4`) | answers no without the part |
| `task-tree-missing` | the task tree search (`+0x4F3EA40`) | finds nothing without a tree |
| `scenario-task-tree-missing` | `GET_SCENARIO_POINT_TYPE_PED_IS_USING` (`+0x4FEB66A`) | answers 0 without a tree |
| `handle-sweep-shrunk` | the handle sweep's removal (`+0x55057F2`) | a count below the entries still to visit ends the sweep through its own end |
| `timed-value-no-variants`, `timed-colour-no-variants` | the named values' timed reads (`+0x4BDFE`, `+0x4BED4`) | without an array of variants, the value of an unknown entry (1.0) and the table's default colour |
| `stream-reference-add-dead-head` | the stream reference's add, the dead head's `jmp` (`+0x5036E7A`) | a freed old head is taken as an empty one: the new entry starts a chain of its own |
| `job-wait-slots-full` | the job wait slots' search (`+0xC69488`, an `int3`) | sleeps a millisecond and searches again; a pool with no slots still stops the game |
| `loading-screen-before-buffers` | the loading screen's first drawing step (`+0x4FD1C32`) | while the second frame buffer (`+0x77AE318`) has no address, the picture is left out and the draw ends as after a finished one |
| `car-bone-matrices-missing` | the placing of a car's bones (`+0x2F045`) | a car without its bones' matrices takes the function's own way out; its bones keep their place for that frame |
| `prop-holder-gone` | the letting go of a prop held in a scenario (`+0x197B3E1`) | a prop whose holder is gone takes the function's own way out (`+0x197B56D`) and is not let go that once |

Each place but `prop-holder-gone` was read in this build's own image: the bytes, that nothing
branches into the replaced ones, and that each way out leaves the stack and the saved registers
right (for the stream reference's add, the registers its empty way reads; for the loading screen,
that `+0x77AE318` is the second buffer's address). `prop-holder-gone`'s bytes come from a public
crash report of this build and were not read in its own image yet: someone with the game reads the
function around `+0x197B340` (the bytes of every row the guard checks; that no branch lands inside
the five replaced bytes; that `+0x197B56D` is the function's own exit for the stack and the saved
registers as they are at the site; what the `jne` at `+0x197B401` does with an empty holder; that
leaving early leaks nothing). Until then it stays in only over exactly those bytes. Still to see in the game: every one says `the guard is in`, a session with two
games, shared streets, far teleports, fastenings and sirens runs as before, cold starts show the
loading screen as before, and any count that rises is noted with what was going on.

## Every style on every body: the kit store and street people's outfits

From ExtendedShops (https://github.com/iMex6K/ExtendedShops, commit `1e21ca9e`, GPL-3.0), for
the same build (its image size `0xB06D000` and its addresses of the dresser's ped lookup
`+0x526E340` and kit store context `+0x2799490` are ours); ported in `romevi_game::every_style`.

- A style's kit is in the kit store only while something holds it: the story characters' own,
  or an outfit of a street person whose model wears it. `_GET_KIT_CATEGORY(kit)` is 0 for a kit
  not in the store; putting such a kit on is refused.
- Loading a model's first outfit without making the person: the model's info
  (`+0xFB4C70`, `56 57 53 48 83 EC 20 48 8B 3D`, `fn(model) -> info`; outfit count u32 at
  `+4`, outfits at `+8`, the outfit's hash first), the outfit's id (`+0x27946F0`,
  `56 48 83 EC 20 48 89 CE 48 B8`, `fn(out, model, outfit hash) -> out`, a 12-byte request) and
  the request load every outfit load ends in (`+0x7A0E80`, `56 57 48 83 EC 78 4C 89 C8 4C 8B 8C 24`,
  `fn(out, request, owner 6, 16 zero bytes, on loaded, on failed)`, the callbacks 32-byte
  delegates, zero for none). The request is taken when the load hands back the same 12 bytes;
  `_RELEASE_OUTFIT_REQUEST(low, high)` gives it back, once. Loading takes a few seconds.
- The kit store: a pointer at `+0xAB566C0` to the stores, 0x30 bytes each; store 0 has its
  records at `+0x10` (0x58 bytes each: base kit u32 at `+4`, part count u32 at `+8`, parts at
  `+0x10`, 184 bytes a part with four u64 at `+8`: 3D model, material set and two more), its
  count of slot groups (u32) at `+0x18` and the groups at `+0x20` (0xD0 bytes: 16 control
  bytes, a set high bit an empty slot, then 16 slots of 12 bytes: kit, record index, one more).
- A part's 3D model is made for one body (`fr1`, `mr1` in its name). Writing the same model of
  the other body into the part's first word makes the kit fit that body until it is written
  back; the hidden head pieces only on kits made for the other body, and the grill models with
  a material set each draws.
