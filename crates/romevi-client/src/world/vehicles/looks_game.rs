// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The vehicle looks' orders, kept for the frame, and the game's natives behind [`Garage`].

use std::sync::Mutex;
use std::time::Instant;

use romevi_session::Order;
use romevi_session::entity::EntityId;
use serde_json::{Value, json};

use super::looks::{Garage, Looks};
use crate::game::{Game, entity, native};
use crate::world::registry;

static LOOKS: Mutex<Option<Looks>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Looks) -> T) -> T {
    let mut looks = LOOKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(looks.get_or_insert_with(Looks::default))
}

/// The server's orders, on the session thread: what shared vehicles look like.
pub(crate) fn orders(received: &[Order]) {
    for order in received {
        if let Order::VehicleLooks(told) = order {
            with(|looks| {
                for (id, preset, parts) in &told.looks {
                    if let Some(id) = EntityId::new(u64::from(*id)) {
                        looks.told(id, *preset, parts.clone());
                    }
                }
            });
        }
    }
}

/// The session started over: the server tells each look again as the views show its vehicle.
pub(crate) fn clear() {
    with(Looks::clear);
}

/// Once a frame: looks fitted on the copies that stand still and empty.
pub(crate) fn tick(game: &Game, in_world: bool) {
    if !in_world {
        return;
    }
    let mut garage = GameGarage { game };
    with(|looks| looks.frame(&mut garage, registry::vehicle, Instant::now()));
}

pub(super) struct GameGarage<'g, 'a> {
    pub(super) game: &'g Game<'a>,
}

impl GameGarage<'_, '_> {
    fn car(&self, car: u128) -> Value {
        entity(car)
    }
}

impl Garage for GameGarage<'_, '_> {
    fn still_and_empty(&mut self, car: u128) -> Option<(f32, bool)> {
        if !self.game.valid(car) {
            return None;
        }
        let vehicle = self.car(car);
        let speed = self
            .game
            .float(native!("GET_ENTITY_SPEED"), std::slice::from_ref(&vehicle))?;
        let passengers = self
            .game
            .int(
                native!("GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS"),
                std::slice::from_ref(&vehicle),
            )
            .unwrap_or(0);
        // The driver's seat is -1, the passengers' 0 and up.
        let empty = (-1..passengers).all(|seat| {
            self.game.bool(
                native!("IS_VEHICLE_SEAT_FREE"),
                &[vehicle.clone(), json!(seat)],
            )
        });
        Some((speed, empty))
    }

    fn set_preset(&mut self, car: u128, preset: u32) {
        self.game.run(
            native!("VI_SET_VEHICLE_LOOK_PRESET"),
            &[self.car(car), json!(preset)],
        );
    }

    fn slot_of(&mut self, part: u32) -> Option<u32> {
        let slot = self
            .game
            .int(native!("_GET_VEHICLE_MOD_ITEM_SLOT"), &[json!(part)])?;
        (slot != 0).then_some(slot as u32)
    }

    fn is_paint(&mut self, part: u32) -> bool {
        let found = self.game.call(
            native!("_GET_PURCHASABLE_PAINT_RGB"),
            &[json!(part), Value::Null, Value::Null, Value::Null],
        );
        found.and_then(|results| results.first()?.as_bool()) == Some(true)
    }

    fn in_slot(&mut self, car: u128, slot: u32) -> Option<u32> {
        let part = self.game.int(
            native!("_GET_CURRENT_MOD_ITEM_IN_SLOT_ON_VEHICLE"),
            &[self.car(car), json!(slot)],
        )?;
        (part != 0).then_some(part as u32)
    }

    fn fit(&mut self, car: u128, part: u32) {
        self.game.run(
            native!("VI_APPLY_VEHICLE_LOOK_RECIPE"),
            &[self.car(car), json!(part)],
        );
    }

    fn remove(&mut self, car: u128, part: u32) {
        self.game.run(
            native!("VI_REMOVE_VEHICLE_LOOK_RECIPE"),
            &[self.car(car), json!(part)],
        );
    }

    fn siren(&mut self, car: u128) -> bool {
        self.game
            .bool(native!("IS_VEHICLE_SIREN_ON"), &[self.car(car)])
    }

    /// The switch the copies' siren uses (`super::siren`), so both agree; its sound is left as
    /// it was.
    fn set_siren(&mut self, car: u128, on: bool) {
        super::lights::switch_siren(self.game, self.car(car), on);
    }
}
