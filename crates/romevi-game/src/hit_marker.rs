// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own hit marker, at the crosshair.
//!
//! The game marks a hit where it deals the damage: it adds flags to one byte of the crosshair's
//! state ([`ADD`]), and the crosshair's update turns what was added since the last frame into the
//! marker (`+0x27F3800`), if the player's own setting for hit markers is on. A damage that is
//! withheld (`crate::hooks`) never comes that far, so nothing marks it. Here the same flags are added
//! for such a hit; whether, where and how long a marker shows stays the game's.
//!
//! Which flag: the one the game uses for a hit it does not look the target up for. With the other,
//! `0x01`, it asks the ped under the crosshair first, and some are not marked. Read in the image's
//! code; not seen in the game. See `docs/design/GAME-HOOKS.md`.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::image::Image;

/// A pointer to the crosshair's state (offset from the image base).
const CROSSHAIR: u64 = 0x74F_8AA8;
/// `(crosshair, flags)`: what the game marks a hit with; it is `or byte ptr [rcx + 0x1C9], dl`.
const ADD: u64 = 0x5EB_C4D0;
const ADD_BYTES: [u8; 7] = [0x08, 0x91, 0xC9, 0x01, 0x00, 0x00, 0xC3];
/// The byte the flags are added to, inside the crosshair's state.
const ADDED: u64 = 0x1C9;

/// Someone was hit, and they died of it.
const HIT: u8 = 0x08;
const DOWN: u8 = 0x02;

/// What the marker says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    Hit,
    Kill,
}

impl Marker {
    const fn flags(self) -> u8 {
        match self {
            Marker::Hit => HIT,
            Marker::Kill => HIT | DOWN,
        }
    }
}

/// The byte the flags are added to. None when this build's game is another than the one read, or has
/// no crosshair yet.
fn added(image: &Image) -> Option<&'static AtomicU8> {
    if image.read(image.at(ADD)) != Some(ADD_BYTES) {
        return None;
    }
    let state = image.read_u64(image.at(CROSSHAIR)).filter(|at| *at != 0)?;
    let added = state.checked_add(ADDED)?;
    image.read::<1>(added)?;
    // SAFETY: a byte of the crosshair's state, just read; the state lasts as long as the game, whose
    // own function changes the byte the same way from any of its threads.
    Some(unsafe { AtomicU8::from_ptr(added as *mut u8) })
}

/// Mark a hit at the crosshair. False when there is none: nothing is written then.
pub fn show(image: &Image, marker: Marker) -> bool {
    let added = added(image);
    if let Some(added) = added {
        added.fetch_or(marker.flags(), Ordering::Relaxed);
    }
    added.is_some()
}

/// Run `what`, and leave out the marks it adds.
pub fn unmarked(image: &Image, what: impl FnOnce()) {
    let added = added(image);
    let before = added.map_or(0, |added| added.load(Ordering::Relaxed));
    what();
    if let Some(added) = added {
        added.fetch_and(before, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kill_is_marked_as_a_hit_that_put_someone_down() {
        assert_eq!(Marker::Hit.flags(), 0x08);
        assert_eq!(Marker::Kill.flags(), 0x0A);
    }

    #[test]
    fn the_place_is_the_one_the_game_s_function_writes() {
        // `08 91 <offset>`: or byte ptr [rcx + offset], dl; then ret.
        let [0x08, 0x91, offset @ .., _] = ADD_BYTES else {
            panic!("another instruction");
        };
        assert_eq!(u64::from(u32::from_le_bytes(offset)), ADDED);
    }
}
