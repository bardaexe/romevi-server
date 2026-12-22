// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The attachments resources put on the weapon the server gave a player
//! (`player:GiveWeapon(weapon, { attachments = ... })`, `player:SetWeaponAttachments`; their Lua
//! is `romevi-script`'s `api/player.lua`).
//!
//! The server keeps them with the weapon ([`super::Kit`]) and tells the games that show the
//! player (`Order::WeaponAttachments`): each puts them on that player's weapon object, the
//! player's own and their stand-in elsewhere, and again whenever it finds one missing. A game
//! hears a player's as they come into its view; a player's own are told again after each spawn.
//! Taking the weapon, or the player leaving, tells those games the list is empty.
use super::{Book, Kit, Players, book, player_id};
use romevi_script::mlua;
use romevi_session::order::{GiveWeapon, Order, WeaponAttachments};
use romevi_session::weapon_attachments;
use std::sync::Arc;

fn order(players: Vec<(u64, u32, Vec<u32>)>) -> Order {
    Order::WeaponAttachments(WeaponAttachments { players })
}

/// What every game is told of `player`'s kit: their weapon and its list (empty for none).
fn entry(player: u64, kit: &Kit) -> (u64, u32, Vec<u32>) {
    (player, kit.weapon.unwrap_or(0), kit.attachments.clone())
}

impl Book {
    /// Player `player`'s weapon is `weapon` now, with `attachments`: kept, and every game told
    /// when the list was or is not empty. The list is checked first; nothing changes when it is
    /// no list of attachments.
    pub(super) fn set_weapon(
        &mut self,
        player: u64,
        weapon: Option<u32>,
        attachments: Vec<u32>,
    ) -> Result<(), weapon_attachments::WeaponAttachmentsProblem> {
        weapon_attachments::check(&attachments)?;
        let kit = self.kits.entry(player).or_default();
        let had = !kit.attachments.is_empty();
        kit.weapon = weapon;
        // A weapon taken takes its attachments with it.
        kit.attachments = if weapon.is_some() {
            attachments
        } else {
            Vec::new()
        };
        if had || !kit.attachments.is_empty() {
            let told = order(vec![entry(player, kit)]);
            self.tell_all(&told);
        }
        Ok(())
    }

    /// The weapon the server gave player `player`.
    fn weapon(&self, player: u64) -> Option<u32> {
        self.kits.get(&player)?.weapon
    }

    /// The order that gives player `id`'s game the weapon it should have.
    pub(super) fn kit_orders(&mut self, id: u64) {
        if let Some(weapon) = self.weapon(id) {
            self.order(id, Order::GiveWeapon(GiveWeapon { weapon }));
        }
    }

    /// The attachments on player `player`'s kept weapon are `attachments` now. `Err(None)` when
    /// the server gave them no weapon; `Err(Some(problem))` when it is no list of attachments.
    pub(super) fn set_attachments(
        &mut self,
        player: u64,
        attachments: Vec<u32>,
    ) -> Result<(), Option<weapon_attachments::WeaponAttachmentsProblem>> {
        let weapon = self.kits.get(&player).and_then(|kit| kit.weapon);
        if weapon.is_none() {
            return Err(None);
        }
        self.set_weapon(player, weapon, attachments).map_err(Some)
    }

    /// The attachments on player `player`'s kept weapon; empty when none.
    pub(super) fn attachments(&self, player: u64) -> Vec<u32> {
        self.kits
            .get(&player)
            .map(|kit| kit.attachments.clone())
            .unwrap_or_default()
    }

    /// Player `player` spawned: the games that show them hear their attachments again. Their
    /// game hears the others' as they come into its view (`resources::host::scope`).
    pub(super) fn show_attachments(&mut self, player: u64) {
        if let Some(kit) = self
            .kits
            .get(&player)
            .filter(|kit| !kit.attachments.is_empty())
        {
            let told = order(vec![entry(player, kit)]);
            self.tell_all(&told);
        }
    }

    /// Player `player` left: every game hears their weapon has no attachments any more. Called
    /// before their kit is forgotten.
    pub(super) fn attachments_left(&mut self, player: u64) {
        if let Some(kit) = self
            .kits
            .get(&player)
            .filter(|kit| !kit.attachments.is_empty())
        {
            let told = order(vec![(player, kit.weapon.unwrap_or(0), Vec::new())]);
            self.tell_all(&told);
        }
    }
}

/// What a game that comes to show player `player` is told of their weapon's attachments: the
/// list as it is now, empty for none (the game may keep one it was told before).
pub(in crate::resources) fn attachments_of(players: &Players, player: u64) -> Order {
    let book = book(players);
    let kit = book.kits.get(&player).cloned().unwrap_or_default();
    order(vec![entry(player, &kit)])
}

/// Integers from a script, as 32-bit attachment hashes (the Lua side hashed the names).
fn hashes(values: Vec<i64>) -> Vec<u32> {
    values.into_iter().map(|value| value as u32).collect()
}

/// The order that takes `weapon` out of a player's inventory.
fn take(weapon: u32) -> Order {
    Order::TakeWeapon(romevi_session::order::TakeWeapon { weapon })
}

/// `setPlayerWeapon(id, weapon?, attachments?)`, `takeOtherWeapon(id, weapon)` (true when it was
/// not the one the server gave, which stays), `setPlayerAttachments(id, attachments)` and
/// `playerAttachments(id)`. The setters answer nil, or why not: `unarmed`, or the problem with
/// the list (which the Lua side raises).
pub(super) fn primitives(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let book_of = Arc::clone(players);
    primitives.set(
        "setPlayerWeapon",
        lua.create_function(
            move |_, (player, weapon, attachments): (i64, Option<i64>, Option<Vec<i64>>)| {
                let (player, weapon) = (player_id(player), weapon.map(|key| key as u32));
                let attachments = hashes(attachments.unwrap_or_default());
                let mut book = book(&book_of);
                let had = book.weapon(player);
                if let Err(problem) = book.set_weapon(player, weapon, attachments) {
                    return Ok(Some(problem.to_string()));
                }
                // Given, or taken: then the server no longer gives it, and the player's game
                // takes it out of their inventory.
                let told = weapon
                    .map(|weapon| Order::GiveWeapon(GiveWeapon { weapon }))
                    .or(had.map(take));
                if let Some(told) = told {
                    book.order(player, told);
                }
                Ok(None)
            },
        )?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "takeOtherWeapon",
        lua.create_function(move |_, (player, weapon): (i64, i64)| {
            let (player, weapon) = (player_id(player), weapon as u32);
            let mut book = book(&book_of);
            let other = book.weapon(player) != Some(weapon);
            if other {
                book.order(player, take(weapon));
            }
            Ok(other)
        })?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "setPlayerAttachments",
        lua.create_function(move |_, (player, attachments): (i64, Vec<i64>)| {
            let answer = book(&book_of).set_attachments(player_id(player), hashes(attachments));
            Ok(match answer {
                Ok(()) => None,
                Err(None) => Some("unarmed".to_owned()),
                Err(Some(problem)) => Some(problem.to_string()),
            })
        })?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "playerAttachments",
        lua.create_function(move |_, player: i64| {
            Ok(book(&book_of).attachments(player_id(player)))
        })?,
    )?;
    Ok(())
}
