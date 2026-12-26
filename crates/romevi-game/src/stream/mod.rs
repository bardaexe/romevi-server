// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Giving the game loose files of its own formats through its raw streamer: a new asset is
//! registered with its module (an archetype file then requested, so its models can be spawned),
//! a stock one listed in `replace` and not loaded is pointed at the file. Which route a file takes
//! is [`routes`] (tested against a fake game); the game's side is [`live`]; the addresses are
//! [`code`].

pub mod code;
pub mod live;
pub mod routes;
pub mod slots;

pub use routes::{Back, Entry, Game, NO_ROOM, Offer, Outcome, Raw, Refusal, Routes, Slot};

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

/// Run `body` with the game's streaming, under the native lock: its answer, or why there is none.
///
/// # Safety
/// As [`give`]; `body` calls only what the game's side offers.
pub unsafe fn on_game<T>(
    image: &Image,
    body: impl FnOnce(&mut dyn Game) -> T,
) -> Result<T, Refusal> {
    let mut answer = Err("the game faulted in its streaming");
    let mut body = Some(body);
    let mut run = || {
        if let Some(body) = body.take() {
            answer = live::Live::open(image).map(|mut game| body(&mut game));
        }
    };
    // SAFETY: the caller's promise; the game's side calls only checked functions.
    unsafe { crate::ui::under_native_lock(image, "looking at streamed assets", &mut run) };
    answer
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
