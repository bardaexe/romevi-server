// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player as a spectator (`Order::Spectate`, protocol 27): a resource on the server makes
//! them watch a place, another player or a shared entity. Each order is the whole answer.
//!
//! While spectating, each frame:
//! - **the body** is parked where it is: hidden, frozen and invincible ([`park`]); the server
//!   takes it out of its vehicle first and leaves it out of what the others are shown;
//! - **the camera** is a script camera of the game's own kind ([`CAMERA_KIND`]): at the order's
//!   place, looking at its `look` (level and north without one), or, once the followed player's
//!   stand-in or the entity's copy is in this game, attached behind and above it and pointed at
//!   it. Every camera call runs with the title's ready byte set (`romevi_game::camera`); a build
//!   where it is not known gets no camera, and the body is parked all the same;
//! - **the world loads around the camera** (`SET_FOCUS_POS_AND_VEL`): what the server sends of
//!   the world follows the feed too.
//!
//! Off, or out of the world, the camera goes, the focus is the player's again and the body is
//! given back. Not checked in the game yet: the follow offsets, and that the camera calls run
//! with the ready byte as the title's own start-up leaves it.

use std::sync::Mutex;

use romevi_session::order::Spectate;
use romevi_session::{Order, PlayerId, entity::EntityId};
use serde_json::{Value, json};

use crate::game::{Game, native};
use crate::world::registry;

/// The game's own kind of script camera, by name (its hash is what `CREATE_CAMERA` takes).
const CAMERA_KIND: &str = "DEFAULT_SCRIPTED_CAMERA";
/// What `CREATE_CAMERA` gives when it could not make one.
const NO_CAMERA: i64 = -1;
/// The camera's field of view, in degrees.
const FIELD_OF_VIEW: f32 = 50.0;
/// Where the camera sits on what it follows, in that one's own frame (metres: right, ahead,
/// up): behind and above it.
const FOLLOW_OFFSET: [f32; 3] = [0.0, -6.0, 2.5];
/// Where on what it follows the camera looks, in that one's frame: a little above its middle.
const FOLLOW_LOOK: [f32; 3] = [0.0, 0.0, 0.5];
/// The offsets above are in the followed one's own frame.
const RELATIVE: bool = true;
/// `GET_ENTITY_COORDS`' second argument, as the framework reads places.
const ALIVE_ONLY: bool = false;
/// `SET_CAM_ROT`'s rotation order (the one the title's script cameras use: x, then y, then z).
const ROTATION_ORDER: i64 = 2;
/// `DESTROY_CAM`'s second argument: the camera is not a script host's.
const NOT_SCRIPT_HOST: bool = false;

/// What the server said last; none until it says something.
static TOLD: Mutex<Option<Spectate>> = Mutex::new(None);
/// What this game did of it: the main thread's alone.
static HELD: Mutex<Held> = Mutex::new(Held::NONE);

/// The camera and the body as this game holds them for the spectator.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    /// The body is parked.
    parked: bool,
    /// The game's handle of the camera, once made.
    camera: Option<i64>,
    /// The camera is the one shown.
    shown: bool,
    /// What the camera is attached to now.
    following: Option<u128>,
    /// The place (and look) the camera was put at; none while it follows or before it is put.
    placed: Option<([f32; 3], Option<[f32; 3]>)>,
}

impl Held {
    const NONE: Held = Held {
        parked: false,
        camera: None,
        shown: false,
        following: None,
        placed: None,
    };
}

/// From the session thread: the last spectate order of a turn is kept.
pub(crate) fn orders(received: &[Order]) {
    let Some(last) = received.iter().rev().find_map(|order| match order {
        Order::Spectate(told) => Some(told.clone()),
        _ => None,
    }) else {
        return;
    };
    tracing::info!(
        "spectate: on {}, at {:?}, player {}, entity {}",
        last.on,
        last.at,
        last.player,
        last.entity
    );
    if let Ok(mut told) = TOLD.lock() {
        *told = Some(last);
    }
}

