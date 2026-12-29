// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A car's lights, indicators, siren, horn and doors: read where it is driven, written to its
//! copies in the other games. What to write is decided in [`super::shown`].
//!
//! The light channels are read and set with the game's `_GET_LIGHTS_STATE` and `_SET_LIGHTS_STATE`
//! by the channel's hash; a channel set this way stays as set (the game's own steering does not
//! cancel an indicator). The hashes and door numbers are as read on this game build: needs
//! checking in game. The high beam channel lights the lamps; `SET_VEHICLE_FULLBEAM` also throws
//! their long beam on the road, so a copy's high beams are written with both.

use std::time::Instant;

use romevi_session::entity::{Body, EntityId, VehicleDetail, door, status};
use serde_json::{Value, json};

use crate::game::Game;
use crate::game::native;
use crate::platform::settings;

use super::shown::{Changes, HORN_SLICE_MS, Shown, describe};
use super::siren::{self, Step};
use super::track::Track;

/// The light channels' hashes (`_GET_LIGHTS_STATE`'s and `_SET_LIGHTS_STATE`'s second argument).
const LOW_BEAMS: u32 = 0xC6A2_C4F2;
const HIGH_BEAMS: u32 = 0xE3A0_BAC9;
const BRAKE_LIGHTS: u32 = 0x6D5B_C0DC;
const INDICATOR_LEFT: u32 = 0xE91D_4563;
const INDICATOR_RIGHT: u32 = 0xF9C8_D7FC;
/// Both indicators at once; the game keeps it apart from the two.
const HAZARD: u32 = 0x4549_7C0D;

/// `SET_VEHICLE_LIGHTS`' states: always on, always off.
const LIGHTS_ON: i32 = 2;
const LIGHTS_OFF: i32 = 1;
/// `_SET_LIGHTS_STATE`'s last two arguments: no delay. Also the delay, in milliseconds, of
/// `_SET_EMERGENCY_VEHICLE_SIREN_STATE`.
const NO_DELAY: i32 = 0;
/// `_SET_EMERGENCY_VEHICLE_SIREN_STATE`'s timing: at once (1 is after a random time, 2 after the
/// delay).
const AT_ONCE: i32 = 0;
/// A door open wider than this share of its swing counts as open.
const DOOR_OPEN_ABOVE: f32 = 0.1;

/// A copy moving faster than this, in metres a second, runs its engine whatever its driver's
/// game says (a pushed car with its engine off shows no exhaust and no revs).
const RUNNING_ABOVE: f32 = 1.0;

fn channel(game: &Game, vehicle: &Value, hash: u32) -> bool {
    game.bool(
        native!("_GET_LIGHTS_STATE"),
        &[vehicle.clone(), json!(hash)],
    )
}

fn set_channel(game: &Game, vehicle: &Value, hash: u32, on: bool) {
    game.run(
        native!("_SET_LIGHTS_STATE"),
        &[
            vehicle.clone(),
            json!(hash),
            json!(on),
            json!(NO_DELAY),
            json!(NO_DELAY),
        ],
    );
}

/// The [`status`] flags of a car's lamps: its lights, high beams, hazard and indicators.
const LAMPS: u16 = status::LIGHTS | status::HIGH_BEAMS | status::HAZARD;

/// What a driven car shows, as [`status`] flags: its [`lamps`], and its brake lights and horn,
/// which are its driver's (the siren, the engine and the doors are read with the rest of its
/// state, `super::body`). `driver` is who sits at its wheel.
pub(super) fn read(game: &Game, vehicle: &Value, driver: &Value) -> u16 {
    let mut flags = lamps(game, vehicle);
    if channel(game, vehicle, BRAKE_LIGHTS) {
        flags |= status::BRAKE_LIGHTS;
    }
    if game.bool(
        native!("_IS_PED_PRESSING_HORN"),
        std::slice::from_ref(driver),
    ) {
        flags |= status::HORN;
    }
    flags
}

/// What a car's lamps show, as [`LAMPS`] flags, with or without someone at its wheel.
pub(super) fn lamps(game: &Game, vehicle: &Value) -> u16 {
    let mut flags = 0;
    let high = channel(game, vehicle, HIGH_BEAMS);
    for (on, bit) in [
        (high || channel(game, vehicle, LOW_BEAMS), status::LIGHTS),
        (high, status::HIGH_BEAMS),
        (channel(game, vehicle, HAZARD), status::HAZARD),
        (
            channel(game, vehicle, INDICATOR_LEFT),
            status::INDICATOR_LEFT,
        ),
        (
            channel(game, vehicle, INDICATOR_RIGHT),
            status::INDICATOR_RIGHT,
        ),
    ] {
        if on {
            flags |= bit;
        }
    }
    flags
}

