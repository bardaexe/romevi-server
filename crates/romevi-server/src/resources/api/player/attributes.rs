// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The character attribute ranks of `Player` (`player:SetAttributeRank`, `GetAttributeRank`,
//! `ClearAttributeRank`): the ranks of the player's character, by the game's number for each
//! attribute, that resources set on this server.
//!
//! The server keeps them per portal account in its own world file
//! (`crate::store::attribute_ranks`), so a player has other ranks on each server; a player
//! without an account has them for this visit only. Their game is told every kept rank
//! (`Order::AttributeRanks`) when one changes, at the join, after each spawn it confirms and
//! after a skin is made; it puts them on the character and back to the game's default each one
//! a resource cleared. A player with nothing kept has the game's own ranks: nothing is written
//! and nothing is sent.
use super::{Book, Players, book, player_id};
use crate::store::attribute_ranks::Store;
use romevi_script::mlua;
use romevi_session::order::{ATTRIBUTES, AttributeRanks, MAX_ATTRIBUTE_RANK, Order};
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};

/// A player's kept ranks, by attribute, and the account they are saved for.
#[derive(Debug, Default)]
struct Holder {
    /// The portal account without `account:`; none for a player without one.
    account: Option<String>,
    ranks: BTreeMap<u8, u8>,
}

/// Every player's kept ranks.
#[derive(Debug, Default)]
pub(in crate::resources) struct Ranks {
    players: BTreeMap<u64, Holder>,
}

impl Ranks {
    /// Player `id` (of `account`, without `account:`) joined, with the ranks kept for them.
    pub(in crate::resources) fn joined(
        &mut self,
        id: u64,
        account: Option<&str>,
        stored: Vec<(u8, u8)>,
    ) {
        let holder = Holder {
            account: account.map(str::to_owned),
            ranks: stored.into_iter().filter(|pair| in_range(*pair)).collect(),
        };
        self.players.insert(id, holder);
    }

    /// Player `id` left: the server keeps their ranks in its store only.
    pub(in crate::resources) fn left(&mut self, id: u64) {
        self.players.remove(&id);
    }

    /// The rank kept for `attribute` of player `id`; none when the game's own counts.
    pub(in crate::resources) fn get(&self, id: u64, attribute: u8) -> Option<u8> {
        self.players.get(&id)?.ranks.get(&attribute).copied()
    }

    /// Keep `rank` for `attribute` of player `id` (none: the game's own again), saved to or
    /// removed from `store` for their account. Whether it changed, or why nothing did (`gone`,
    /// `storage`).
    pub(in crate::resources) fn set(
        &mut self,
        id: u64,
        (attribute, rank): (u8, Option<u8>),
        store: Option<&Store>,
        now: i64,
    ) -> Result<bool, &'static str> {
        let holder = self.players.get_mut(&id).ok_or("gone")?;
        if holder.ranks.get(&attribute).copied() == rank {
            return Ok(false);
        }
        if let Some(account) = holder.account.as_deref() {
            let store = store.ok_or("storage")?;
            let saved = match rank {
                Some(rank) => store.save(account, attribute, rank, now),
                None => store.remove(account, attribute),
            };
            saved.map_err(|error| {
                warn!("resource", "an attribute rank could not be saved: {error}");
                "storage"
            })?;
        }
        match rank {
            Some(rank) => holder.ranks.insert(attribute, rank),
            None => holder.ranks.remove(&attribute),
        };
        Ok(true)
    }

    /// The order that tells player `id`'s game every rank kept for them; none for a player the
    /// server does not know, or (unless `even_none`) one with no rank kept.
    pub(in crate::resources) fn order(&self, id: u64, even_none: bool) -> Option<Order> {
        let holder = self.players.get(&id)?;
        if holder.ranks.is_empty() && !even_none {
            return None;
        }
        let ranks = holder.ranks.iter().map(|(a, r)| (*a, *r)).collect();
        Some(Order::AttributeRanks(AttributeRanks { ranks }))
    }
}

