// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A copy of a vehicle another game simulates, moved after the views each frame: on wheels or on
//! water pushed by velocity ([`super::push`]) and left to its own wheels or the water, in the air
//! flown on three axes ([`super::flight`]); or, with `ROMEVI_VEHICLE_PLACEMENT=1`, put in place
//! each frame as before, for comparing the two.

use std::time::Instant;

use romevi_session::entity::{Body, Shared, status};
use serde_json::{Value, json};

use crate::game::native;
use crate::game::{Game, angles, motion};
use crate::platform::settings;

use super::body::place;
use super::controls;
use super::copies::{Copy, Following};
use super::craft::Craft;
use super::flight::{self, AirStep};
use super::push::{self, Seen, Snap, Step};
use super::track::{Mode, Summary};
use super::wake::Waking;

/// How far from the camera a boat copy stays unanchored, in metres: always.
const UNANCHORED_WITHIN: f32 = 9999.0;

/// How far a copy held in place may be from where the server has it, in metres.
const HELD_OFF: f32 = 0.1;

/// What the flight recorder says a copy was told: put in place, pushed by velocity, flown.
const TOLD_PUT: &str = "put";
const TOLD_PUSHED: &str = "push";
const TOLD_FLOWN: &str = "fly";

/// What a copy is told this frame, by how it moves.
enum Plan {
    Placed,
    Ground(Step),
    Air(AirStep),
}

/// Move the copy `vehicle` of `shared` after the views' body this frame.
pub(super) fn follow(game: &Game, vehicle: &Value, copy: &mut Copy, shared: &Shared, now: Instant) {
    if fastened_or_held(game, vehicle, copy, shared) {
        return;
    }
    let wanted = &shared.body;
    let seen = read(game, vehicle);
    let craft = craft(game, copy);
    let following = &mut copy.following;
    let frame = following.track.frame_seconds(now);
    let (mode, plan) = match seen {
        Some(seen) if !settings::vehicle_placement() => match craft {
            Craft::Air => (Mode::Air, Plan::Air(flight::fly(&seen, wanted, frame))),
            Craft::Boat => (Mode::Boat, Plan::Ground(push::ground(&seen, wanted))),
            Craft::Wheels => (Mode::Ground, Plan::Ground(push::ground(&seen, wanted))),
        },
        _ => (Mode::Placed, Plan::Placed),
    };
    let plan = beside(plan, following, seen, wanted, now);
    let off = seen.map_or(f32::NAN, |seen| {
        motion::distance(seen.position, wanted.position)
    });
    let (told, snapped) = recorded(&plan);
    flight::observe(game, vehicle, shared, told, snapped);
    let (summary, changed) = following.track.note(mode, off, now);
    if changed {
        tracing::info!("vehicle copy {}: {}", shared.id, mode.word());
    }
    let snapped = match plan {
        Plan::Placed => {
            place(game, vehicle, wanted);
            None
        }
        Plan::Ground(step) => ground(game, vehicle, wanted, step),
        Plan::Air(step) => air(game, vehicle, wanted, step),
    };
    if mode == Mode::Ground
        && snapped.is_none()
        && let Some(seen) = seen
    {
        wake(game, vehicle, &mut following.waking, &seen, wanted, now);
    }
    if mode != Mode::Placed {
        keep_craft(game, vehicle, following, craft, wanted, now);
    }
    if mode == Mode::Ground {
        let written = controls::write(game, vehicle, &wanted.inputs, following.controls);
        if written != following.controls {
            tracing::info!(
                "vehicle copy {}: driver's controls {}",
                shared.id,
                written.word()
            );
            following.controls = written;
        }
    }
    if let Some(why) = snapped
        && following.track.snapped(now)
    {
        tracing::info!(
            "vehicle copy {} put in place: {}, {off:.1} m off at {:.1} m/s",
            shared.id,
            why.word(),
            speed(wanted)
        );
    }
    if let Some(summary) = summary {
        log_summary(shared, &summary, wanted);
    }
}