/// Whether the lamps of a car nobody sits at the wheel of are read: while its engine runs
/// (`engine_runs`; a driver who got out left them on), or while the server's flags (`known`)
/// still have one lit, until a read finds them off. A dark parked car costs no reads.
pub(super) fn empty_car_is_read(engine_runs: bool, known: u16) -> bool {
    engine_runs || known & LAMPS != 0
}

/// The doors a car shows here, as [`door`] bits: each of the doors it has (`there`,
/// [`super::doors_there`]) open wider than [`DOOR_OPEN_ABOVE`].
pub(super) fn doors(game: &Game, vehicle: &Value, there: u32) -> u32 {
    (0..door::COUNT)
        .filter(|n| there & 1 << n != 0)
        .filter(|n| {
            game.float(
                native!("GET_VEHICLE_DOOR_ANGLE_RATIO"),
                &[vehicle.clone(), json!(n)],
            )
            .is_some_and(|ratio| ratio > DOOR_OPEN_ABOVE)
        })
        .fold(0, |doors, n| doors | 1 << n)
}

/// The car this game drives changed what it shows: a line for the log, as its copies will.
pub(super) fn note_sent(shown: &mut Shown, id: EntityId, body: &Body, now: Instant) {
    if shown.update(body.flags, body.doors, now).line {
        tracing::info!(
            "vehicle {id} driven here shows: {}",
            describe(body.flags, body.doors)
        );
    }
}

/// Show on the copy `vehicle` of shared vehicle `id` what its driver's game shows (`wanted`):
/// what changed, everything again now and then, the horn while it is held. A copy whose engine
/// is locked (`detail`) never shows it running, and a door that is off, or that the copy does not
/// have (`there`, [`super::doors_there`]), is neither opened nor shut: it shows as shut, and is
/// opened when it is back.
pub(super) fn show(
    game: &Game,
    vehicle: &Value,
    (shown, track): (&mut Shown, &mut Track),
    (id, detail, there): (EntityId, &VehicleDetail, u32),
    wanted: &Body,
    now: Instant,
) {
    let mut flags = wanted.flags;
    let speed = wanted.velocity.iter().map(|v| v * v).sum::<f32>().sqrt();
    if speed > RUNNING_ABOVE && !detail.engine_locked {
        flags |= status::ENGINE;
    }
    let doors_there = there & !detail.condition.doors_off;
    let doors = wanted.doors & doors_there;
    let written = shown.flags;
    let mut changes = shown.update(flags, doors, now);
    changes.doors &= doors_there;
    write(game, vehicle, flags, &changes);
    shown.not_written(open_doors(game, vehicle, doors, changes.doors));
    show_siren(game, vehicle, written, flags, &changes);
    if changes.braked {
        track.braked();
    }
    if changes.line {
        tracing::info!("vehicle copy {id} shows: {}", describe(flags, doors));
    }
}

/// Show a copy's siren: with the steps for a car nobody of this game drives
/// ([`settings::copy_sirens`]), else with the game's plain switch.
fn show_siren(game: &Game, vehicle: &Value, written: Option<u16>, flags: u16, changes: &Changes) {
    if !settings::copy_sirens() {
        if changes.flags & status::SIREN != 0 {
            switch_siren(game, vehicle.clone(), flags & status::SIREN != 0);
        }
        return;
    }
    let on_here = || {
        game.bool(
            native!("IS_VEHICLE_SIREN_ON"),
            std::slice::from_ref(vehicle),
        )
    };
    run_siren(game, vehicle, &siren::steps(written, flags, on_here));
}

/// Stop a copy's horn and give back its siren's overrides ([`siren::taken_back`]): it is
/// wrecked, this game drives it now, or this game keeps it.
pub(super) fn silence(game: &Game, vehicle: &Value, shown: &mut Shown) {
    if shown.flags.is_some_and(|flags| flags & status::HORN != 0) {
        game.run(native!("_STOP_VEHICLE_HORN"), std::slice::from_ref(vehicle));
    }
    if settings::copy_sirens() {
        run_siren(game, vehicle, &siren::taken_back(shown.flags));
    }
    *shown = Shown::default();
}

