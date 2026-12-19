// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's attachment orders, read on the session thread into the kept table.

use romevi_session::{Order, PlayerId};

use super::{keep, with};

/// The server's orders of one turn: each player's weapon and the attachments wanted on it.
pub(crate) fn orders(received: &[Order]) {
    for order in received {
        if let Order::WeaponAttachments(told) = order {
            with(|kept| {
                for (player, weapon, attachments) in &told.players {
                    kept.told(PlayerId::new(*player), *weapon, attachments.clone());
                }
            });
        }
    }
}

/// The session started over: the server tells every list again once the game is in the world.
pub(crate) fn clear() {
    with(keep::Attachments::clear);
}
