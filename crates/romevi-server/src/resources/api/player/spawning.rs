// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How far a player's spawn is (`player:IsSpawned`, `player:GetSpawnState`): ordered, held by a
//! resource, confirmed by their game, or none.
use std::sync::Arc;

use romevi_script::mlua;

use super::{Players, book, player_id};

/// How far a player's spawn is (`player:GetSpawnState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::resources) enum SpawnState {
    /// Nobody ordered one.
    None,
    /// A resource holds it, ordered or not.
    Held,
    /// Ordered: their game did not confirm it yet.
    Ordered,
    /// They are in the world.
    Spawned,
}

impl SpawnState {
    /// The word scripts read.
    fn word(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Held => "held",
            Self::Ordered => "ordered",
            Self::Spawned => "spawned",
        }
    }
}

/// Whether player `id`'s game confirmed a spawn (and they were not taken out since).
pub(in crate::resources) fn is_spawned(players: &Players, id: u64) -> bool {
    book(players).spawned.contains(&id)
}

/// Player `id` is out of the world until a spawn is confirmed; `spawning`: one is ordered.
pub(in crate::resources) fn out_of_world(players: &Players, id: u64, spawning: bool) {
    let mut book = book(players);
    book.spawned.remove(&id);
    if spawning {
        book.spawning.insert(id);
    } else {
        book.spawning.remove(&id);
    }
}

/// How far player `id`'s spawn is.
pub(in crate::resources) fn spawn_state(players: &Players, id: u64) -> SpawnState {
    let book = book(players);
    if book.spawned.contains(&id) {
        SpawnState::Spawned
    } else if book.looks.held(id) {
        SpawnState::Held
    } else if book.spawning.contains(&id) {
        SpawnState::Ordered
    } else {
        SpawnState::None
    }
}

/// Add the spawn's primitives to `primitives`.
pub(super) fn primitives(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let book_of = Arc::clone(players);
    primitives.set(
        "playerSpawned",
        lua.create_function(move |_, player: i64| {
            Ok(book(&book_of).spawned.contains(&player_id(player)))
        })?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "playerSpawnState",
        lua.create_function(move |_, player: i64| {
            Ok(spawn_state(&book_of, player_id(player)).word())
        })?,
    )?;
    // A spawn (`spawning`) or a despawn ordered: not in the world until their game confirms (at
    // once, not only once the order went out).
    let book_of = Arc::clone(players);
    primitives.set(
        "playerOut",
        lua.create_function(move |_, (player, spawning): (i64, bool)| {
            out_of_world(&book_of, player_id(player), spawning);
            Ok(())
        })?,
    )?;
    Ok(())
}
