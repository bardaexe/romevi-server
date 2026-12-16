// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The local player's positions, actions and shots, recorded once a frame for telemetry.

use romevi_session::action;

use crate::platform::session::{Session, Status};
use crate::platform::telemetry::{Entity, RECORDER, Record, Recorder, act, actions, allowed, push};
use crate::{game::local::Reading, world::vehicles};

/// Positions a second.
const POSITION_EVERY_MS: u64 = 100;

/// Once a frame: positions, actions and shots of the local player.
pub(crate) fn frame(session: &Session, reading: Option<&Reading>) {
    let Ok(mut recorder) = RECORDER.lock() else {
        return;
    };
    if !allowed() || !matches!(session.status(), Status::Online { .. }) {
        return;
    }
    let (Some(since), Some(reading)) = (recorder.since, reading) else {
        return;
    };
    let now = since.elapsed().as_millis() as u64;
    position(&mut recorder, reading, now);
    for record in actions(recorder.flags, reading.flags, reading.weapon) {
        push(&mut recorder, record);
    }
    if recorder.weapon != reading.weapon {
        push(
            &mut recorder,
            Record::Action {
                action: act::WEAPON_SWITCH,
                weapon: reading.weapon,
                entity: Entity::None,
                arg: 0,
            },
        );
    }
    ride(&mut recorder, reading);
    // A shot each frame the game says the player is shooting, along the camera: the game
    // aims from there.
    if reading.flags & action::SHOOTING != 0
        && let Some((origin, direction)) = reading.camera
    {
        push(
            &mut recorder,
            Record::Shot {
                weapon: reading.weapon,
                origin,
                direction,
            },
        );
    }
    recorder.flags = reading.flags;
    recorder.weapon = reading.weapon;
    recorder.vehicle = reading.vehicle.clone();
    recorder.seat = reading.ride.map_or(0, |ride| ride.seat);
}

/// A position every [`POSITION_EVERY_MS`].
fn position(recorder: &mut Recorder, reading: &Reading, now: u64) {
    if recorder
        .last_position
        .is_none_or(|at| now.saturating_sub(at) >= POSITION_EVERY_MS)
    {
        recorder.last_position = Some(now);
        push(
            recorder,
            Record::Position {
                at: reading.position,
                heading: reading.heading,
            },
        );
    }
}

/// Getting in, out, or to another seat (out of one, into the other); a shared vehicle by the
/// server's id.
fn ride(recorder: &mut Recorder, reading: &Reading) {
    let seat = reading.ride.map_or(0, |ride| ride.seat);
    if recorder.vehicle != reading.vehicle || (reading.vehicle.is_some() && recorder.seat != seat) {
        if let Some(vehicle) = &recorder.vehicle {
            let (seat, entity) = (recorder.seat, vehicles::telemetry_entity(vehicle));
            push(
                recorder,
                Record::Action {
                    action: act::EXIT_VEHICLE,
                    weapon: reading.weapon,
                    entity,
                    arg: i32::from(seat),
                },
            );
        }
        if let Some(vehicle) = &reading.vehicle {
            push(
                recorder,
                Record::Action {
                    action: act::ENTER_VEHICLE,
                    weapon: reading.weapon,
                    entity: vehicles::telemetry_entity(vehicle),
                    arg: i32::from(reading.ride.map_or(0, |ride| ride.seat)),
                },
            );
        }
    }
}
