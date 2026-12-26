// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's side of a ped's fall ([`super::falls::Body`]), and whether this build can make
//! one.

use serde_json::{Value, json};

use crate::game::Game;
use crate::game::native;

use super::falls::Body;

/// Whether this build can make a shared ped fall and get up by itself, as the server is told
/// (`ped.support`). Not yet: no way of making a ped go limp for a given time has been checked in
/// this game build. The natives table has no ragdoll call with a known time, its ragdoll request
/// takes a block nobody has laid out, and the game's knock-out task is not known to let the ped
/// get up. A checked way goes into [`Live::go_limp`], and this says yes then.
pub(super) fn supported() -> bool {
    false
}

/// A copy's ped in the game, for its fall.
pub(super) struct Live<'a> {
    pub(super) game: &'a Game,
    pub(super) ped: &'a Value,
    /// This game simulates it: only then may it fall over by itself once it is held again.
    pub(super) simulating: bool,
    /// The server holds it in place.
    pub(super) frozen: bool,
}

impl Body for Live<'_> {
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

    /// No checked way yet ([`supported`]): nothing is called.
    fn go_limp(&mut self, _ms: u16) -> bool {
        false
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
