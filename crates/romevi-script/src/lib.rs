// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resource runtime: Pluto scripts in a sandbox, each resource in its own state, with the
//! scripting API's classes on top. It knows nothing of the game engine; the server and a
//! player's game drive it and act on what it hands back.
#![forbid(unsafe_code)]

// Pluto, compiled and linked for mlua's binding, and its version.
pub use romevi_pluto::PLUTO_VERSION;

/// Bytes in a kibibyte, for limits told in KiB.
pub(crate) const KIB: usize = 1024;

pub mod ace;
mod classes;
pub mod figures;
pub mod ingame;
pub mod manifest;
pub mod recording;
#[doc(hidden)]
pub mod reference;
mod runtime;
mod sandbox;
mod scheduler;
#[doc(hidden)]
pub mod surface;
// The modules' paths from before they moved into `classes/` and `sandbox/`.
pub use blasts::Blast;
pub use classes::Said;
use classes::command::{self as commands, spec};
pub use classes::discord as presence;
pub use classes::photo::Taken as Photo;
use classes::player as players;
pub use classes::primitives;
pub use classes::profile as profiles;
use classes::world as blasts;
use classes::{exports, http, natives, nui};
pub use commands::refusal;
pub use failure::describe as describe_failure;
pub use mlua;
pub use presence::Presence;
pub use runtime::{
    CommandInfo, Convars, FightRule, Game, Hook, HookKind, Outbound, Runtime, ScriptPlayer,
    WeaponVariant,
};
use sandbox::{failure, output, pattern};
// The words of a script, for the reference's checks of its examples.
#[doc(hidden)]
pub use sandbox::lex;
// The state a resource runs in, for the crate's own tests (speed, limits) only.
/// The memory one resource's state may use, in bytes.
pub use sandbox::MEMORY_LIMIT;
#[doc(hidden)]
pub use sandbox::Sandbox;
pub use spec::{CommandOption, CommandParam, CommandSpec, ParamKind, Parsed};

/// A value as a script sees it: JSON's `null` (and Rust's `None`) is `nil`, at any depth, never
/// mlua's `null` placeholder (a light userdata, which is truthy in Lua). Every value that
/// reaches a script from JSON goes through this: hooks, page callbacks, natives' answers.
pub(crate) fn to_lua<T: serde::Serialize + ?Sized>(
    lua: &mlua::Lua,
    value: &T,
) -> mlua::Result<mlua::Value> {
    use mlua::LuaSerdeExt;
    lua.to_value_with(
        value,
        mlua::SerializeOptions::new()
            .serialize_none_to_null(false)
            .serialize_unit_to_null(false),
    )
}

/// A script's value as a `T`. A list with a nil inside is refused in words that name the place:
/// a table's length stops at the first nil, so the rest would be lost or read as something else.
pub fn from_lua<T: serde::de::DeserializeOwned>(
    lua: &mlua::Lua,
    value: mlua::Value,
) -> mlua::Result<T> {
    use mlua::LuaSerdeExt;
    if let Some(gap) = value.as_table().and_then(|table| gap_within(table, 0)) {
        return Err(mlua::Error::runtime(gap.to_string()));
    }
    lua.from_value(value)
}

/// How deep [`from_lua`] looks for a list with a gap.
const GAP_DEPTH: usize = 16;

/// A list's first missing place, and its last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    missing: i64,
    last: i64,
}

impl std::fmt::Display for Gap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "a list has no value at {}, but one at {}: a list has no gaps",
            self.missing, self.last
        )
    }
}

/// The gap of the list `table` is, if it has one: a nil before its highest whole-number key.
pub fn gap(table: &mlua::Table) -> Option<Gap> {
    let keys = table.pairs::<mlua::Value, mlua::Value>().flatten();
    let last = keys
        .filter_map(|(key, _)| key.as_integer())
        .max()
        .filter(|last| *last >= 1)?;
    // The first missing place is at most one past the number of values.
    let missing = (1..last).find(|index| {
        table
            .raw_get::<mlua::Value>(*index)
            .is_ok_and(|value| value.is_nil())
    })?;
    Some(Gap { missing, last })
}

/// The first gap in `table` or a table inside it.
fn gap_within(table: &mlua::Table, depth: usize) -> Option<Gap> {
    if depth > GAP_DEPTH {
        return None;
    }
    gap(table).or_else(|| {
        table
            .pairs::<mlua::Value, mlua::Value>()
            .flatten()
            .find_map(|(_, value)| gap_within(value.as_table()?, depth + 1))
    })
}