/// `plan`, or put in place: a copy on its wheels beside where its car stands, which the push brings no
/// nearer (`super::wake`).
fn beside(
    plan: Plan,
    following: &mut Following,
    seen: Option<Seen>,
    wanted: &Body,
    now: Instant,
) -> Plan {
    let pushed = matches!(plan, Plan::Ground(Step::Push { .. }));
    let wheels = following.craft == Some(Craft::Wheels);
    match seen {
        Some(seen) if pushed && wheels && following.waking.beside(&seen, wanted, now) => {
            Plan::Ground(Step::Snap(Snap::Asleep))
        }
        _ => plan,
    }
}

/// Whether the copy does not follow the views by speed. Fastened here, what it is attached to
/// moves it. Held in place (`vehicle:SetFrozen`, or while it
/// waits for a game to simulate it), no speed moves it: it is put where the server
/// has it when it is off by more than [`HELD_OFF`] or the server placed it anew.
fn fastened_or_held(game: &Game, vehicle: &Value, copy: &Copy, shared: &Shared) -> bool {
    if crate::world::registry::entity_fastened(shared.id) {
        return true;
    }
    if !shared.detail.vehicle_detail().frozen && !shared.waits() {
        return false;
    }
    let (wanted, placed) = (&shared.body, copy.generation != shared.generation);
    let off = read(game, vehicle)
        .is_none_or(|seen| motion::distance(seen.position, wanted.position) > HELD_OFF);
    if off || placed {
        snap(game, vehicle, wanted);
    }
    true
}

/// What the flight recorder notes of `plan`: what the copy is told, in a word, and whether it is
/// put in place by force (none when it is put in place each frame).
fn recorded(plan: &Plan) -> (&'static str, Option<bool>) {
    match plan {
        Plan::Placed => (TOLD_PUT, None),
        Plan::Ground(Step::Snap(_)) => (TOLD_PUT, Some(true)),
        Plan::Air(step) if step.snap.is_some() => (TOLD_PUT, Some(true)),
        Plan::Ground(_) => (TOLD_PUSHED, Some(false)),
        Plan::Air(_) => (TOLD_FLOWN, Some(false)),
    }
}

fn ground(game: &Game, vehicle: &Value, wanted: &Body, step: Step) -> Option<Snap> {
    match step {
        Step::Rest => None,
        Step::Push { velocity, turn } => {
            if turn {
                turn_to(game, vehicle, wanted.rotation);
            }
            set_velocity(game, vehicle, velocity);
            None
        }
        Step::Snap(why) => {
            snap(game, vehicle, wanted);
            Some(why)
        }
    }
}

/// A copy on wheels asleep while its driver sets off: woken with a speed along its nose. The
/// game leaves a sleeping car where it is whatever velocity it is given; a forward speed wakes it.
/// What the native's second flag does is not known: false, as needs checking in the game.
fn wake(
    game: &Game,
    vehicle: &Value,
    waking: &mut Waking,
    seen: &Seen,
    wanted: &Body,
    now: Instant,
) {
    if let Some(along) = waking.step(seen, wanted, now) {
        game.run(
            native!("SET_VEHICLE_FORWARD_SPEED"),
            &[vehicle.clone(), json!(along), json!(false)],
        );
    }
}

fn air(game: &Game, vehicle: &Value, wanted: &Body, step: AirStep) -> Option<Snap> {
    if let Some(why) = step.snap {
        snap(game, vehicle, wanted);
        return Some(why);
    }
    if step.turn {
        turn_to(game, vehicle, wanted.rotation);
    }
    if let Some(spin) = step.spin {
        game.run(
            native!("SET_ENTITY_ANGULAR_VELOCITY"),
            &[vehicle.clone(), motion::vector(spin)],
        );
    }
    if let Some(velocity) = step.velocity {
        set_velocity(game, vehicle, velocity);
    }
    None
}

