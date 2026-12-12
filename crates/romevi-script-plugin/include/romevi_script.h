#ifndef ROMEVI_SCRIPT_H
#define ROMEVI_SCRIPT_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
/* ABI 2. All calls for a handle occur on its creating script thread.
 * Requests ({"op": ...}): start, stop, event, tick (legacy client scripts);
 * define, forget, run, send, cancel, frame (in-game functions: the server's
 * fn.* packets, and one frame with the keys); callback (a page's call that code
 * in the game took). Replies: {events, errors, packets (for the server),
 * pages (for the resources' pages in the game)}. ABI 1 had no in-game
 * functions, callbacks, packets or pages.
 * UTF-8 JSON buffers are borrowed for a call only. No Rust allocation crosses
 * the boundary. A bridge must never re-enter this DLL. NULL disables natives.
 * operation: 0=invoke native hash (JSON argument array -> result array),
 * 1=local ped (-> JSON integer), 2=coords(entity in hash, -> JSON [x,y,z]).
 * 3=resource-scoped operation (hash=operation id, [owner, args] -> result array),
 * 4=resource cleanup ([owner] -> []). Owner is captured by the trusted Lua VM.
 * Hosts marshal native mutations to their verified game script context; the
 * Lua VM itself remains on one dedicated OS thread even if game jobs migrate.
 * Bridge result is byte count, negative on refusal. Check output capacity.
 */
typedef intptr_t (*RomeviNativeBridge)(uint32_t operation, uint64_t hash,
    const uint8_t *input, size_t input_length, uint8_t *output, size_t capacity);
uint32_t romevi_script_abi_version(void);
uint64_t romevi_script_create(RomeviNativeBridge bridge);
int32_t romevi_script_request(uint64_t handle, const uint8_t *input, size_t length);
size_t romevi_script_read(uint64_t handle, uint8_t *output, size_t capacity);
void romevi_script_destroy(uint64_t handle);
#ifdef __cplusplus
}
#endif
#endif