/// Tell the game each of a copy's siren `steps`, in order.
fn run_siren(game: &Game, vehicle: &Value, steps: &[Step]) {
    for step in steps {
        let vehicle = vehicle.clone();
        match *step {
            Step::Muted(muted) => {
                game.run(
                    native!("SET_VEHICLE_HAS_MUTED_SIRENS"),
                    &[vehicle, json!(muted)],
                );
            }
            Step::WithoutDriver(on) => {
                game.run(native!("SET_SIREN_WITH_NO_DRIVER"), &[vehicle, json!(on)]);
            }
            Step::PastDriverCheck(on) => {
                game.run(
                    native!("SET_SIREN_BYPASS_MP_DRIVER_CHECK"),
                    &[vehicle, json!(on)],
                );
            }
            Step::Switch(on) => switch_siren(game, vehicle, on),
            Step::Pattern(pattern) => {
                game.run(
                    native!("_SET_EMERGENCY_VEHICLE_SIREN_STATE"),
                    &[vehicle, json!(pattern), json!(AT_ONCE), json!(NO_DELAY)],
                );
            }
        }
    }
}

/// Switch a car's siren on or off ([`Step::Switch`]): here and where a fitted part turned it off
/// (`super::looks_game`).
pub(super) fn switch_siren(game: &Game, vehicle: Value, on: bool) {
    if settings::copy_sirens() {
        game.run(
            native!("_SET_VEHICLE_SPECIAL_LIGHTS"),
            &[vehicle, json!(on)],
        );
    } else {
        game.run(native!("SET_VEHICLE_SIREN"), &[vehicle, json!(on)]);
    }
}

fn write(game: &Game, vehicle: &Value, flags: u16, changes: &Changes) {
    let on = |bit: u16| flags & bit != 0;
    let changed = |bits: u16| changes.flags & bits != 0;
    if changed(status::ENGINE) {
        let running = on(status::ENGINE);
        game.run(
            native!("SET_VEHICLE_ENGINE_ON"),
            &[
                vehicle.clone(),
                json!(running),
                json!(true),
                json!(!running),
            ],
        );
    }
    if changed(status::LIGHTS) {
        let state = if on(status::LIGHTS) {
            LIGHTS_ON
        } else {
            LIGHTS_OFF
        };
        game.run(
            native!("SET_VEHICLE_LIGHTS"),
            &[vehicle.clone(), json!(state)],
        );
    }
    if let Some(high) = high_beams_to_write(flags, changes) {
        write_high_beams(game, vehicle, high);
    }
    if changed(status::BRAKE_LIGHTS) {
        set_channel(game, vehicle, BRAKE_LIGHTS, on(status::BRAKE_LIGHTS));
    }
    if changed(status::HAZARD) {
        let hazard = flags & status::HAZARD == status::HAZARD;
        // The three are apart: the others go off before one comes on.
        set_channel(game, vehicle, HAZARD, hazard);
        set_channel(
            game,
            vehicle,
            INDICATOR_LEFT,
            !hazard && on(status::INDICATOR_LEFT),
        );
        set_channel(
            game,
            vehicle,
            INDICATOR_RIGHT,
            !hazard && on(status::INDICATOR_RIGHT),
        );
    }
    sound(game, vehicle, changes);
}

/// Whether to write a copy's high beams, and as on or off: when they changed, and again with
/// the flags the game puts back now and then ([`Changes::flags`]).
pub(super) fn high_beams_to_write(flags: u16, changes: &Changes) -> Option<bool> {
    (changes.flags & status::HIGH_BEAMS != 0).then_some(flags & status::HIGH_BEAMS != 0)
}

/// Turn a copy's high beams on or off: the lamps (the channel) and their long beam on the road.
fn write_high_beams(game: &Game, vehicle: &Value, on: bool) {
    set_channel(game, vehicle, HIGH_BEAMS, on);
    game.run(
        native!("SET_VEHICLE_FULLBEAM"),
        &[vehicle.clone(), json!(on)],
    );
}

fn sound(game: &Game, vehicle: &Value, changes: &Changes) {
    if changes.horn {
        game.run(
            native!("_PLAY_VEHICLE_HORN_FOR_DURATION"),
            &[vehicle.clone(), json!(HORN_SLICE_MS)],
        );
    } else if changes.silence {
        game.run(native!("_STOP_VEHICLE_HORN"), std::slice::from_ref(vehicle));
    }
}

/// Open or shut each door among `changed` as `doors` has it; the doors the game did not take (a
/// door native is refused while the car's model is still loading).
pub(super) fn open_doors(game: &Game, vehicle: &Value, doors: u32, changed: u32) -> u32 {
    let mut not_written = 0;
    for n in (0..door::COUNT).filter(|n| changed & 1 << n != 0) {
        let written = if doors & 1 << n != 0 {
            game.run(
                native!("SET_VEHICLE_DOOR_OPEN"),
                &[vehicle.clone(), json!(n), json!(false), json!(false)],
            )
        } else {
            game.run(
                native!("SET_VEHICLE_DOOR_SHUT"),
                &[vehicle.clone(), json!(n), json!(false)],
            )
        };
        if !written {
            not_written |= 1 << n;
        }
    }
    not_written
}
