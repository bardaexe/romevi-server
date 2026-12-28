// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The camera a resource holds over the sky, in the game: a script camera of the game's own kind, made
//! when it is first shown, put anew each frame, and gone once the player's own camera has the picture.
//! Every call that changes one runs with the title's ready byte set (`romevi_game::camera`).

use serde_json::{Value, json};

use crate::game::motion::vector;
use crate::game::{Game, native};

use super::flight::{View, apart};
use super::held::{EASE_MS, Stands};

/// The game's own kind of script camera, by name.
const CAMERA_KIND: &str = "DEFAULT_SCRIPTED_CAMERA";
/// What `CREATE_CAMERA` gives when it could not make one.
const NO_CAMERA: i64 = -1;
/// The order a camera's rotation is read and written in: x, then y, then z.
const ROTATION_ORDER: i64 = 2;
/// `DESTROY_CAM`'s second argument: the camera is not a script host's.
const NOT_SCRIPT_HOST: bool = false;
/// The player's own camera stands this near them, in metres; one farther away has not followed yet.
const OWN_CAMERA_NEAR: f32 = 30.0;

/// The camera as this game has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Lens {
    camera: Option<i64>,
    shown: bool,
}

/// Run camera calls with the title's ready byte set; none when this build's is not known.
fn camera_calls<T>(game: &Game, calls: impl FnOnce() -> T) -> Option<T> {
    // SAFETY: a `Game` exists only inside the framework's script scope on the main thread.
    unsafe { romevi_game::camera::with_ready(game.image(), calls) }
}

fn view(at: Option<[f32; 3]>, turned: Option<[f32; 3]>, fov: Option<f32>) -> Option<View> {
    let (at, [pitch, _, heading], fov) = (at?, turned?, fov?);
    // Before a first picture the game says nothing but zeroes.
    (at != [0.0; 3]).then_some(View {
        at,
        pitch,
        heading,
        fov,
    })
}

/// What is on the screen now.
pub(super) fn sees(game: &Game) -> Option<View> {
    view(
        game.vector(native!("GET_FINAL_RENDERED_CAM_COORD"), &[]),
        game.vector(
            native!("GET_FINAL_RENDERED_CAM_ROT"),
            &[json!(ROTATION_ORDER)],
        ),
        game.float(native!("GET_FINAL_RENDERED_CAM_FOV"), &[]),
    )
}

/// Where the player is and what their own camera shows; `travels`: a spawn or teleport is on its way.
pub(super) fn stands(game: &Game, travels: bool) -> Stands {
    let Some(ped) = game.ped() else {
        return Stands {
            travels,
            ..Stands::default()
        };
    };
    let at = game.vector(native!("GET_ENTITY_COORDS"), &[ped.clone(), json!(false)]);
    let own = view(
        game.vector(native!("GET_GAMEPLAY_CAM_COORD"), &[]),
        game.vector(native!("GET_GAMEPLAY_CAM_ROT"), &[json!(ROTATION_ORDER)]),
        game.float(native!("GET_GAMEPLAY_CAM_FOV"), &[]),
    );
    Stands {
        at,
        travels,
        loaded: game.bool(native!("HAS_COLLISION_LOADED_AROUND_ENTITY"), &[ped]),
        own: own.filter(|own| at.is_some_and(|at| apart(own.at, at) <= OWN_CAMERA_NEAR)),
    }
}

/// Script cameras shown (`on`) or the player's own, over `ms` milliseconds.
fn render(game: &Game, on: bool, ms: u32) {
    // render, ease, ease time, and the three settings the title's own calls pass.
    let args = [
        json!(on),
        json!(ms != 0),
        json!(ms),
        json!(true),
        json!(false),
        json!(0),
    ];
    game.run(native!("RENDER_SCRIPT_CAMS"), &args);
}

impl Lens {
    pub(super) const fn new() -> Self {
        Self {
            camera: None,
            shown: false,
        }
    }

    pub(super) fn is_shown(&self) -> bool {
        self.shown
    }

    /// Show `view`, with the world loaded around `focus` (none: that is another's now). False when the
    /// game makes no camera.
    pub(super) fn show(&mut self, game: &Game, view: View, focus: Option<[f32; 3]>) -> bool {
        let Some(camera) = self.made(game) else {
            return false;
        };
        let camera: Value = json!(camera);
        let first = !self.shown;
        camera_calls(game, || {
            let at = [camera.clone(), vector(view.at), json!(false)];
            game.run(native!("SET_CAM_COORD"), &at);
            let turned = [
                camera.clone(),
                vector([view.pitch, 0.0, view.heading]),
                json!(ROTATION_ORDER),
                json!(false),
            ];
            game.run(native!("SET_CAM_ROT"), &turned);
            game.run(native!("SET_CAM_FOV"), &[camera.clone(), json!(view.fov)]);
            if first {
                game.run(native!("SET_CAM_ACTIVE"), &[camera, json!(true)]);
                render(game, true, 0);
            }
        });
        self.shown = true;
        if let Some(focus) = focus {
            game.run(
                native!("SET_FOCUS_POS_AND_VEL"),
                &[vector(focus), vector([0.0; 3])],
            );
        }
        true
    }

    /// The camera, made if there is none (again, if the game let it go).
    fn made(&mut self, game: &Game) -> Option<i64> {
        let alive = |camera: &i64| {
            let there = || game.bool(native!("DOES_CAM_EXIST"), &[json!(camera)]);
            camera_calls(game, there) == Some(true)
        };
        if let Some(camera) = self.camera.filter(alive) {
            return Some(camera);
        }
        let kind = romevi_natives::joaat(CAMERA_KIND);
        let made = camera_calls(game, || {
            game.int(native!("CREATE_CAMERA"), &[json!(kind), json!(true)])
        });
        self.shown = false;
        self.camera = made
            .flatten()
            .filter(|camera| *camera != NO_CAMERA && *camera != 0);
        self.camera
    }

    /// The picture goes over to the player's own camera, and the world loads around them again.
    pub(super) fn ease(&mut self, game: &Game) {
        if self.shown {
            camera_calls(game, || render(game, false, EASE_MS));
        }
        self.shown = false;
        game.run(native!("CLEAR_FOCUS"), &[]);
    }

    /// The camera is gone; the picture is the player's own at once, unless a resource's camera has it
    /// (`theirs`).
    pub(super) fn end(&mut self, game: &Game, theirs: bool) {
        let shown = std::mem::take(&mut self.shown);
        if shown {
            game.run(native!("CLEAR_FOCUS"), &[]);
        }
        let Some(camera) = self.camera.take() else {
            return;
        };
        camera_calls(game, || {
            if shown && !theirs {
                render(game, false, 0);
            }
            game.run(
                native!("DESTROY_CAM"),
                &[json!(camera), json!(NOT_SCRIPT_HOST)],
            );
        });
    }
}
