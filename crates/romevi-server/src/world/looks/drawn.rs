// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The `looks` order every game hears: players' models and pieces, the colours of those with
//! pieces in another colour than their normal one, and the heights of those whose look has one.
use romevi_session::Look;
use romevi_session::order::{Looks as Drawn, Order};

/// The `looks` order for these players' looks (none: the game's own character).
pub(super) fn order<'a>(entries: impl Iterator<Item = (u64, Option<&'a Look>)>) -> Order {
    let mut order = Drawn {
        looks: Vec::new(),
        variants: Vec::new(),
        heights: Vec::new(),
    };
    for (player, look) in entries {
        let Some(look) = look else {
            order.looks.push((player, 0, Vec::new()));
            continue;
        };
        order.looks.push((player, look.model, look.pieces.clone()));
        if !look.variants.is_empty() {
            order.variants.push((player, look.variants.clone()));
        }
        if look.height != 0 {
            order.heights.push((player, look.height));
        }
    }
    Order::Looks(order)
}