/// The session ended: the next frame gives the camera and the body back.
pub(crate) fn clear() {
    if let Ok(mut told) = TOLD.lock() {
        *told = None;
    }
}

/// Whether the spectator's camera or parked body is still held.
pub(crate) fn holds() -> bool {
    HELD.lock().is_ok_and(|held| *held != Held::NONE)
}

/// The order to carry out now: one that is on, while the player is in the world.
fn wanted(told: Option<Spectate>, in_world: bool) -> Option<Spectate> {
    told.filter(|told| told.on && in_world)
}

/// Once a frame: the spectator's body parked and camera placed, or both given back.
pub(crate) fn tick(game: &Game, in_world: bool) {
    let told = TOLD.lock().ok().and_then(|told| told.clone());
    let Ok(mut held) = HELD.lock() else {
        return;
    };
    match wanted(told, in_world) {
        Some(order) => {
            park(game, true);
            held.parked = true;
            show(game, &mut held, &order);
        }
        None if *held != Held::NONE => {
            release(game, &held);
            *held = Held::NONE;
        }
        None => {}
    }
}

/// The player's body hidden, frozen and out of harm (`parked`), or given back.
fn park(game: &Game, parked: bool) {
    let Some(ped) = game.ped() else {
        return;
    };
    game.run(
        native!("SET_ENTITY_VISIBLE"),
        &[ped.clone(), json!(!parked)],
    );
    game.run(
        native!("FREEZE_ENTITY_POSITION"),
        &[ped.clone(), json!(parked)],
    );
    game.run(native!("SET_ENTITY_INVINCIBLE"), &[ped, json!(parked)]);
}

/// Run camera calls with the title's ready byte set; none when this build's is not known.
fn camera_calls<T>(game: &Game, calls: impl FnOnce() -> T) -> Option<T> {
    // SAFETY: a `Game` exists only inside the framework's script scope on the main thread.
    unsafe { romevi_game::camera::with_ready(game.image(), calls) }
}

/// The camera made, shown and put where `order` says; the world loaded around it.
fn show(game: &Game, held: &mut Held, order: &Spectate) {
    let Some(camera) = made(game, held) else {
        return;
    };
    let target = followed(game, order);
    let at = match target {
        Some(entity) => {
            follow(game, held, camera, entity);
            game.vector(
                native!("GET_ENTITY_COORDS"),
                &[crate::game::entity(entity), json!(ALIVE_ONLY)],
            )
            .unwrap_or(order.at)
        }
        None => place(game, held, camera, order),
    };
    if !held.shown {
        camera_calls(game, || {
            game.run(
                native!("SET_CAM_FOV"),
                &[json!(camera), json!(FIELD_OF_VIEW)],
            );
            game.run(native!("SET_CAM_ACTIVE"), &[json!(camera), json!(true)]);
            render(game, true);
        });
        held.shown = true;
    }
    game.run(
        native!("SET_FOCUS_POS_AND_VEL"),
        &[vector(at), vector([0.0; 3])],
    );
}

/// The camera, made if it is not (again, if the game let it go).
fn made(game: &Game, held: &mut Held) -> Option<i64> {
    if let Some(camera) = held.camera
        && camera_calls(game, || {
            game.bool(native!("DOES_CAM_EXIST"), &[json!(camera)])
        }) == Some(true)
    {
        return Some(camera);
    }
    let kind = romevi_natives::joaat(CAMERA_KIND);
    let camera = camera_calls(game, || {
        game.int(native!("CREATE_CAMERA"), &[json!(kind), json!(true)])
    })
    .flatten()
    .filter(|camera| *camera != NO_CAMERA && *camera != 0);
    *held = Held {
        parked: held.parked,
        camera,
        ..Held::NONE
    };
    camera
}

/// What the order follows, as this game has it: the player's stand-in or the entity's copy.
fn followed(game: &Game, order: &Spectate) -> Option<u128> {
    let entity = if order.player != 0 {
        registry::stand_in(PlayerId::new(order.player))
    } else {
        EntityId::new(u64::from(order.entity)).and_then(registry::shared_local)
    };
    entity.filter(|entity| game.valid(*entity))
}

