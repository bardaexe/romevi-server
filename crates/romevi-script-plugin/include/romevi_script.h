// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

#ifndef ROMEVI_SCRIPT_H
#define ROMEVI_SCRIPT_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ABI 5. Calls for a handle may come from any thread, one at a time (the game
 * ticks its scripts on whichever worker thread is free; ABI 3 held a handle to
 * the thread that made it).
 * Requests ({"op": ...}): define, forget, run, send, cancel, frame (in-game
 * functions: the server's fn.* packets, and one frame with the keys); callback
 * (a page's call that code in the game took). Replies: {logs, errors, packets
 * (for the server), pages (for the resources' pages in the game)}. ABI 2 also
 * ran client scripts (start, stop, event, tick) and replied with events; ABI 1
 * had no in-game functions, callbacks, packets or pages.
 * Requests and replies are JSON in UTF-8. Buffers are borrowed for the one call only; no Rust
 * allocation crosses this boundary. A bridge must never call back into the
 * DLL. A NULL bridge disables natives.
 * operation: 1=invoke the native `hash` for a resource; 2=the game's voice,
 * 3=its text on the screen, 4=a game movie, 5=the map's own props and 6=a
 * car's gears, the same way, `hash` naming the call. A host without one
 * refuses it. There is no other.
 * The input is the resource's name and the arguments, the output the results
 * or the reason, in bytes (ABI 4 had JSON here); whole numbers are
 * little-endian. input: u32 length, name, list. output: 0, list; or 1, the
 * reason in UTF-8 to the end. list: u32 count, values. value: a byte, then:
 * 0 null, 1 false, 2 true, 3 int64 below zero, 4 uint64, 5 double, 6 string
 * (u32 length, UTF-8), 7 list, 8 object (u32 count, then of each a string's
 * length and bytes and a value).
 * Hosts run natives in their verified game script context; the Lua VMs are
 * only used under the DLL's lock, whichever thread the call comes from.
 * The bridge returns the number of bytes it wrote, or a negative number on
 * refusal, and must check that its output fits in `capacity`. */
typedef intptr_t (*RomeviNativeBridge)(uint32_t operation, uint64_t hash, const uint8_t *input, size_t input_length, uint8_t *output, size_t capacity);
uint32_t romevi_script_abi_version(void);
uint64_t romevi_script_create(RomeviNativeBridge bridge);
int32_t romevi_script_request(uint64_t handle, const uint8_t *input, size_t length);
size_t romevi_script_read(uint64_t handle, uint8_t *output, size_t capacity);
void romevi_script_destroy(uint64_t handle);

#ifdef __cplusplus
}
#endif

#endif /* ROMEVI_SCRIPT_H */