/// What kind of craft the copy is, asked of the game once per copy.
fn craft(game: &Game, copy: &mut Copy) -> Craft {
    if let Some(craft) = copy.following.craft {
        return craft;
    }
    let model = [json!(copy.model as i64)];
    let craft = Craft::of(
        game.bool(native!("IS_THIS_MODEL_A_HELI"), &model),
        game.bool(native!("IS_THIS_MODEL_A_PLANE"), &model),
        game.bool(native!("IS_THIS_MODEL_A_BOAT"), &model),
        game.bool(native!("_IS_THIS_MODEL_A_JETSKI"), &model),
    );
    copy.following.craft = Some(craft);
    craft
}

/// A boat anchored at rest and let go while it moves; an aircraft's blades kept at speed.
fn keep_craft(
    game: &Game,
    vehicle: &Value,
    following: &mut Following,
    craft: Craft,
    wanted: &Body,
    now: Instant,
) {
    match craft {
        Craft::Boat => {
            let first = following.kept.first_anchor();
            if let Some(anchored) = following.kept.anchor(speed(wanted) < push::AT_REST, now) {
                game.run(
                    native!("SET_BOAT_ANCHOR"),
                    &[vehicle.clone(), json!(anchored)],
                );
                if first {
                    game.run(
                        native!("SET_BOAT_LOW_LOD_ANCHOR_DISTANCE"),
                        &[vehicle.clone(), json!(UNANCHORED_WITHIN)],
                    );
                }
            }
        }
        Craft::Air => {
            if following
                .kept
                .blades(wanted.flags & status::ENGINE != 0, now)
            {
                game.run(
                    native!("SET_HELI_BLADES_FULL_SPEED"),
                    std::slice::from_ref(vehicle),
                );
            }
        }
        Craft::Wheels => {}
    }
}

fn speed(body: &Body) -> f32 {
    body.velocity.iter().map(|v| v * v).sum::<f32>().sqrt()
}

fn log_summary(shared: &Shared, summary: &Summary, wanted: &Body) {
    tracing::info!(
        "vehicle copy {}: {} over {} frames, off {:.2} m on average and {:.2} m at most, put in \
         place {} times, brake lights on {} times, now {:.1} m/s, steering {:.2}, throttle {:.2}, \
         brake {:.2}, handbrake {}",
        shared.id,
        summary.mode.word(),
        summary.frames,
        summary.off_mean,
        summary.off_most,
        summary.snaps,
        summary.brakes,
        speed(wanted),
        wanted.inputs.steering,
        wanted.inputs.throttle,
        wanted.inputs.brake,
        if wanted.inputs.handbrake { "on" } else { "off" }
    );
}

/// The copy as the game has it; none when the game does not answer.
pub(super) fn read(game: &Game, vehicle: &Value) -> Option<Seen> {
    let position = game.vector(
        native!("GET_ENTITY_COORDS"),
        &[vehicle.clone(), json!(true)],
    )?;
    let rotation = angles::rotation(game, vehicle)?;
    let velocity = game.vector(
        native!("GET_ENTITY_SPEED_VECTOR"),
        &[vehicle.clone(), json!(false)],
    )?;
    Some(Seen {
        position,
        rotation,
        velocity,
    })
}

/// Turn the copy to `rotation` (degrees). Before the velocity: a rotation written
/// can stop it for the frame.
pub(super) fn turn_to(game: &Game, vehicle: &Value, rotation: [f32; 3]) {
    angles::turn(game, vehicle, rotation);
}

pub(super) fn set_velocity(game: &Game, vehicle: &Value, velocity: [f32; 3]) {
    game.run(
        native!("SET_ENTITY_VELOCITY"),
        &[vehicle.clone(), motion::vector(velocity)],
    );
}

/// Put the copy where the body has it, turned and moving as the body.
pub(super) fn snap(game: &Game, vehicle: &Value, wanted: &Body) {
    motion::put(
        game,
        vehicle,
        wanted.position,
        wanted.heading().to_radians(),
    );
    turn_to(game, vehicle, wanted.rotation);
    set_velocity(game, vehicle, wanted.velocity);
}
