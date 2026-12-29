// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared vehicles, the server's side (phase 2): what the games ask (proposals, seats) is decided
//! here, what the registry did on its own is told, and resources act on vehicles through the
//! `World` methods of `world/rules/vehicles/` (`resources/entities.rs` makes them Lua).
//!
//! A game asks on its connection (`PUSH`): `vehicle.propose`, `vehicle.seat`, `vehicle.leave`.
//! A proposal or a seat is checked, then put to the resources (`romevi:vehicleProposed`,
//! `romevi:enteringVehicle`, which a handler refuses with `CancelEvent()`), then checked again
//! and settled. Answers and orders go to games as events on their push streams:
//!
//! - The order `proposal` `{reference, entity, code}`: the vehicle is shared as `entity` (0 and a
//!   [`Refusal`] code when it is not), with the proposing player at the wheel.
//! - The order `seat` `{entity, seat, granted, code}`: the answer to a seat asked for.
//! - The order `seatOrder` `{entity, seat}`: a resource puts the player in that seat; `seat` null
//!   takes them out.
//!
//! Everything else a game learns of entities (that they exist, where they are, who simulates
//! them, who sits where, that they are gone) is in its views, which repeat a change until the
//! game confirmed a view that has it.
//!
//! Resources hear, with `source` the player concerned (0 when none):
//! `romevi:entityCreated` `{entity, kind, model, creator}`, `romevi:entityRemoved`
//! `{entity, reason}`, `romevi:enteredVehicle` `{vehicle, seat, from}`, `romevi:leftVehicle`
//! `{vehicle, seat}`, `romevi:entitySimulatorChanged` `{entity, simulator, previous,
//! generation}`, `romevi:vehicleDestroyed` `{vehicle}`, `romevi:vehiclePlateChanged`
//! `{vehicle, plate, previous}` (`previous` null the first time) and
//! `romevi:vehicleConditionChanged` `{vehicle, condition, previous}` (each `{doorsOff,
//! tyresBurst, windowsGone}`, lists of part numbers) and `romevi:vehicleAlarmChanged` `{vehicle,
//! on, reason}` (`reason` `game`, `resource`, `timeout` or `destroyed`; `source` the player whose
//! game said it, protocol 42), and `romevi:vehicleFilledUp` `{vehicle, fillUp: {from, to, cost}}`
//! (its source the player who filled it up), and `romevi:vehiclePartsChanged` `{vehicle, added,
//! removed}` (parts by hash, changed in the game of the player who is its source, not by a resource).
//!
//! Here: what a game asks that the resources are asked about first ([`Pending`]), the events
//! named above (`events`), and where the gas stations are (`stations`); the `World` methods
//! are `world::rules::vehicles`, and what the registry did
//! is told by `world::rules::told`.
pub(crate) mod alarms;
mod events;
pub(crate) mod looks;
pub(crate) mod parts;
mod pending;
pub(crate) mod stations;

pub(crate) use events::{entered, event, leave_order, model_value, seat_order};
pub(crate) use pending::Pending;

pub(crate) const VEHICLE_PROPOSED: &str = "romevi:vehicleProposed";
pub(crate) const ENTERING: &str = "romevi:enteringVehicle";
pub(crate) const ENTERED: &str = "romevi:enteredVehicle";
pub(crate) const LEFT: &str = "romevi:leftVehicle";
pub(crate) const CREATED: &str = "romevi:entityCreated";
pub(crate) const REMOVED: &str = "romevi:entityRemoved";
pub(crate) const SIMULATOR: &str = "romevi:entitySimulatorChanged";
pub(crate) const DESTROYED: &str = "romevi:vehicleDestroyed";
pub(crate) const PLATE_CHANGED: &str = "romevi:vehiclePlateChanged";
pub(crate) const PARTS_CHANGED: &str = "romevi:vehiclePartsChanged";
pub(crate) const FILLED_UP: &str = "romevi:vehicleFilledUp";
pub(crate) const CONDITION_CHANGED: &str = "romevi:vehicleConditionChanged";
pub(crate) const ALARM_CHANGED: &str = "romevi:vehicleAlarmChanged";
