// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's side of a ped's fall ([`super::falls::Body`]), and whether this build can make
//! one.

use romevi_game::pose::limp;
use serde_json::{Value, json};

use crate::game::Game;
use crate::game::native;

use super::falls::Body;

/// Whether this build can make a shared ped fall and get up by itself, as the server is told
/// (`ped.support`): the game's message that lets a ped go limp for a time is where it is on the
/// checked build (`romevi_game::pose::limp::known`). On any other build nothing is called and a
/// fall is answered `'unsupported'`.
pub(super) fn supported(game: &Game) -> bool {
    limp::known(game.image())
}

/// A copy's ped in the game, for its fall.
pub(super) struct Live<'a, 'image> {
    pub(super) game: &'a Game<'image>,
    pub(super) ped: &'a Value,
    /// This game simulates it: only then may it fall over by itself once it is held again.
    pub(super) simulating: bool,
    /// The server holds it in place.
    pub(super) frozen: bool,
}

impl Live<'_, '_> {
    /// The ped as the game's lookup takes it.
    fn guid(&self) -> Option<u128> {
        u128::from_str_radix(self.ped.as_str()?, 16)
            .ok()
            .filter(|guid| *guid != 0)
    }
}

impl Body for Live<'_, '_> {
    fn release(&mut self) {
        self.game.run(
            native!("SET_PED_CAN_RAGDOLL"),
            &[self.ped.clone(), json!(true)],
        );
        if self.frozen {
            self.game.run(
                native!("FREEZE_ENTITY_POSITION"),
                &[self.ped.clone(), json!(false)],
            );
        }
    }

    /// Through the game's relax message, `ms` as both its shortest and its longest time; after
    /// [`Body::release`] let it ragdoll. False, with nothing called, on a build that is not the
    /// checked one ([`supported`]) or for a ped the game no longer has.
    fn go_limp(&mut self, ms: u16) -> bool {
        let image = self.game.image();
        let Some(guid) = self.guid() else {
            return false;
        };
        // SAFETY: the frame tick, inside the framework's script scope (`Game::new`'s promise).
        let Some(address) = (unsafe { romevi_game::hooks::entity_address(image, guid) }) else {
            return false;
        };
        let ms = i32::from(ms);
        // SAFETY: as above; the ped was found this frame.
        unsafe { limp::relax(image, address, ms, ms) }
    }

    fn limp(&self) -> bool {
        self.game
            .bool(native!("IS_PED_RAGDOLL"), std::slice::from_ref(self.ped))
    }

    fn getting_up(&self) -> bool {
        self.game
            .bool(native!("IS_PED_GETTING_UP"), std::slice::from_ref(self.ped))
    }

    /// As the hand-over leaves it: a copy only the server moves does not fall over by itself.
    /// Its invincibility is never touched here.
    fn hold(&mut self) {
        self.game.run(
            native!("SET_PED_CAN_RAGDOLL"),
            &[self.ped.clone(), json!(self.simulating)],
        );
        if self.frozen {
            self.game.run(
                native!("FREEZE_ENTITY_POSITION"),
                &[self.ped.clone(), json!(true)],
            );
        }
    }
}
