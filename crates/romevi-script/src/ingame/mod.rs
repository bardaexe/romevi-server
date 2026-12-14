//! In-game functions: Lua a server resource writes, that runs in a player's game when the
//! server says so.
//!
//! On the server (`server.rs`):
//!
//! - `local Hud = InGameFunction(function(health) ... end)`: define one. Only while the
//!   resource loads; only a function written in its scripts (its text is what is sent, never
//!   bytecode); and one that uses a local variable of the server script is refused, naming
//!   it: values go in as arguments.
//! - `local task = Hud:run(player, ...)`: run it in that player's game, with these arguments.
//!   `-1`: in every player's game, and in the game of each player who joins later.
//! - `task:await()` (or `Citizen.Await(task)`), `task:onDone(function(ok, ...) end)`,
//!   `task:cancel()`, `task:send(data)`, `task:onReport(function(data) end)`.
//! - `Preload(player, what)`, `RegisterKeyMapping(name, description, mapper, key)` and
//!   `DisableControls(player, controls, pad)`: in-game functions of ROME VI's own.
//!
//! In the game (`game.rs`), the function runs as a thread of the resource's own Lua state
//! there: `Wait(ms)`, natives by name, `IsKeyDown(key)` and its kin, the resource's page
//! (`SendNUIMessage`, `SetNuiFocus`, `RegisterNUICallback`), `OnMessage(handler)` and
//! `Report(data)`, and the resource's other in-game functions by the globals that hold them.
//! Nothing else: no events, no files, no network, nothing of another resource.
//!
//! The scripting API (docs/design/SCRIPT-API.md, 5) is beside this until the old one is deleted:
//! on the server `InGameFunction(fn)` is a class (`api/ingamefunction.lua`) whose `fn:Run` and
//! `fn:RunForAll` give a `Task` and a `TaskGroup`; in the game the class helper runs too, with
//! `ingame/api.lua` (`Native`, `Thread.Wait`, `Key`, `Nui`, `Server.Report`...). A run of
//! `fn:Run` carries [`MODERN`] in its id, so the game hands it the new API's values.
//!
//! The packets are `fn.*` of `romevi_session::packet` (protocol 13).

pub(crate) mod dump;
pub mod game;
pub(crate) mod keys;
pub(crate) mod server;
pub(crate) mod source;

use mlua::{LuaSerdeExt, Value};
use std::sync::atomic::{AtomicU64, Ordering};

pub use game::Runner;
pub use keys::Keys;

/// The most in-game functions one resource defines.
pub const MAX_FUNCTIONS: usize = 256;
/// What ROME VI's own in-game functions are called by.
pub const PRELOAD: &str = "romevi:preload";
pub const KEY_MAPPING: &str = "romevi:keys";
pub const CONTROLS: &str = "romevi:controls";
pub const BUILT_IN: [&str; 3] = [PRELOAD, KEY_MAPPING, CONTROLS];
/// How a game's answer to a run starts when it does not have the function: the server then
/// sends the resource's definitions to that game again, and the run, once.
pub const LOST: &str = "the game does not have this in-game function";

/// Set in the id of a run of the scripting API's `fn:Run` and `fn:RunForAll`: the game hands
/// the function its arguments, and takes its results and reports, as the scripting API has
/// them (vectors, handles; 5.4). The packets stay as they were.
pub const MODERN: u64 = 1 << 62;

/// Ids of runs, and of runs for everyone; never 0.
static NEXT: AtomicU64 = AtomicU64::new(1);

pub(crate) fn next_id() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// JSON as a script sees it, at any depth: `{x, y, z}` is a `vector3`, `null` is `nil`.
pub(crate) fn to_lua(lua: &mlua::Lua, value: &serde_json::Value) -> mlua::Result<Value> {
    match value {
        serde_json::Value::Null => Ok(Value::Nil),
        serde_json::Value::Object(object) => {
            if object.len() == 3
                && let (Some(x), Some(y), Some(z)) = (
                    object.get("x").and_then(serde_json::Value::as_f64),
                    object.get("y").and_then(serde_json::Value::as_f64),
                    object.get("z").and_then(serde_json::Value::as_f64),
                )
            {
                let vector3: mlua::Function = lua.globals().get("vector3")?;
                return vector3.call((x, y, z));
            }
            let table = lua.create_table_with_capacity(0, object.len())?;
            for (key, value) in object {
                table.raw_set(key.as_str(), to_lua(lua, value)?)?;
            }
            Ok(Value::Table(table))
        }
        serde_json::Value::Array(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (index, value) in items.iter().enumerate() {
                table.raw_set(index + 1, to_lua(lua, value)?)?;
            }
            Ok(Value::Table(table))
        }
        other => crate::api::to_lua(lua, other),
    }
}

/// Values a script hands over, as JSON (a vector is `{x, y, z}`).
pub(crate) fn to_json(
    lua: &mlua::Lua,
    values: impl IntoIterator<Item = Value>,
) -> mlua::Result<Vec<serde_json::Value>> {
    values
        .into_iter()
        .map(|value| lua.from_value(value))
        .collect()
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
    let mut short: String = line.chars().take(1024).collect();
    if short.len() < line.len() {
        short.push('…');
    }
    short
}
