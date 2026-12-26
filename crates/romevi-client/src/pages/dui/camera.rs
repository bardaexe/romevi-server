// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The camera the game drew its last frame from, as its natives give it: read on the game's
//! thread once a frame while a DUI has a surface. It is what a frame is drawn with only where the
//! game's own viewport record does not read (`romevi_game::viewport`), which needs no reading of
//! units. Here they are checked against the game's own projection once
//! (`GET_SCREEN_COORD_FROM_WORLD_COORD`).

use std::sync::Mutex;

use serde_json::json;

use super::space::{Camera, Convention};
use crate::game::local::ROTATION_ORDER;
use crate::game::{Game, native};

/// The camera last read, for the drawing thread.
static CAMERA: Mutex<Option<Camera>> = Mutex::new(None);

/// What the self-check found: the convention once one matched, and how many frames tried.
static CHECK: Mutex<Check> = Mutex::new(Check {
    settled: None,
    tries: 0,
});

struct Check {
    settled: Option<Convention>,
    tries: u32,
}

/// The self-check gives up after this many frames whose test point showed on no screen, and
/// keeps the expected convention.
const MAX_TRIES: u32 = 600;
/// How far ahead of the camera the self-check's test point is, in metres.
const TEST_AHEAD: f32 = 10.0;
/// And how far to the side and up, so that every convention puts it somewhere else.
const TEST_ASIDE: f32 = 3.0;
const TEST_UP: f32 = 1.5;
/// How close a convention's answer must be to the game's, as a share of the screen.
const MATCHES: f32 = 0.01;
/// The aspect the self-check assumes when the game's is unknown: 16 by 9.
const DEFAULT_ASPECT: f32 = 16.0 / 9.0;

/// The camera of the last frame read, if any.
pub(crate) fn camera() -> Option<Camera> {
    *CAMERA.lock().unwrap_or_else(|e| e.into_inner())
}

/// Forget the camera: no DUI has a surface, so none is read.
pub(crate) fn forget() {
    *CAMERA.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Read the camera of the frame the game is drawing (the game's thread, in the framework's
/// tick), and check its units once.
pub(crate) fn read(game: &Game, aspect: Option<f32>) {
    let position = game.vector(native!("GET_FINAL_RENDERED_CAM_COORD"), &[]);
    let rotation = game.vector(
        native!("GET_FINAL_RENDERED_CAM_ROT"),
        &[json!(ROTATION_ORDER)],
    );
    let fov = game.float(native!("GET_FINAL_RENDERED_CAM_FOV"), &[]);
    let (Some(position), Some(rotation), Some(fov)) = (position, rotation, fov) else {
        forget();
        return;
    };
    let mut check = CHECK.lock().unwrap_or_else(|e| e.into_inner());
    let mut camera = Camera {
        position,
        rotation,
        fov,
        convention: check.settled.unwrap_or_default(),
    };
    if check.settled.is_none() {
        settle(
            game,
            &mut check,
            &mut camera,
            aspect.unwrap_or(DEFAULT_ASPECT),
        );
    }
    *CAMERA.lock().unwrap_or_else(|e| e.into_inner()) = Some(camera);
}

/// Say what the last try was, for whoever looks for the reason.
fn given_up(camera: &Camera, point: [f32; 3], answered: bool) {
    let Camera {
        position,
        rotation,
        fov,
        ..
    } = camera;
    tracing::warn!(
        "pages in the world: the camera could not be checked against the game's own \
         projection; where its viewport record does not read, DUIs are drawn as the \
         camera's numbers are expected to be (the last try: camera at {position:.2?}, \
         rotation {rotation:.4?}, field of view {fov:.2}, test point {point:.2?}, the game \
         {})",
        if answered {
            "said it is not on the screen"
        } else {
            "gave no answer"
        }
    );
}

/// Compare each convention's answer for a test point with the game's, and keep the first that
/// matches; said in the log once.
fn settle(game: &Game, check: &mut Check, camera: &mut Camera, aspect: f32) {
    check.tries += 1;
    let [right, forward, up] = super::space::basis(camera.rotation, true);
    let mut point = camera.position;
    for (axis, metres) in [(forward, TEST_AHEAD), (right, TEST_ASIDE), (up, TEST_UP)] {
        for (value, step) in point.iter_mut().zip(axis) {
            *value += step * metres;
        }
    }
    let answer = game.call(
        native!("GET_SCREEN_COORD_FROM_WORLD_COORD"),
        &[json!([point[0], point[1], point[2]])],
    );
    let on_screen = answer.as_ref().and_then(|results| {
        let shown = results.first()?.as_bool()?;
        let x = results.get(1)?.as_f64()? as f32;
        let y = results.get(2)?.as_f64()? as f32;
        shown.then_some((x, y))
    });
    let Some(game_says) = on_screen else {
        if check.tries >= MAX_TRIES {
            check.settled = Some(Convention::default());
            given_up(camera, point, answer.is_some());
        }
        return;
    };
    let matched = Convention::ALL.into_iter().find(|convention| {
        let tried = super::space::Camera {
            convention: *convention,
            ..*camera
        };
        tried.view(aspect).screen(point).is_some_and(|(x, y)| {
            (x - game_says.0).abs() < MATCHES && (y - game_says.1).abs() < MATCHES
        })
    });
    let chosen = matched.unwrap_or_default();
    check.settled = Some(chosen);
    camera.convention = chosen;
    match matched {
        Some(convention) => tracing::info!(
            "pages in the world: the camera's rotation is in {} and its field of view is the {} \
             one (checked against the game's own projection)",
            if convention.radians {
                "radians"
            } else {
                "degrees"
            },
            if convention.horizontal_fov {
                "horizontal"
            } else {
                "vertical"
            }
        ),
        None => tracing::warn!(
            "pages in the world: no reading of the camera's numbers matches the game's own \
             projection (it put a test point at {:.3}, {:.3}); DUIs may be drawn out of place",
            game_says.0,
            game_says.1
        ),
    }
}
