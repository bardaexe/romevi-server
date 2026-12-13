# What the framework knows about the game

Everything here was recovered from the previous prebuilt client DLL (protocol 10,
manifest of 2026-12-06), which shipped without source. Addresses are offsets from the game
executable's image base. They hold only for the executable whose BLAKE3 is

`b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93`

and whose mapped image is at least `0xABBE8C0` bytes (it maps `0xB06D000`). The framework refuses any other build.

Checked against that executable on 2026-12-11: all 80 natives identify themselves at their
offsets, the three hook sites hold the expected bytes, and the replaced call at `+0x29ED097`
calls `+0x3DEC110`.

## The runtime's contract

The runtime (`romevi_host.rs` in the runtime repository) loads the DLL named by
`ROMEVI_CLIENT_DLL` before any game thread starts and calls, in order:

1. `romevi_storage_context_v1(online, world, len)` when exported: 0 accepts the save scope
   (`online` 1 with the server's 32-hex world id, or 0 with none for single player).
2. `romevi_attach_host_v1(&HostV1)`: register hooks now; this is the only time it is allowed.
3. `romevi_ui_v1` / `romevi_ui_bitmap_v1` each frame, when exported (see `crates/client/src/abi.rs`).

## Hooks

| Kind | Where | Expected bytes | Purpose |
| --- | --- | --- | --- |
| entry | `+0x2362D70` | `56 48 83 EC 20` | Once per game update: sample the local player for the server. |
| entry | `+0x24A5900` | `41 57 41 56 41 55` (push r15, r14, r13) | Script thread step; when its return address is `+0x21F1FE9`, run guest spawning on the script thread. |
| call replace | `+0x29ED097` → `+0x3DEC110` | the original call | Script scheduler: run framework natives after the game's scripts each frame. |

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

## Free roam: ending the game's story

A fresh online save starts the game's story. The previous framework's `story_isolation.rs`
(`leonida-client.dll` 0.1.15, sha256 `2a24efd2…edc0f`: readiness `0x1801EA860`, sweep `0x1801EB980`,
settle timer `0x18019E1E0`, thread list `0x1801A1270`) kept it from running; `crates/romevi-game/src/story.rs`
does the same:

1. **Ready**, all at once:
   - the position native 91 gives (three f32 packed into the first result slots: x, y in slot 0,
     z in slot 1) is finite and within 50 m of the local player's pose in memory;
   - native 78 answers nonzero;
   - native 80, called with the player index native 39 gives (≤ 255), answers nonzero;
   - natives 79 and 90 answer zero.

   All take no arguments except native 80 (one). The old framework called their handlers directly
   at `+0x4501320` (39), `+0x3CD2F10` (91), `+0x3CCE040` (79), `+0x3CD48C0` (78), `+0x4503310` (80)
   and `+0x445FE00` (90).
2. **Settled** once ready for 2 seconds without a break; from then on it stays settled.
3. **Sweep**, every frame once settled, inside the framework's scope: read the game's script threads (its id -> thread table:
   size at `+0x98C1840`, `{u32 id, u32, u64 thread}` entries at `+0x98C1848`; a thread's vtable is
   `+0x6308290` or `+0x655EFE0`) and end (native 95, the thread id) every thread with
   an id, other than the framework's, whose state is 1 or 2. After each, check the framework's
   thread is still state 1, priority 100, with a context.
4. **Isolated** after two sweeps in a row end nothing; a sweep that ends something makes it not
   isolated again.

Only then does the client report `LOADED <epoch> free-roam`. The server lets no one into its world
without it, and removes a player whose game has not reported it within 5 minutes (`ERROR story`).

## Making peds and vehicles

The game has no `CREATE_PED`, no `CREATE_OBJECT` that gives an object, and no
`GIVE_WEAPON_TO_PED`. Its scripts create entities, and give items, with async natives that
return a task; the entity is in the task once the game finishes it, some frames later.
`romevi-game/src/spawn.rs` does it the way vicehook found for this build (MIT, Ethan Aldrich:
`external/vicehook`, `docs/SPAWNING.md` and `src/spawn.cpp`):

- `VI_CREATE_PED_ASYNC` (`0x84FAC91ED5FE7B56`, `+0x4BC8CF0`), 14 cells: the 64-bit model key,
  position, heading in degrees, `1, 0, 1`, an unread cell, a per-call number (0), `-15793149`,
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
- The token: the thread's TLS array (`gs:[0x58]`) holds the game's block in one slot (searched,
  0 to 127, then kept); its script context is at block `+0x1478`, and the context's method at
  vtable `+0x20` gives the running program. The program's type ranges are 24-byte entries
  (count `+0x144`, entries `+0x148`): `{module, _, first token, end}`; a module's type records,
  136 bytes each with the type hash at `+0x10`, are at `[module + 0x30]`. The token is the
  matching record's number.
- The task is held with the engine's strong-handle helpers: pin `+0x381A110 (holder, task)`,
  release `+0x205D410 (holder)`. The held task is found each frame through block `+0x1470` →
  slots `[+0x1610]`, stride `[+0x161C]`, slot `(handle >> 4) & 0xFFFFFF`, low 56 bits. Status
  byte `+0x12`: 3 running, 5 done; error at `+0x20`; the entity's two cells at `+0x28`.
  A task is released only once done (an early release corrupts the heap); one not done after 300
  frames stays held.

Every read goes through the runtime's checked read and every call into the engine through the
fault guard, so a wrong guess fails the creation, not the game. ROME VI has not run this in the
game yet: the script program the framework's thread runs must have the create task types among
its records, which vicehook's scripts did. If it does not, stand-ins are not made and the log
says `this script program has no create task type`.

Stand-ins are deleted with `DELETE_ENTITY`, which takes the entity by address: the DLL passes it
the address of its own 16 bytes holding the entity (`natives.rs`, `Game::delete`). The one
animation native, `PLAY_ENTITY_SCRIPTED_ANIM(entity, &block)`, is called the same way, with
the framework's own 0x90-byte block (`spawn::ScriptedAnim`; its fields are in
[NATIVES-TRACED.md](../design/NATIVES-TRACED.md#the-animation-block)).
