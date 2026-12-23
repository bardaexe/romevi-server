// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's main thread's side: placed files given to the game, and the model requests' gate.

use super::{place, shared};
use romevi_game::image::Image;
use romevi_game::stream::Offer;

/// How many files are given to the game in one frame at most.
const OFFERS_PER_FRAME: usize = 8;

/// Whether `model` is a streamed model whose files are not live in the game yet: it is not asked
/// of the game until they are.
pub fn waiting(model: u64) -> bool {
    shared::lock()
        .as_ref()
        .is_some_and(|shared| shared.waiting.contains_key(&model))
}

/// Give the game what was placed for it, a few files a frame, then one step of the textures.
///
/// # Safety
/// On the framework's script thread, inside its scope (the features' tick).
pub unsafe fn tick(image: &Image) {
    // SAFETY: the caller's promise.
    unsafe {
        files(image);
        if romevi_game::probe::assets() {
            trial(image);
        }
        super::textures::tick(image);
    }
}

/// The development trial: the files listed in `replace` leave the queue for their round.
///
/// # Safety
/// As [`tick`].
unsafe fn trial(image: &Image) {
    let mut guard = shared::lock();
    let Some(shared) = guard.as_mut() else {
        return;
    };
    let shared::Shared { trial, routes, .. } = shared;
    // SAFETY: the caller's promise.
    unsafe { trial.tick(image, routes, std::time::Instant::now()) };
}

/// Give the game a few of the files placed for it.
///
/// # Safety
/// As [`tick`].
unsafe fn files(image: &Image) {
    let mut guard = shared::lock();
    let Some(shared) = guard.as_mut() else {
        return;
    };
    if romevi_game::probe::assets() {
        let now = std::time::Instant::now();
        let (rounds, given) = shared.pending.drain(..).partition(|one| one.replace);
        shared.pending = given;
        for placed in <std::collections::VecDeque<place::Placed>>::into_iter(rounds) {
            shared.trial.start(placed, now);
        }
    }
    if shared.pending.is_empty() {
        return;
    }
    let count = shared.pending.len().min(OFFERS_PER_FRAME);
    let batch: Vec<place::Placed> = shared.pending.drain(..count).collect();
    let offers: Vec<Offer<'_>> = batch
        .iter()
        .map(|placed| Offer {
            key: &placed.key,
            hash: &placed.hash,
            path: &placed.path,
            replace: placed.replace,
            archetypes: placed.kind == romevi_session::assets::Kind::Archetypes,
        })
        .collect();
    // SAFETY: the caller's promise.
    let outcomes = unsafe { romevi_game::stream::give(image, &mut shared.routes, &offers) };
    for (placed, outcome) in batch.iter().zip(outcomes) {
        if let romevi_game::stream::Outcome::Refused(why) = outcome
            && !romevi_game::stream::code::supported(image)
        {
            tracing::warn!("assets: {why}");
            shared.failure = Some(romevi_session::assets::state::Failure::Build);
            shared.pending.clear();
        }
        shared.offered(&placed.key, outcome);
    }
}
