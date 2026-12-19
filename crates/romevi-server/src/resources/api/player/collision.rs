// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The collision primitives of `Player` (`player:SetCollidesWith`, `HasCollisionWith`,
//! `SetCollidesWithPlayers`, `HasCollisionWithPlayers`): the rules are
//! `crate::world::collisions`, kept in the [`Book`] so a script's call counts at once; each game
//! whose answer changed is ordered (`Order::PassThrough`), and a game whose player is spawned
//! is given its answer then.
use super::{Book, Players, book, player_id};
use crate::world::collisions::Refused;
use romevi_script::mlua;
use std::sync::Arc;

impl Book {
    /// Every game in the world whose answer changed is told it.
    pub(super) fn tell_collisions(&mut self) {
        let games: Vec<u64> = self.spawned.iter().copied().collect();
        for (game, order) in self.collisions.changes(games) {
            self.order(game, order);
        }
    }

    /// Player `id` entered the world: their game is given its answer.
    pub(super) fn show_collisions(&mut self, id: u64) {
        if let Some(order) = self.collisions.spawned(id) {
            self.order(id, order);
        }
    }
}

/// The word a script's class file hears for a refused pair.
fn word(refused: Refused) -> &'static str {
    match refused {
        Refused::Same => "same",
        Refused::Limit => "limit",
    }
}

/// Add the collision primitives to `primitives`, for resource `name`.
pub(super) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "setCollidesWith",
        lua.create_function(move |_, (player, other, collides): (i64, i64, bool)| {
            let mut book = book(&book_of);
            let (player, other) = (player_id(player), player_id(other));
            if let Err(refused) = book.collisions.set_pair(player, other, &owner, !collides) {
                return Ok((false, Some(word(refused))));
            }
            book.tell_collisions();
            Ok((true, None))
        })?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "collidesWith",
        lua.create_function(move |_, (player, other): (i64, i64)| {
            let book = book(&book_of);
            Ok(!book.collisions.passes(player_id(player), player_id(other)))
        })?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "setCollidesWithPlayers",
        lua.create_function(move |_, (player, collides): (i64, bool)| {
            let mut book = book(&book_of);
            book.collisions
                .set_everyone(player_id(player), &owner, !collides);
            book.tell_collisions();
            Ok(())
        })?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "collidesWithPlayers",
        lua.create_function(move |_, player: i64| {
            Ok(!book(&book_of).collisions.passes_everyone(player_id(player)))
        })?,
    )?;
    Ok(())
}
