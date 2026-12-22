// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit b442f07e (its pull
// request 1483): `mods/sixm/src/ped_shape.rs` (`supported`, `tick`), with the credits
// `controls.rs` and `game.rs` give (VI:MP, the Modmee Character Editor, Z-ROX: credit KLVS and
// Z-ROX, SixNG, Kerosene). Changed by the ROME VI contributors, 2026: the shapes are the
// framework's to keep (one value of [`Shapes`]); the build is the one `crate::image` attached and
// its functions are checked by their bytes; nothing is called before that.

//! A player's build (fat and muscle by part of the body) and size on their ped, as the server
//! keeps it: [`add`] turns a shape's controls into the game's, [`Shapes`] holds each player's on
//! the ped that is theirs here (their own character, or the stand-in for another player), and
//! gives each ped its own back when the shape goes or the player has another ped.
//!
//! The game keeps numbers in a ped's rig that make a part of the body bigger or smaller ("body
//! controls"), and its size in the spare slots of its matrix. Only on build 1.0.2.1, and only
//! once the three functions called start with their bytes ([`available`]). Not checked in the
//! game.

mod controls;
mod game;
mod hold;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::time::Instant;

use crate::image::Image;

pub use controls::{MAX_CONTROLS, add};
pub use hold::Want;

/// Whether this game's functions are the ones the shapes call: checked once each, and logged.
pub fn available(image: &Image) -> bool {
    crate::ui::code::all_hold(image, &game::CODES)
}

/// Every player's shape, by `K`, and the peds it is held on.
pub struct Shapes<K> {
    peds: hold::Peds<K, game::Live>,
}

impl<K: Ord + Copy> Default for Shapes<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Ord + Copy> Shapes<K> {
    pub const fn new() -> Self {
        Shapes {
            peds: hold::Peds::new(),
        }
    }

    /// `who`'s whole shape is `want` now; an empty one gives their ped its own back. Refused
    /// when [`hold::MAX_PEDS`] players have one already.
    pub fn ask(&mut self, who: K, want: Want) -> Result<(), &'static str> {
        self.peds.ask(who, want)
    }

    /// Every shape ends (a new session): the peds get their own back at the next step.
    pub fn clear(&mut self) {
        self.peds.clear();
    }

    /// Everyone with a shape, or with a ped a shape is still on: whose ped the step needs.
    pub fn who(&self) -> Vec<K> {
        self.peds.who()
    }

    /// Holds every shape on its player's ped in `here` (by player, the ped's script reference),
    /// under the game's native lock. Nothing while no shape is wished or held.
    ///
    /// # Safety
    /// On the game's main thread, from the frame tick, inside the framework's script scope, and
    /// only once [`available`] answered true.
    pub unsafe fn step(&mut self, image: &'static Image, here: &BTreeMap<K, u128>, now: Instant) {
        if self.peds.idle() {
            return;
        }
        let peds = &mut self.peds;
        let mut body = || peds.step(here, now, |guid| game::Live::open(image, guid));
        // SAFETY: the caller's promise; the body calls only the three functions `available`
        // checked, with what they take.
        unsafe { crate::ui::under_native_lock(image, "holding the players' shapes", &mut body) };
    }
}
