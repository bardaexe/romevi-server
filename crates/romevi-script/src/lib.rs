// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

#![forbid(unsafe_code)] // B-g stub
pub mod ace;
mod blasts;
mod classes;
mod commands;
mod exports;
mod failure;
mod http;
pub mod ingame;
mod lex;
pub mod manifest; // B-g stub
mod natives;
mod nui;
mod output; // B-g stub
mod pattern;
mod players;
pub mod presence;
pub mod profiles;
mod runtime; // B-g stub
mod sandbox;
mod scheduler; // B-g stub
mod spec;
#[doc(hidden)]
pub mod surface;
pub use blasts::Blast;
pub use classes::primitives;
pub use commands::refusal;
pub use failure::describe as describe_failure;
pub use mlua; // B-g stub
pub use presence::Presence;
pub use runtime::{
    CommandInfo, Convars, FightRule, Game, Hook, HookKind, Outbound, Runtime, ScriptPlayer,
};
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
