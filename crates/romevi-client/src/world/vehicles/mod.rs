// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared vehicles, this game's side (phase 2). The server decides (`romevi-server`
//! `driving.rs`); this game shows, asks and, for the vehicles it simulates, reports.
//!
//! - **Copies.** Every shared vehicle the server's views list gets a copy in this game, made with
//!   the game's own vehicle creation. A copy this game does not simulate follows the views'
//!   played-back body (`follow`): pushed by velocity, the driver's own plus what closes the gap,
//!   and left to its own wheels and suspension; put in place only when far off (`push`). It
//!   cannot be hurt here: it is invincible, and with the
//!   game hooks also a stand-in of the hooks' policy (`crate::combat::hits`), which withholds
//!   damage and fire on it except by the server's order. Its health and wreck are the simulating
//!   game's, from that game's reports: a copy the server has as a wreck is wrecked here (with the
//!   hooks). The copy of a vehicle this game simulates is left to the game's physics and damage,
//!   and its state is reported with each sync; an explosion of it is claimed
//!   (`crate::combat::blasts`). When the server raises a vehicle's generation (a hand-over, or a
//!   resource changed it), the simulating game takes the server's state up once.
//! - **Bringing a car in.** At the wheel of a car that is not shared (a car from traffic), the
//!   game proposes it (`vehicle.propose`); the server answers with the order `proposal`.
//!   Accepted, the car itself becomes the shared vehicle's copy here; refused, it stays this
//!   game's own and is not proposed again.
//! - **Seats.** Getting into a shared vehicle, or moving within it, is asked
//!   (`vehicle.seat`); the server answers with the order `seat`. Refused, the local player is
//!   stopped or taken out. The game's enter at a seat another player holds (the driver's, at a
//!   car another player drives) asks for a free passenger seat instead (`board`). Out of a vehicle the server still seats them in, the game says so
//!   (`vehicle.leave`). A resource's order `seatOrder` puts the player in a seat, or out.
//! - **Lost.** A copy gone from the game (the game removed it) is made again; when this game
//!   simulates it, or could not make it, the server is told once a generation (`entity.lost`) and
//!   hands it to another game (as for the peds' copies).
//! - **Parts.** Everything fitted on a vehicle, its paint and livery among it, is the same in every
//!   game: the simulating game says what is on its car, the others fit it (`vehicleParts`; `parts`).
//!   From an older server only what a resource gave comes (`vehicleLooks`), fitted when the car
//!   stands still and empty (`looks`).
//! - **Radios.** Each copy plays the station the server decided for it; at the wheel, the station
//!   the player tunes is said (`vehicle.radio`). See `radio`.
//! - **Emergency vehicles.** Traffic here gives way to the copy of a vehicle a resource made an
//!   emergency vehicle, through the game's own flag, kept on each new copy. See `emergency`.
//! - **State.** Each copy gets what the server keeps of its vehicle (protocol 29): a locked
//!   engine is held off in every game, and the dirt and the number plate are the same in every
//!   game; the game that simulates the car says how dirty it got and the plate the game made.
//!   A fireproof vehicle's copies have no engine fire and no petrol tank damage (protocol 36).
//!   See `state` and `state_plate`.
//! - **Alarms.** A car's alarm sounds on every copy while the server has it on (protocol 42); a
//!   game says when one went off on its copy, and the simulating game when it ran out. See
//!   `alarm`.
//! - **Broken parts.** Doors off, tyres burst and windows gone are the server's (protocol 34):
//!   broken or repaired on every copy, the simulated car too, where it is; the game that
//!   simulates the car says what broke. See `condition`.
//! - **Sirens.** A siren on in its driver's game shows its lights and sounds on every copy; one
//!   with its sound off is silent there too: with the developer switch `ROMEVI_COPY_SIRENS`,
//!   until it was seen in the game. See `siren`.
//! - **Natives.** A resource's native call naming a shared vehicle reaches this game's copy
//!   (`crate::world::registry::vehicle`), so `_SET_ENTITY_GHOSTED` and the like work on it.

mod alarm;
mod alarm_game;
mod board;
mod body;
mod condition;
mod condition_game;
mod condition_service;
mod controls;
mod copies;
mod craft;
mod doors_there;
mod emergency;
mod flight;
mod follow;
mod leave;
mod lights;
pub(crate) mod looks;
mod looks_game;
mod orders;
mod parts;
mod parts_game;
mod push;
mod radio;
mod seat;
mod shown;
mod simulated;
mod siren;
mod state;
mod state_fuel;
#[cfg(test)]
mod state_fuel_tests;
mod state_game;
mod state_plate;
pub(crate) mod tank;
mod tick;
mod track;
mod turn;
mod wake;
mod ways;
mod ways_game;

#[cfg(test)]
mod alarm_tests;
#[cfg(test)]
mod condition_service_tests;
#[cfg(test)]
mod condition_tests;
#[cfg(test)]
mod doors_there_tests;
#[cfg(test)]
mod emergency_tests;
#[cfg(test)]
mod flight_tests;
#[cfg(test)]
mod lights_tests;
#[cfg(test)]
mod looks_tests;
#[cfg(test)]
mod parts_tests;
#[cfg(test)]
mod push_tests;
#[cfg(test)]
mod shown_tests;
#[cfg(test)]
mod siren_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod wake_tests;
#[cfg(test)]
mod ways_tests;

pub(crate) use body::{parked, state};
pub(crate) use copies::{adopt, leave_to_script, telemetry_entity};
pub(crate) use leave::{holds, leave};
pub(crate) use orders::{clear, moved, orders, reports, requests};
pub(crate) use tick::tick;

/// The looks resources gave shared vehicles: their orders, kept for the frame, and fitted.
pub(crate) mod look {
    pub(crate) use super::looks_game::{clear, orders, tick};
}
