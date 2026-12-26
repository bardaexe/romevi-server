// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps of each shared vehicle for every game to show (protocol 29), put on this
//! game's copies: the engine lock, the dirt, what is in the tank
//! (`super::state_fuel`) and the number plate (`super::state_plate`). The
//! decisions alone, over [`Workshop`] (the game's natives,
//! `state_game`; the tests give a fake).
//!
//! **Engine lock.** A locked copy has the game's "cannot start" flag set
//! (`_SET_VEHICLE_CAN_START_ENGINE`) and its engine turned off with "no auto start"
//! (`SET_VEHICLE_ENGINE_ON`), in every game, on every copy. While locked it is watched every
//! [`CHECK_EVERY`]: an engine that runs anyway is stopped again, and counted. Unlocked, the flag
//! is cleared and "no auto start" with it; the engine stays off until the driver starts it. All
//! three at once, because only the watch is certain without the game: what the flag holds off
//! is still to be seen in the game.
//!
//! **Dirt** (every [`DIRT_EVERY`]). A copy this game does not simulate gets the views' dirt when
//! it differs from what this game last put on it (`SET_VEHICLE_DIRT_LEVEL`); going to 0 also
//! washes the splatter off (`WASH_DECALS_FROM_VEHICLE`). The car this game simulates gets dirty
//! as it is driven: its level is read (`GET_VEHICLE_DIRT_LEVEL`) and said (`vehicle.dirt`) when
//! the views have none yet, when it is [`DIRT_REPORT_STEP`] or more from theirs, or when it is
//! clean and theirs is not; the same level not again within [`REPORT_AGAIN`]. When the views'
//! dirt changed to one this game did not say, the server's word is new (a resource set it): it
//! is put on, and nothing is read for [`SETTLE`].
//!
//! **Fireproof** (protocol 36). A fireproof copy has the game's two switches on together: no
//! engine fire (`SET_DISABLE_VEHICLE_ENGINE_FIRES`) and no petrol tank damage
//! (`SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE`), put on when it becomes fireproof and again every
//! [`FIREPROOF_AGAIN`] while it is, in case the game cleared them (a repair, say). Taken off
//! only from a copy this game put them on. Damage is not touched.
//!
//! **Held in place and invincible** (protocol 39). A held copy is frozen where it is
//! (`FREEZE_ENTITY_POSITION`); an invincible one takes no damage (`SET_ENTITY_INVINCIBLE`, which a
//! copy this game does not simulate has in any case) and its tyres do not burst. Put on when the
//! views say so and again every [`FIREPROOF_AGAIN`], as a repair, a driver held with their car or
//! the game may have cleared them; taken off only from a copy this game put them on.
//!
//! **How it drives** (protocol 40). A copy whose vehicle a resource changed is given more power, more
//! or less top speed and grip ([`Workshop::handle`]), in every game, so the next driver's game has it
//! already; again every [`FIREPROOF_AGAIN`], and back to the model's own when it is taken away.
//!
//! A copy made again (another game entity for the same vehicle) starts over.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::{EntityId, VehicleDetail, dirt_level, dirt_steps};
use romevi_session::handling::Handling;
use romevi_session::packet::ToServer;
use romevi_session::plate::MAX_PLATE;

use super::state_fuel::{FUEL_EVERY, Fuel, TankReading, fuel};
use super::state_plate::{NumberPlate, PLATE_EVERY, Reading, plate};

/// How often a locked engine is looked at.
pub(super) const CHECK_EVERY: Duration = Duration::from_millis(250);
/// How often a copy's switches (fireproof, held, invincible) are put on again while they stay on.
pub(super) const FIREPROOF_AGAIN: Duration = Duration::from_secs(2);
/// How often the copies' dirt is looked at: it moves slowly.
pub(super) const DIRT_EVERY: Duration = Duration::from_secs(2);
/// How far the simulated car's dirt must move from the views' before it is said: 8 of the
/// views' steps (`romevi_session::entity::DIRT_STEPS`), so a car going from clean to the
/// dirtiest is said about 25 times.
pub(super) const DIRT_REPORT_STEP: f32 = 0.04;
/// After this game put a value on a copy it does not read it back for this long.
pub(super) const SETTLE: Duration = Duration::from_secs(1);
/// A value said and not yet in the views is said again after this.
pub(super) const REPORT_AGAIN: Duration = Duration::from_secs(2);

