# What the framework knows about the game

Everything here was recovered from the previous prebuilt client DLL (protocol 10,
manifest of 2026-12-06), which shipped without source. Addresses are offsets from the game
executable's image base. They hold only for the executable whose BLAKE3 is

`b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93`

and whose mapped image is at least `0xABB6921` bytes. The framework refuses any other build.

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
