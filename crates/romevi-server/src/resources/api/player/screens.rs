// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game models' screens players use, as resources reach them (`crate::world::screens`):
//! the games' reports taken, the hooks to fire, a transfer refused while a screen is open, and
//! `P.modelScreen(player)` -> resource, model, x, y, z (nothing while none is open).

use std::sync::Arc;
use std::time::Instant;

use romevi_script::mlua;

use super::{Players, book, player_id};
use crate::world::screens::{Facts, Fired, Stand, Used};

/// What `player`'s game said of a screen, checked by `facts`: whether it was taken.
pub(in crate::resources) fn used(
    players: &Players,
    player: u64,
    used: Used,
    facts: Facts,
    now: Instant,
) -> bool {
    book(players).screens.used(player, used, facts, now)
}

/// `player` left, or their game connected anew: their screen closes.
pub(in crate::resources) fn left(players: &Players, player: u64) {
    book(players).screens.left(player);
}

/// Resource `name` stopped: the screens with its page close.
pub(in crate::resources) fn stopped(players: &Players, name: &str) {
    book(players).screens.stopped(name);
}

/// The screens that are over at `now` closed (`stand`: how the server has a player), then what
/// resources are to hear.
pub(in crate::resources) fn fired(
    players: &Players,
    now: Instant,
    stand: impl Fn(u64) -> Stand,
) -> Vec<Fired> {
    let mut book = book(players);
    book.screens.check(now, stand);
    book.screens.take_fired()
}

/// Whether a transfer `player`'s game made is refused at `now` (a screen is open, and not over
/// meanwhile), and whether it is the first this visit.
pub(in crate::resources) fn refuses_transfer(
    players: &Players,
    player: u64,
    now: Instant,
    stand: impl Fn(u64) -> Stand,
) -> (bool, bool) {
    let mut book = book(players);
    book.screens.check(now, stand);
    book.screens.refuses_transfer(player)
}

/// `P.modelScreen(player)`.
pub(super) fn primitives(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let book_of = Arc::clone(players);
    primitives.set(
        "modelScreen",
        lua.create_function(move |lua, player: i64| {
            let book = book(&book_of);
            let Some(screen) = book.screens.open(player_id(player)) else {
                return Ok(mlua::MultiValue::new());
            };
            let [x, y, z] = screen.position;
            mlua::IntoLuaMulti::into_lua_multi(
                (
                    screen.resource.clone(),
                    format!("0x{:016x}", screen.model),
                    x,
                    y,
                    z,
                ),
                lua,
            )
        })?,
    )
}
