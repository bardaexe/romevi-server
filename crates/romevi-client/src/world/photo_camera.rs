// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The camera of a photo from a place (`romevi_session::photo::Camera`), on the frame: made, put
//! where it is asked, looking where it is asked, and shown, as the spectator's is
//! (`crate::world::spectate`), with every camera call run with the title's ready byte set
//! (`romevi_game::camera`). When none is asked for any more, it goes and the game's own camera
//! shows again. What it found is said back ([`Said`]); the frame carries it to the pages' hold.
//!
//! The world is not loaded around the camera: the server keeps it near the player. Needs an
//! in-game check: that the photo shows the camera's view, and that the game's own camera comes
//! back where it was.

use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

use crate::game::{Game, native};

/// The game's own kind of script camera, by name (its hash is what `CREATE_CAMERA` takes).
const CAMERA_KIND: &str = "DEFAULT_SCRIPTED_CAMERA";
/// What `CREATE_CAMERA` gives when it could not make one.
const NO_CAMERA: i64 = -1;
/// `DESTROY_CAM`'s second argument: the camera is not a script host's.
const NOT_SCRIPT_HOST: bool = false;
/// Why there is no camera: this build's ready byte is not known.
const NO_SCRIPT_CAMERA: &str = "this game has no script camera it can show";
/// Why there is no camera: the game would not make one.
const NOT_MADE: &str = "the game could not make the photo's camera";

/// Where the camera goes: its place, the place it looks at, and its field of view in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shot {
    pub from: [f32; 3],
    pub look_at: [f32; 3],
    pub field_of_view: f32,
}

/// What this frame found of the camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Said {
    /// The camera asked for shows.
    Shown,
    /// It could not be shown, and why.
    Missing(&'static str),
    /// None of a photo's shows.
    Gone,
}

/// The game's handle of the camera shown: the main thread's alone.
static HELD: Mutex<Option<i64>> = Mutex::new(None);

/// Whether a photo's camera shows.
pub(crate) fn holds() -> bool {
    HELD.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some()
}

/// Once a frame: the camera of `wanted` shown, or, for none, the game's own camera again; when
/// `another` camera of the framework's has the picture (a spectator's, one held above the map), that
/// one is left showing.
pub(crate) fn tick(game: &Game, wanted: Option<Shot>, another: bool) -> Said {
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    match (wanted, *held) {
        (Some(_), Some(_)) => Said::Shown,
        (Some(shot), None) => match shown(game, shot) {
            Ok(camera) => {
                *held = Some(camera);
                Said::Shown
            }
            Err(why) => Said::Missing(why),
        },
        (None, Some(camera)) => {
            release(game, camera, another);
            *held = None;
            Said::Gone
        }
        (None, None) => Said::Gone,
    }
}

/// A switch to another server: the camera goes.
pub(crate) fn leave(game: &Game) {
    tick(game, None, false);
}

/// Run camera calls with the title's ready byte set; none when this build's is not known.
fn camera_calls<T>(game: &Game, calls: impl FnOnce() -> T) -> Option<T> {
    // SAFETY: a `Game` exists only inside the framework's script scope on the main thread.
    unsafe { romevi_game::camera::with_ready(game.image(), calls) }
}

/// A camera made at `shot`'s place, looking at its point, and shown at once.
fn shown(game: &Game, shot: Shot) -> Result<i64, &'static str> {
    let kind = romevi_natives::joaat(CAMERA_KIND);
    let made = camera_calls(game, || {
        game.int(native!("CREATE_CAMERA"), &[json!(kind), json!(true)])
    })
    .ok_or(NO_SCRIPT_CAMERA)?;
    let camera = made
        .filter(|camera| *camera != NO_CAMERA && *camera != 0)
        .ok_or(NOT_MADE)?;
    camera_calls(game, || {
        let coord = [json!(camera), vector(shot.from), json!(false)];
        game.run(native!("SET_CAM_COORD"), &coord);
        game.run(
            native!("POINT_CAM_AT_COORD"),
            &[json!(camera), vector(shot.look_at)],
        );
        game.run(
            native!("SET_CAM_FOV"),
            &[json!(camera), json!(shot.field_of_view)],
        );
        game.run(native!("SET_CAM_ACTIVE"), &[json!(camera), json!(true)]);
        render(game, true);
    });
    Ok(camera)
}

/// The game's own camera shown again (unless `another` of ours shows) and `camera` gone.
fn release(game: &Game, camera: i64, another: bool) {
    camera_calls(game, || {
        if !another {
            render(game, false);
        }
        game.run(
            native!("DESTROY_CAM"),
            &[json!(camera), json!(NOT_SCRIPT_HOST)],
        );
    });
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
