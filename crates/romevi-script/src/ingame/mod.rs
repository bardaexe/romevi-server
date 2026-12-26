// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! In-game functions: Lua a server resource writes, that runs in a player's game when the
//! server says so.
//!
//! On the server (`server.rs`), `InGameFunction(fn)` is a class (`api/ingamefunction.lua`):
//! defined only while the resource loads, only from a function written in its scripts (its text
//! is what is sent, never bytecode), and one that uses a local variable of the server script is
//! refused, naming it: values go in as arguments. `fn:Run(player, ...)` gives a `Task`,
//! `fn:RunForAll(...)` a `TaskGroup` (it runs in the game of each player who joins later too).
//! `player:Preload`, `player:DisableControls` and `Key.OnPressed` run ROME VI's own in-game
//! functions (`builtins.lua`).
//!
//! In the game (`game.rs`), the function runs as a thread of the resource's own Lua state there,
//! with the in-game API (docs/design/SCRIPT-API.md, 5.2; `ingame/api.lua`): `Native`,
//! `Thread.Wait`, `Timer.Now`, `Timer.ServerNow`, `Key`, `Nui`, `Server.Report` and
//! `Server.OnMessage`, `Json`, `Hash`, the vectors and `Resource.Name`, and the resource's other
//! in-game functions by the globals that hold them. Nothing else: no events, no files, no network, nothing of another
//! resource. What crosses either way is the scripting API's values (5.4).
//!
//! The packets are `fn.*` of `romevi_session::packet` (added in protocol 13).

pub(crate) mod dump;
pub mod game;
pub(crate) mod keys;
pub(crate) mod server;
pub(crate) mod source;

use std::sync::atomic::{AtomicU64, Ordering};

pub use game::Runner;
pub use keys::Keys;

/// The most in-game functions one resource defines.
pub const MAX_FUNCTIONS: usize = 256;
/// The most characters of an error line told back.
pub(crate) const SHOWN_CHARS: usize = 1024;
/// What ROME VI's own in-game functions are called by.
pub const PRELOAD: &str = "romevi:preload";
pub const KEY_MAPPING: &str = "romevi:keys";
pub const CONTROLS: &str = "romevi:controls";
pub const BUILT_IN: [&str; 3] = [PRELOAD, KEY_MAPPING, CONTROLS];
/// How a game's answer to a run starts when it does not have the function: the server then
/// sends the resource's definitions to that game again, and the run, once.
pub const LOST: &str = "the game does not have this in-game function";

/// Ids of runs, and of runs for everyone; never 0.
static NEXT: AtomicU64 = AtomicU64::new(1);

pub(crate) fn next_id() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// An error as one line for the server's console: Lua's message, not mlua's wrapping.
pub(crate) fn describe(error: &mlua::Error) -> String {
    let text = match error {
        mlua::Error::RuntimeError(message) if message == "resource instruction limit" => format!(
            "the function ran past its instruction limit ({} instructions between two Waits)",
            crate::sandbox::INSTRUCTIONS
        ),
        mlua::Error::RuntimeError(message) | mlua::Error::SyntaxError { message, .. } => {
            message.clone()
        }
        mlua::Error::MemoryError(_) => "the resource used all of its memory in the game".into(),
        mlua::Error::CallbackError { cause, .. } => return describe(cause),
        mlua::Error::WithContext { cause, .. } => return describe(cause),
        other => other.to_string(),
    };
    let line = text.lines().next().unwrap_or_default();
    let mut short: String = line.chars().take(SHOWN_CHARS).collect();
    if short.len() < line.len() {
        short.push('…');
    }
    short
}
