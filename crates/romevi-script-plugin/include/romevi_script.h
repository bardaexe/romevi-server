// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

#ifndef ROMEVI_SCRIPT_H
#define ROMEVI_SCRIPT_H
/* B-g §9.1: to be rewritten */
/* ABI 4. Calls for a handle may come from any thread, one at a time (the game
 * ticks its scripts on whichever worker thread is free; ABI 3 held a handle to
 * the thread that made it).
 * Requests ({"op": ...}): define, forget, run, send, cancel, frame (in-game
 * functions: the server's fn.* packets, and one frame with the keys); callback
 * (a page's call that code in the game took). Replies: {logs, errors, packets
 * (for the server), pages (for the resources' pages in the game)}. ABI 2 also
 * ran client scripts (start, stop, event, tick) and replied with events; ABI 1
 * had no in-game functions, callbacks, packets or pages.
 * B-g §9.1: to be rewritten
 * operation: 1=invoke the native `hash` for a resource ({"resource": name,
 * "args": [...]} -> result array, or {"error": reason}). There is no other.
 * Hosts run natives in their verified game script context; the Lua VMs are
 * only used under the DLL's lock, whichever thread the call comes from.
 * B-g §9.1: to be rewritten */
typedef intptr_t (*RomeviNativeBridge)(uint32_t operation, uint64_t hash, const uint8_t *input, size_t input_length, uint8_t *output, size_t capacity); /* B-g stub */
uint32_t romevi_script_abi_version(void);
uint64_t romevi_script_create(RomeviNativeBridge bridge);
int32_t romevi_script_request(uint64_t handle, const uint8_t *input, size_t length);
size_t romevi_script_read(uint64_t handle, uint8_t *output, size_t capacity);
void romevi_script_destroy(uint64_t handle);
/* B-g §9.1: to be rewritten */
