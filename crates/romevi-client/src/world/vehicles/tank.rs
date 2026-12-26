// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order `tank`: the vehicle this game simulates has the server's level in its tank again,
//! whatever this game put in it (a fill-up the server did not take). Set once. A vehicle that is
//! not here any more is let go: its copy, and what was filled in it, went with it.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use romevi_session::Order;
use romevi_session::entity::EntityId;
use serde_json::json;

use crate::game::{Game, entity, native};

/// The levels still to be set, by shared vehicle; the newest word for each counts.
static TANKS: Mutex<BTreeMap<u32, f32>> = Mutex::new(BTreeMap::new());

fn tanks() -> MutexGuard<'static, BTreeMap<u32, f32>> {
    TANKS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The server's words among `received`, in their order.
fn told(received: &[Order]) -> impl Iterator<Item = (u32, f32)> {
    received.iter().filter_map(|order| match order {
        Order::Tank(tank) if (0.0..=1.0).contains(&tank.level) => Some((tank.entity, tank.level)),
        _ => None,
    })
}

/// The server's orders of one turn, on the session's thread.
pub(crate) fn orders(received: &[Order]) {
    let mut tanks = tanks();
    tanks.extend(told(received));
}

/// The session ended: nothing of that server is set any more.
pub(crate) fn clear() {
    tanks().clear();
}

/// Whether a level of that server still waits to be set.
pub(crate) fn holds() -> bool {
    !tanks().is_empty()
}

/// The tank of the copy `vehicle` is `level` full from now on.
pub(super) fn fill(game: &Game, vehicle: u128, level: f32) {
    game.run(
        native!("_SET_PETROL_LEVEL_FRACTION"),
        &[entity(vehicle), json!(level)],
    );
}

/// Once a frame: the levels told, set once this game is in the server's world (`shown`).
pub(super) fn tick(game: &Game, shown: bool) {
    if !shown {
        return;
    }
    let told = std::mem::take(&mut *tanks());
    for (id, level) in told {
        let Some(vehicle) = EntityId::new(id.into()).and_then(crate::world::registry::vehicle)
        else {
            continue;
        };
        fill(game, vehicle, level);
        tracing::info!("fuel: vehicle {id}'s tank is back at the server's {level:.2} of its room");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::order::{Armour, Tank};

    #[test]
    fn only_a_tank_s_levels_are_taken() {
        let tank = |entity, level| Order::Tank(Tank { entity, level });
        let received = [
            tank(7, 0.25),
            Order::Armour(Armour { amount: 1 }),
            tank(8, 1.5),
            tank(9, f32::NAN),
            tank(7, 0.5),
        ];
        let kept: BTreeMap<u32, f32> = told(&received).collect();
        assert_eq!(kept, BTreeMap::from([(7, 0.5)]), "the newest word");
    }
}
