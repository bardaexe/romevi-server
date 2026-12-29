// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Other players' looks: the server's `looks` orders, read into a table by player. Each stand-in is dressed
//! in its player's look once it is made, made again or made with another model; when the look changes or
//! the player goes back to the game's own character, somebody else takes the stand-in's place
//! (`super::change`).

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_session::{Look, Order, PlayerId};

/// Each player's look: model, pieces and their colours.
static LOOKS: Mutex<BTreeMap<u64, Look>> = Mutex::new(BTreeMap::new());

pub(super) fn looks() -> std::sync::MutexGuard<'static, BTreeMap<u64, Look>> {
    LOOKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `orders`' looks into `table`: an entry with model 0, or with no pieces and no height, removes
/// its player's.
pub(crate) fn read(table: &mut BTreeMap<u64, Look>, received: &[Order]) {
    for order in received {
        let Order::Looks(drawn) = order else {
            continue;
        };
        for (player, model, pieces) in &drawn.looks {
            let variants = drawn
                .variants
                .iter()
                .find(|(of, _)| of == player)
                .map(|(_, variants)| variants.clone())
                .unwrap_or_default();
            let height = drawn
                .heights
                .iter()
                .find(|(of, _)| of == player)
                .map_or(0, |(_, height)| *height);
            let look = Look::with_variants(*model, pieces.clone(), variants).with_height(height);
            if look.model == 0 || look.is_plain() {
                table.remove(player);
            } else {
                table.insert(*player, look);
            }
        }
    }
}

/// From the session thread: the server's orders of one synchronisation.
pub(crate) fn orders(received: &[Order]) {
    read(&mut looks(), received);
}

/// A seat taken back: the looks are sent again as the views show their players.
pub(crate) fn clear() {
    looks().clear();
}

/// Player `id`'s look, if they have one.
pub(super) fn of(id: PlayerId) -> Option<Look> {
    looks().get(&id.get()).cloned()
}
