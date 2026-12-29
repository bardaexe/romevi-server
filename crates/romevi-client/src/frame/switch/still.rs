// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! While the camera pulls out and the loading screen is up, nobody steers the player: they, and the car
//! they sit in, stand still and cannot be hurt, until they are let go in the same place (the join did
//! not come about, or the connection is back) or are the next server's.

use serde_json::{Value, json};

use crate::game::{Game, native};

/// An entity as natives give it, as its number.
fn handle(entity: &Value) -> Option<u128> {
    u128::from_str_radix(entity.as_str()?, 16).ok()
}

/// The player and their car, as they are held.
#[derive(Debug, Default)]
pub(in crate::frame) struct Still(Vec<Value>);

impl Still {
    /// Nobody held yet.
    pub(in crate::frame) const fn new() -> Self {
        Self(Vec::new())
    }

    /// Hold the player and the car they sit in.
    pub(in crate::frame) fn hold(&mut self, game: &Game) {
        let Some(ped) = game.ped() else {
            return;
        };
        let seated = [ped.clone(), json!(false)];
        let car = game.entity(native!("GET_VEHICLE_PED_IS_USING"), &seated);
        self.0 = std::iter::once(ped).chain(car).collect();
        self.set(game, true);
    }

    /// Let them go.
    pub(in crate::frame) fn let_go(&mut self, game: &Game) {
        self.set(game, false);
        self.0.clear();
    }

    fn set(&self, game: &Game, held: bool) {
        let live = |body: &&Value| handle(body).is_some_and(|handle| game.valid(handle));
        for body in self.0.iter().filter(live) {
            let args = [body.clone(), json!(held)];
            game.run(native!("FREEZE_ENTITY_POSITION"), &args);
            game.run(native!("SET_ENTITY_INVINCIBLE"), &args);
        }
    }
}