/// The game's vehicle natives this module calls; the tests give a fake.
pub(super) trait Workshop {
    /// Whether the copy's engine runs (`GET_IS_VEHICLE_ENGINE_RUNNING`).
    fn engine_running(&mut self, car: u128) -> bool;
    /// The copy cannot start, and its engine is off with "no auto start".
    fn lock_engine(&mut self, car: u128);
    /// The copy can start again, its engine off without "no auto start".
    fn unlock_engine(&mut self, car: u128);
    /// The copy's engine fires and petrol tank damage held off (`on`), or let be again.
    fn fireproof(&mut self, car: u128, on: bool);
    /// The copy held where it is, or let go.
    fn freeze(&mut self, car: u128, on: bool);
    /// How the copy drives, from now on.
    fn handle(&mut self, car: u128, handling: Handling);
    /// The copy takes no damage, or does; `hurt_here`: this game simulates it, so without the
    /// switch it can be hurt here.
    fn invincible(&mut self, car: u128, on: bool, hurt_here: bool);
    /// The copy's dirt level, 0.0 to 1.0 (`GET_VEHICLE_DIRT_LEVEL`); none when the game does not
    /// say.
    fn dirt(&mut self, car: u128) -> Option<f32>;
    fn set_dirt(&mut self, car: u128, level: f32);
    /// Wash the splatter off the copy.
    fn wash(&mut self, car: u128);
    /// What the copy's tank holds; none when it has none, or the game does not say.
    fn tank(&mut self, car: u128) -> Option<TankReading>;
    /// The copy's tank is `level` full from now on, 0.0 to 1.0.
    fn set_fuel(&mut self, car: u128, level: f32);
    /// Whether this game build has the plate's layout as the framework reads it; asked once.
    fn plates_supported(&mut self) -> bool;
    /// The copy's plate as the game keeps it; none when it cannot be read.
    fn plate(&mut self, car: u128) -> Option<Reading>;
    /// Write `text` as the copy's plate, for the game to build again; false when it could not.
    fn write_plate(&mut self, car: u128, text: [u8; MAX_PLATE]) -> bool;
}

/// One shared vehicle's copy as this step sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Car {
    pub(super) id: EntityId,
    /// The game entity of the copy.
    pub(super) guid: u128,
    /// What the views carry of it.
    pub(super) view: VehicleDetail,
    /// This game simulates it.
    pub(super) simulating: bool,
}

/// What this game did with one copy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Kept {
    /// The copy it was done to; another starts over.
    guid: u128,
    /// The engine lock this game last put on the copy.
    locked: Option<bool>,
    /// Whether this game put the fireproof switches on the copy.
    fireproof: bool,
    /// Whether this game froze the copy, and made it invincible as the views say.
    frozen: bool,
    invincible: bool,
    /// How this game made the copy drive.
    handling: Handling,
    dirt: Dirt,
    fuel: Fuel,
    plate: NumberPlate,
}

/// What this game did with one copy's dirt, in the views' steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Dirt {
    /// The dirt the views last carried.
    seen: Option<u8>,
    /// What the copy has, as this game last put it on or read it; and when it put it on.
    applied: Option<u8>,
    put_at: Option<Instant>,
    /// What this game last said, and when.
    reported: Option<(u8, Instant)>,
}

/// What this game did with every copy, and when it last looked.
#[derive(Debug, Default)]
pub(super) struct States {
    cars: BTreeMap<EntityId, Kept>,
    engine_checked: Option<Instant>,
    fireproof_checked: Option<Instant>,
    dirt_checked: Option<Instant>,
    fuel_checked: Option<Instant>,
    plate_checked: Option<Instant>,
    /// Whether this game build has the plate's layout; asked the first time.
    plates: Option<bool>,
    /// "The game did not rebuild the plate of a copy" was logged.
    unbuilt: bool,
    /// Starts of a locked engine this game stopped.
    pub(super) starts_stopped: u32,
}

/// Whether `every` passed since `last`, which then becomes `now`.
fn due(last: &mut Option<Instant>, every: Duration, now: Instant) -> bool {
    let due = last.is_none_or(|at| now.saturating_duration_since(at) >= every);
    if due {
        *last = Some(now);
    }
    due
}

/// A switch this game `kept` on or off and the views want `wanted`: what to put on the copy, if
/// anything (`again`: also what is on already).
fn switched(kept: &mut bool, wanted: bool, again: bool) -> Option<bool> {
    let was = std::mem::replace(kept, wanted);
    (was != wanted || (wanted && again)).then_some(wanted)
}

impl States {
    /// The copies' state looked at: the engine lock every [`CHECK_EVERY`], the dirt every
    /// [`DIRT_EVERY`], the tank every [`FUEL_EVERY`], the plate every [`PLATE_EVERY`]. Copies not
    /// among `cars` are forgotten. What to tell the server, if anything.
    pub(super) fn step(
        &mut self,
        workshop: &mut impl Workshop,
        cars: &[Car],
        now: Instant,
    ) -> Vec<ToServer> {
        self.cars
            .retain(|id, _| cars.iter().any(|car| car.id == *id));
        for car in cars {
            let kept = self.cars.entry(car.id).or_default();
            if kept.guid != car.guid {
                *kept = Kept {
                    guid: car.guid,
                    ..Kept::default()
                };
            }
        }
        if due(&mut self.engine_checked, CHECK_EVERY, now) {
            let again = due(&mut self.fireproof_checked, FIREPROOF_AGAIN, now);
            for car in cars {
                self.engine(workshop, car);
                self.switches(workshop, car, again);
            }
        }
        let mut told = self.tanks(workshop, cars, now);
        if due(&mut self.dirt_checked, DIRT_EVERY, now) {
            for car in cars {
                if let Some(kept) = self.cars.get_mut(&car.id) {
                    told.extend(dirt(workshop, car, &mut kept.dirt, now));
                }
            }
        }
        if due(&mut self.plate_checked, PLATE_EVERY, now)
            && *self
                .plates
                .get_or_insert_with(|| workshop.plates_supported())
        {
            for car in cars {
                if let Some(kept) = self.cars.get_mut(&car.id) {
                    told.extend(plate(
                        workshop,
                        car,
                        &mut kept.plate,
                        &mut self.unbuilt,
                        now,
                    ));
                }
            }
        }
        told
    }

