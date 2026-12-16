// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resource runtime: Lua 5.4 scripts in a sandbox, each resource in its own state, with the
//! scripting API's classes on top. It knows nothing of the game engine; the server and a
//! player's game drive it and act on what it hands back.
#![forbid(unsafe_code)]
pub mod ace;
mod blasts;
mod classes;
mod commands;
mod exports;
mod failure;
mod http;
pub mod ingame;
mod lex;
pub mod manifest;
mod natives;
mod nui;
mod output;
mod pattern;
mod players;
pub mod presence;
pub mod profiles;
mod runtime;
mod sandbox;
mod scheduler;
mod spec;
#[doc(hidden)]
pub mod surface;
pub use blasts::Blast;
pub use classes::primitives;
pub use commands::refusal;
pub use failure::describe as describe_failure;
pub use mlua;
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
