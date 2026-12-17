// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Other players' looks: the server's `looks` orders, read into a table by player, and each
//! stand-in dressed in its player's look once it is made, made again or made with another
//! model, and whenever its player's look changes. A stand-in dressed in a look whose player went
//! back to the game's own character is made again, in its model's own look.

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_game::outfit::Source;
use romevi_session::Order;

use crate::game::every_style;

/// Each player's look: model and pieces.
static LOOKS: Mutex<BTreeMap<u64, (u64, Vec<u32>)>> = Mutex::new(BTreeMap::new());

fn looks() -> std::sync::MutexGuard<'static, BTreeMap<u64, (u64, Vec<u32>)>> {
    LOOKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `orders`' looks into `table`: an entry with model 0 or no pieces removes its player's.
pub(crate) fn read(table: &mut BTreeMap<u64, (u64, Vec<u32>)>, received: &[Order]) {
    for order in received {
        let Order::Looks(drawn) = order else {
            continue;
        };
        for (player, model, pieces) in &drawn.looks {
            if *model == 0 || pieces.is_empty() {
                table.remove(player);
            } else {
                table.insert(*player, (*model, pieces.clone()));
            }
        }
    }
}

/// From the session thread: the server's orders of one synchronisation.
pub(crate) fn orders(received: &[Order]) {
    read(&mut looks(), received);
}

/// A seat taken back: the looks are sent again.
pub(crate) fn clear() {
    looks().clear();
}

/// What a stand-in is dressed in: its ped and the pieces.
pub(super) type Worn = Option<(u128, Vec<u32>)>;

/// What a live stand-in does about its player's look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Dressing {
    /// Nothing to do.
    Keep,
    /// Dress it in these pieces.
    Dress(Vec<u32>),
    /// Its player went back to the model's own look: make it again.
    Remake,
}

/// For a stand-in `ped` of `model` dressed in `worn`, when its player's look is `look`.
pub(crate) fn dressing(
    ped: u128,
    model: u64,
    worn: &Worn,
    look: Option<&(u64, Vec<u32>)>,
) -> Dressing {
    match (look, worn) {
        // Its model first: the stand-in follows its player's model and is dressed after.
        (Some((wanted, _)), _) if *wanted != model => Dressing::Keep,
        (Some((_, pieces)), Some((dressed, on))) if *dressed == ped && on == pieces => {
            Dressing::Keep
        }
        (Some((_, pieces)), _) => Dressing::Dress(pieces.clone()),
        (None, Some((dressed, _))) if *dressed == ped => Dressing::Remake,
        (None, _) => Dressing::Keep,
    }
}

/// Dress live stand-in `ped` (of `model`) of `player` when its look asks for it; whether it is
/// to be made again instead.
pub(super) fn dress_stand_in(player: u64, ped: u128, model: u64, worn: &mut Worn) -> bool {
    let look = looks().get(&player).cloned();
    match dressing(ped, model, worn, look.as_ref()) {
        Dressing::Keep => false,
        Dressing::Dress(pieces) => {
            tracing::info!(
                "look: stand-in of player {player}: dressing it in its player's look ({} pieces)",
                pieces.len()
            );
            every_style::dress(ped, model, &pieces, Source::Other);
            *worn = Some((ped, pieces));
            false
        }
        Dressing::Remake => {
            tracing::info!(
                "look: stand-in of player {player}: its player went back to the game's own \
                 character; making it again"
            );
            every_style::forget(ped);
            *worn = None;
            true
        }
    }
}
