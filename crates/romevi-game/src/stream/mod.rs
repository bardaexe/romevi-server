// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Giving the game loose files of its own formats through its raw streamer: a new asset is
//! registered with its module (an archetype file then requested, so its models can be spawned),
//! a stock one listed in `replace` and not loaded is pointed at the file. Which route a file takes
//! is [`routes`] (tested against a fake game); the game's side is [`live`]; the addresses are
//! [`code`].

pub mod code;
pub mod live;
pub mod room;
pub mod routes;
pub mod slots;

pub use routes::{Game, NO_ROOM, Offer, Outcome, Raw, Refusal, Routes, Slot};

use crate::image::Image;

/// Offer each of `offers` to the game, under the native lock, on the framework's script thread:
/// what became of each, in order. All are refused, with the reason, when the game is not the
/// build the addresses are for or its streaming is not up.
///
/// # Safety
/// On the framework's script thread, inside its scope (the features' tick).
pub unsafe fn give(image: &Image, routes: &mut Routes, offers: &[Offer<'_>]) -> Vec<Outcome> {
    let mut outcomes = Vec::with_capacity(offers.len());
    let mut body = || {
        outcomes.clear();
        match live::Live::open(image) {
            Ok(mut game) => {
                for offer in offers {
                    let outcome = routes.offer(&mut game, offer);
                    log(offer, outcome);
                    outcomes.push(outcome);
                }
            }
            Err(why) => outcomes.extend(offers.iter().map(|_| Outcome::Refused(why))),
        }
    };
    // SAFETY: the caller's promise; the body calls only checked functions.
    let ran = unsafe { crate::ui::under_native_lock(image, "giving streamed assets", &mut body) };
    if !ran {
        outcomes = offers
            .iter()
            .map(|_| Outcome::Refused("the game faulted while taking a file"))
            .collect();
    }
    outcomes
}

/// One line of the registration log for a file.
fn log(offer: &Offer<'_>, outcome: Outcome) {
    if outcome.live() {
        tracing::info!(
            "assets: {} ({}): {}",
            offer.key,
            offer.path,
            outcome.words()
        );
    } else {
        tracing::warn!(
            "assets: {} ({}): {}",
            offer.key,
            offer.path,
            outcome.words()
        );
    }
}

#[cfg(test)]
mod tests;