    /// The copies' tanks, every [`FUEL_EVERY`]. What to tell the server, if anything.
    fn tanks(&mut self, workshop: &mut impl Workshop, cars: &[Car], now: Instant) -> Vec<ToServer> {
        if !due(&mut self.fuel_checked, FUEL_EVERY, now) {
            return Vec::new();
        }
        cars.iter()
            .filter_map(|car| fuel(workshop, car, &mut self.cars.get_mut(&car.id)?.fuel, now))
            .collect()
    }

    /// The engine lock of one copy: put on when it becomes locked, watched while it is, and
    /// taken off when it is unlocked.
    fn engine(&mut self, workshop: &mut impl Workshop, car: &Car) {
        let Some(kept) = self.cars.get_mut(&car.id) else {
            return;
        };
        let locked = car.view.engine_locked;
        match (kept.locked, locked) {
            (Some(true), true) => {
                if workshop.engine_running(car.guid) {
                    workshop.lock_engine(car.guid);
                    self.starts_stopped += 1;
                    if self.starts_stopped.is_power_of_two() {
                        tracing::info!("engine lock: {} starts stopped", self.starts_stopped);
                    }
                }
            }
            (_, true) => workshop.lock_engine(car.guid),
            (Some(true), false) => workshop.unlock_engine(car.guid),
            (_, false) => {}
        }
        kept.locked = Some(locked);
    }

    /// One copy's switches (fireproof, held, invincible): put on when the views say so and, with
    /// `again`, while they do; taken off when they no longer do, if this game put them on.
    fn switches(&mut self, workshop: &mut impl Workshop, car: &Car, again: bool) {
        let Some(kept) = self.cars.get_mut(&car.id) else {
            return;
        };
        if let Some(on) = switched(&mut kept.fireproof, car.view.fireproof, again) {
            workshop.fireproof(car.guid, on);
        }
        if let Some(on) = switched(&mut kept.frozen, car.view.frozen, again) {
            workshop.freeze(car.guid, on);
        }
        let was = std::mem::replace(&mut kept.handling, car.view.handling);
        if was != kept.handling || (again && kept.handling != Handling::default()) {
            workshop.handle(car.guid, kept.handling);
        }
        if let Some(on) = switched(&mut kept.invincible, car.view.invincible, again) {
            workshop.invincible(car.guid, on, car.simulating);
        }
    }
}

/// One copy's dirt: put on, or read back and said (the module's rules). What to say, if anything.
fn dirt(
    workshop: &mut impl Workshop,
    car: &Car,
    kept: &mut Dirt,
    now: Instant,
) -> Option<ToServer> {
    let view = car.view.dirt;
    let changed = view != kept.seen;
    kept.seen = view;
    if !car.simulating {
        if let Some(view) = view
            && kept.applied != Some(view)
        {
            put_dirt(workshop, car.guid, kept, view, now);
        }
        return None;
    }
    let ours = kept.reported.is_some_and(|(said, _)| Some(said) == view);
    if changed
        && let Some(view) = view
        && !ours
        && kept.applied != Some(view)
    {
        put_dirt(workshop, car.guid, kept, view, now);
        return None;
    }
    if kept
        .put_at
        .is_some_and(|at| now.saturating_duration_since(at) < SETTLE)
    {
        return None;
    }
    let reading = workshop.dirt(car.guid)?.clamp(0.0, 1.0);
    let steps = dirt_steps(reading);
    let worth = match view {
        None => true,
        Some(view) => {
            steps.abs_diff(view) >= dirt_steps(DIRT_REPORT_STEP) || (steps == 0 && view != 0)
        }
    };
    let said = kept.reported.is_some_and(|(said, at)| {
        said == steps && now.saturating_duration_since(at) < REPORT_AGAIN
    });
    if !worth || said {
        return None;
    }
    kept.reported = Some((steps, now));
    kept.applied = Some(steps);
    Some(ToServer::Dirt {
        entity: car.id.get(),
        dirt: reading,
    })
}

/// Put dirt `steps` on the copy; clean also washes it, unless it was clean already.
fn put_dirt(workshop: &mut impl Workshop, guid: u128, kept: &mut Dirt, steps: u8, now: Instant) {
    if steps == 0 && kept.applied != Some(0) {
        workshop.wash(guid);
    }
    workshop.set_dirt(guid, dirt_level(steps));
    kept.applied = Some(steps);
    kept.put_at = Some(now);
}
