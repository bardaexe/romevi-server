// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resource runtime: Lua 5.4 scripts in a sandbox, each resource in its own state, with the
//! scripting API's classes on top. It knows nothing of the game engine; the server and a
//! player's game drive it and act on what it hands back.
#![forbid(unsafe_code)]

// Pluto, compiled and linked for mlua's binding.
extern crate romevi_pluto;

/// Bytes in a kibibyte, for limits told in KiB.
pub(crate) const KIB: usize = 1024;

pub mod ace;
mod classes;
pub mod ingame;
pub mod manifest;
#[doc(hidden)]
pub mod reference;
mod runtime;
mod sandbox;
mod scheduler;
#[doc(hidden)]
pub mod surface;
// The modules' paths from before they moved into `classes/` and `sandbox/`.
pub use blasts::Blast;
use classes::command::{self as commands, spec};
pub use classes::discord as presence;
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
use sandbox::{failure, lex, output, pattern};
// The state a resource runs in, for the crate's own tests (speed, limits) only.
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
