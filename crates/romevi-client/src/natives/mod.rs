// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Natives the server runs in this game.
//!
//! The server names a native by its hash with its arguments (`ToClient::Native`). The session
//! thread queues the call; the framework's tick runs the queue once per frame, inside the
//! framework's script scope, and what each native gave goes back with the next `PUSH`. Each call
//! is written to `framework.log` with what it gave (`Trace`).
//!
//! The game ticks its scripts, and so the framework, on whichever of its worker threads is
//! free, so one frame's tick may run on another OS thread than the last. What lasts from frame to
//! frame is the process's, not a thread's; the ticks never overlap (`attach::TICK`).
//!
//! Nothing the server sends is taken on trust: the native must be in this build's table
//! (`romevi_natives`), not refused there, its handler must identify itself in the
//! running game, and every argument must be of the kind its parameter takes. No argument is
//! ever an address the server chose: a pointer parameter gets a string or a buffer made here,
//! in the call's own memory, and a number for a one-cell `Any` or handle, or for an `int`
//! where the native's handler was not read, is 32 bits that may not point into memory in use
//! (`romevi_game::memory`).
//!
//! Every call, the server's, the Lua scripts' and the framework's own, is laid out in one
//! fixed arena for the game (`Scratch` over a `romevi_game::memory::Arena`, the `MEMORY` of
//! `crate::game::natives`), emptied after each. If it ever runs out anyway, the game ends
//! ([`crate::platform::fatal`]) rather than drop calls. Running one native is
//! [`crate::game::natives`]; the API objects among its arguments become handles in
//! [`crate::world::registry`].

pub(crate) mod requests;
mod trace;

pub use requests::{answers, clear, request, tick, unsent};