/// The camera attached behind `entity` and pointed at it, unless it already is.
fn follow(game: &Game, held: &mut Held, camera: i64, entity: u128) {
    if held.following == Some(entity) {
        return;
    }
    let body = crate::game::entity(entity);
    camera_calls(game, || {
        game.run(
            native!("ATTACH_CAM_TO_ENTITY"),
            &[
                json!(camera),
                body.clone(),
                vector(FOLLOW_OFFSET),
                json!(RELATIVE),
            ],
        );
        game.run(
            native!("POINT_CAM_AT_ENTITY"),
            &[json!(camera), body, vector(FOLLOW_LOOK), json!(RELATIVE)],
        );
    });
    held.following = Some(entity);
    held.placed = None;
}

/// The camera at the order's place, looking at its `look`; one that followed what is gone
/// stays where it was. Where the camera is.
fn place(game: &Game, held: &mut Held, camera: i64, order: &Spectate) -> [f32; 3] {
    if held.following.take().is_some() {
        let here = game
            .vector(native!("GET_FINAL_RENDERED_CAM_COORD"), &[])
            .unwrap_or(order.at);
        camera_calls(game, || {
            game.run(native!("DETACH_CAM"), &[json!(camera)]);
            game.run(
                native!("SET_CAM_COORD"),
                &[json!(camera), vector(here), json!(false)],
            );
        });
        held.placed = Some((here, None));
        return here;
    }
    let wanted = (order.at, order.look);
    if held.placed != Some(wanted) {
        camera_calls(game, || {
            game.run(native!("STOP_CAM_POINTING"), &[json!(camera)]);
            let coord = [json!(camera), vector(order.at), json!(false)];
            game.run(native!("SET_CAM_COORD"), &coord);
            match order.look {
                Some(look) => game.run(
                    native!("POINT_CAM_AT_COORD"),
                    &[json!(camera), vector(look)],
                ),
                None => game.run(
                    native!("SET_CAM_ROT"),
                    &[
                        json!(camera),
                        vector([0.0; 3]),
                        json!(ROTATION_ORDER),
                        json!(false),
                    ],
                ),
            };
        });
        held.placed = Some(wanted);
    }
    held.placed.map_or(order.at, |(at, _)| at)
}

/// The game's own camera shown again, the script camera gone, the focus and the body given
/// back.
fn release(game: &Game, held: &Held) {
    if let Some(camera) = held.camera {
        camera_calls(game, || {
            if held.shown {
                render(game, false);
            }
            game.run(
                native!("DESTROY_CAM"),
                &[json!(camera), json!(NOT_SCRIPT_HOST)],
            );
        });
    }
    game.run(native!("CLEAR_FOCUS"), &[]);
    if held.parked {
        park(game, false);
    }
}

/// Script cameras shown (`on`) or the game's own again, at once.
fn render(game: &Game, on: bool) {
    // render, ease, ease time (ms), and the three settings the title's own calls pass.
    let args = [
        json!(on),
        json!(false),
        json!(0),
        json!(true),
        json!(false),
        json!(0),
    ];
    game.run(native!("RENDER_SCRIPT_CAMS"), &args);
}

fn vector(at: [f32; 3]) -> Value {
    json!({"x": at[0], "y": at[1], "z": at[2]})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_order_of_a_turn_counts_and_only_an_on_one_in_the_world_is_carried_out() {
        clear();
        let on = Spectate {
            on: true,
            at: [1.0, 2.0, 3.0],
            player: 4,
            ..Spectate::default()
        };
        orders(&[
            Order::Spectate(Spectate::default()),
            Order::Spectate(on.clone()),
        ]);
        let told = TOLD.lock().unwrap().clone();
        assert_eq!(told, Some(on.clone()));
        assert_eq!(wanted(told.clone(), true), Some(on));
        assert_eq!(wanted(told, false), None);
        assert_eq!(wanted(Some(Spectate::default()), true), None);
        clear();
        assert_eq!(TOLD.lock().unwrap().clone(), None);
    }
}
