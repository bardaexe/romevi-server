// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Changing a person in place (the preview person, the player's own): from the look it shows to
//! another of the same model, only the categories of the pieces that go come off, and only the
//! pieces that are new, or that came off with them, go on. A piece kept in another colour comes off and goes on again in it.
//! A piece to take off whose category never comes off (the body, face, hair, make-up) cannot go
//! in place: the person is made anew instead.

use super::orders::Wanted;
use crate::game::dress::Change;

/// The change from `current` to `wanted` on a person drawn in `worn` (piece, category), the
/// pieces of both in `recoloured` to go on in another colour, where `comes_off` says which
/// categories may come off; none when it cannot be made in place.
pub(crate) fn change_of(
    worn: &[(u32, u32)],
    current: &[u32],
    wanted: &[u32],
    recoloured: &[u32],
    comes_off: impl Fn(u32) -> bool,
) -> Option<Change> {
    let category_of = |piece: u32| {
        worn.iter()
            .find(|(item, _)| *item == piece)
            .map(|(_, category)| *category)
    };
    let mut cleared = Vec::new();
    let mut gone = Vec::new();
    for &piece in current.iter().filter(|piece| !wanted.contains(piece)) {
        // A piece the game never drew has nothing to take off.
        let Some(category) = category_of(piece) else {
            continue;
        };
        if !comes_off(category) {
            return None;
        }
        gone.push(piece);
        if !cleared.contains(&category) {
            cleared.push(category);
        }
    }
    for &piece in recoloured {
        let Some(category) = category_of(piece) else {
            continue;
        };
        if !comes_off(category) {
            return None;
        }
        if !cleared.contains(&category) {
            cleared.push(category);
        }
    }
    let may_go: Vec<u32> = worn
        .iter()
        .filter(|(item, category)| *item != 0 && cleared.contains(category))
        .map(|(item, _)| *item)
        .collect();
    let put = wanted
        .iter()
        .copied()
        .filter(|&piece| match category_of(piece) {
            Some(category) => cleared.contains(&category),
            // New, or not drawn the last time: put on.
            None => true,
        })
        .collect();
    Some(Change { may_go, put, gone })
}

/// The pieces of both `current` and `wanted` whose colour differs.
pub(crate) fn recoloured(current: &Wanted, wanted: &Wanted) -> Vec<u32> {
    let colour = |look: &Wanted, piece: u32| {
        look.variants
            .iter()
            .find(|(of, _)| *of == piece)
            .map(|(_, key)| *key)
    };
    wanted
        .pieces
        .iter()
        .copied()
        .filter(|&piece| current.pieces.contains(&piece))
        .filter(|&piece| colour(current, piece) != colour(wanted, piece))
        .collect()
}