/// Whether `(attribute, rank)` is an attribute the game has and a rank it takes.
fn in_range((attribute, rank): (u8, u8)) -> bool {
    attribute < ATTRIBUTES && rank <= MAX_ATTRIBUTE_RANK
}

impl Book {
    /// Player `id`'s game is told their ranks again (a spawn, a skin), when some are kept.
    pub(super) fn attribute_orders(&mut self, id: u64) {
        if let Some(order) = self.attributes.order(id, false) {
            self.order(id, order);
        }
    }
}

/// Player `id` (of `account`) joined: their kept ranks are read from the server's store before
/// any resource hears them join, and their game is told them.
pub(in crate::resources) fn joined(
    players: &Players,
    world: Option<&Weak<crate::app::Hub>>,
    id: u64,
    account: Option<&str>,
) {
    let account = account.and_then(crate::world::money::account_key);
    let stored = match (account, world.and_then(Weak::upgrade)) {
        (Some(account), Some(hub)) => hub.attribute_ranks().load(account).unwrap_or_else(|error| {
            warn!(
                "resource",
                "player {id}'s attribute ranks could not be read: {error}"
            );
            Vec::new()
        }),
        _ => Vec::new(),
    };
    let mut book = book(players);
    book.attributes.joined(id, account, stored);
    book.attribute_orders(id);
}

/// Player `id`'s game made a skin: a new character, which is given their ranks again.
pub(in crate::resources) fn skin_made(players: &Players, id: u64) {
    book(players).attribute_orders(id);
}

/// An attribute's number from a script, or an error naming the range.
fn attribute_of(value: i64) -> mlua::Result<u8> {
    u8::try_from(value)
        .ok()
        .filter(|attribute| *attribute < ATTRIBUTES)
        .ok_or_else(|| {
            mlua::Error::runtime(format!(
                "attribute must be 0 to {}, not {value}",
                ATTRIBUTES - 1
            ))
        })
}

/// A rank from a script, or an error naming the range.
fn rank_of(value: i64) -> mlua::Result<u8> {
    u8::try_from(value)
        .ok()
        .filter(|rank| *rank <= MAX_ATTRIBUTE_RANK)
        .ok_or_else(|| {
            mlua::Error::runtime(format!(
                "rank must be 0 to {MAX_ATTRIBUTE_RANK}, not {value}"
            ))
        })
}

/// The attribute primitives of `Player`: `P.playerAttributeRank(id, attribute)` gives the kept
/// rank or nil; `P.setPlayerAttributeRank(id, attribute, rank)` (`rank` nil: the game's own
/// again) gives `true`, or `false` and a reason.
pub(super) fn primitives(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    let book_of = Arc::clone(players);
    primitives.set(
        "playerAttributeRank",
        lua.create_function(move |_, (id, attribute): (i64, i64)| {
            let attribute = attribute_of(attribute)?;
            Ok(book(&book_of).attributes.get(player_id(id), attribute))
        })?,
    )?;
    let (book_of, hub) = (Arc::clone(players), world.cloned());
    primitives.set(
        "setPlayerAttributeRank",
        lua.create_function(move |_, (id, attribute, rank): (i64, i64, Option<i64>)| {
            let attribute = attribute_of(attribute)?;
            let rank = rank.map(rank_of).transpose()?;
            let hub = hub.as_ref().and_then(Weak::upgrade);
            let store = hub.as_deref().map(crate::app::Hub::attribute_ranks);
            let id = player_id(id);
            let mut book = book(&book_of);
            let changed = book
                .attributes
                .set(id, (attribute, rank), store, wall_clock());
            match changed {
                Ok(changed) => {
                    if let Some(order) = book.attributes.order(id, true).filter(|_| changed) {
                        book.order(id, order);
                    }
                    Ok((true, None))
                }
                Err(why) => Ok((false, Some(why))),
            }
        })?,
    )
}

/// The wall clock's Unix seconds, as the store keeps them.
fn wall_clock() -> i64 {
    i64::try_from(crate::app::hub::wall_clock()).unwrap_or(i64::MAX)
}

#[cfg(test)]
#[path = "attributes_tests.rs"]
mod tests;
