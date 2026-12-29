// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The vehicles' parts in the frame (`super::parts`): the server's orders kept for it, whether this
//! game can (`vehicle.parts.support`), and the game's natives and memory behind [`Bench`]. The whole
//! list is read in memory (`romevi_game::entities::fitted_parts`); parts go on and off by the natives
//! `super::looks_game` uses.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use romevi_game::entities::fitted_parts::{self, Records};
use romevi_game::hooks::decode::Memory;
use romevi_game::pools;
use romevi_session::entity::{self, EntityId};
use romevi_session::packet::ToServer;
use romevi_session::vehicle_parts::PARTS_ANNOUNCED;
use romevi_session::{Order, PlayerId};

use super::copies::Vehicles;
use super::looks::Garage;
use super::looks_game::GameGarage;
use super::parts::{Bench, Car, Parts};
use super::tick::vehicles_of;
use crate::game::Game;

#[derive(Default)]
struct State {
    parts: Parts<Records>,
    /// Each part's slot in the game's catalog, as asked once.
    slots: HashMap<u32, Option<u32>>,
    /// Whether this build has the layout; none until the game was asked.
    can: Option<bool>,
    /// The server was told that this game can, this session.
    told: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut state: MutexGuard<'_, Option<State>> =
        STATE.lock().unwrap_or_else(PoisonError::into_inner);
    f(state.get_or_insert_default())
}

/// From the session thread: the server's orders of one synchronisation.
pub(super) fn orders(received: &[Order]) {
    let now = Instant::now();
    for order in received {
        let Order::VehicleParts(told) = order else {
            continue;
        };
        with(|state| {
            for one in &told.vehicles {
                if let Some(id) = EntityId::new(u64::from(one.entity)) {
                    state.parts.told(id, one.clone(), now);
                }
            }
        });
    }
}

/// For the session thread: that this game can, once a session, to a server that announced it.
pub(super) fn support() -> Option<ToServer> {
    let announced = crate::platform::features::current()
        .is_some_and(|features| features.system(PARTS_ANNOUNCED));
    with(|state| {
        let say = announced && state.can == Some(true) && !state.told;
        state.told |= say;
        say.then_some(ToServer::FittedSupport)
    })
}

/// The session ended: the next server tells its own, and is told anew.
pub(super) fn clear() {
    with(|state| {
        state.parts.clear();
        state.told = false;
    });
}

/// Once a frame, after the copies are made: their parts fitted and read, and what to tell the server
/// queued. Nothing before the server was told that this game can.
pub(super) fn fit(
    game: &Game,
    vehicles: &mut Vehicles,
    me: Option<PlayerId>,
    entities: &[entity::Shared],
    now: Instant,
) {
    let cars: Vec<Car> = vehicles_of(entities)
        .filter_map(|shared| {
            let guid = vehicles.copies.get(&shared.id)?.body.live()?;
            Some(Car {
                id: shared.id,
                guid,
                simulating: me.is_some() && shared.simulator == me,
            })
        })
        .collect();
    let told = with(|state| {
        state
            .can
            .get_or_insert_with(|| fitted_parts::supported(game.image()));
        if !state.told {
            return Vec::new();
        }
        let mut bench = GameBench {
            garage: GameGarage { game },
            slots: &mut state.slots,
        };
        state.parts.step(&mut bench, &cars, now)
    });
    vehicles.outgoing.extend(told);
}

struct GameBench<'s, 'g, 'a> {
    garage: GameGarage<'g, 'a>,
    slots: &'s mut HashMap<u32, Option<u32>>,
}

impl Bench for GameBench<'_, '_, '_> {
    type Mark = Records;

    fn mark(&mut self, car: u128) -> Option<(Records, bool)> {
        let image = self.garage.game.image();
        // SAFETY: the step runs from the features' tick, inside the framework's script scope on the
        // game's main thread.
        let address = unsafe { romevi_game::hooks::entity_address(image, car) }?;
        let handle = image.u32(address + pools::field::HANDLE)?;
        let (_, _, components) = pools::places(image.base);
        let records = fitted_parts::records(image, components, handle)?;
        let waiting = records.waiting;
        Some((records, waiting))
    }

    fn parts(&mut self, mark: &Records) -> Option<BTreeMap<u32, u32>> {
        let fitted = fitted_parts::parts(self.garage.game.image(), mark)?;
        for one in &fitted {
            self.slots.insert(one.part, Some(one.slot));
        }
        Some(fitted.iter().map(|one| (one.slot, one.part)).collect())
    }

    fn slot_of(&mut self, part: u32) -> Option<u32> {
        if let Some(slot) = self.slots.get(&part) {
            return *slot;
        }
        let slot = self.garage.slot_of(part);
        self.slots.insert(part, slot);
        slot
    }

    fn speed_and_empty(&mut self, car: u128) -> Option<(f32, bool)> {
        self.garage.still_and_empty(car)
    }

    fn set_preset(&mut self, car: u128, preset: u32) {
        self.garage.set_preset(car, preset);
    }

    fn fit(&mut self, car: u128, part: u32) {
        self.garage.fit(car, part);
    }

    fn remove(&mut self, car: u128, part: u32) {
        self.garage.remove(car, part);
    }

    fn siren(&mut self, car: u128) -> bool {
        self.garage.siren(car)
    }

    fn set_siren(&mut self, car: u128, on: bool) {
        self.garage.set_siren(car, on);
    }
}
