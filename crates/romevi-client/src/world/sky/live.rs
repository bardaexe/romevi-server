// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the way over the sky asks of the game and does in it: the game's switch camera, and its loading
//! screen by a fade that asks for it.

use serde_json::{Value, json};

use crate::game::{Game, NamedNative, native};
use crate::platform::join::{self, Cover};

use super::rule::{Act, Facts};

/// The owner the loading screen's fade is asked and taken back under: the name hash of
/// `romevi_switch_cover`, no script's.
const FADE_OWNER: u32 = 0xDB6B_C32C;
/// The kind every fade of the game's own scripts asks for, as the arrival's fade
/// (`crate::world::spawn`).
const FADE_KIND: i64 = 21;
/// How long the loading screen takes to come and to go, in milliseconds.
const FADE_MS: i64 = 500;
/// The same where it was up a frame ago: at once, so that nothing of the world shows between.
const AT_ONCE_MS: i64 = 0;
/// The fade in between the game's first loading screen and the way's own, which is over a few frames later:
/// so slow that nothing of the world shows until then.
const HAND_OVER_MS: i64 = 5000;

/// The camera's flags: it stops before it comes down, and hears later where that is.
const STOPS_IN_THE_SKY: u32 = 0x200;
const PLACE_COMES_LATER: u32 = 0x20;
/// No heading, as the game's scripts write it.
const NO_HEADING: f32 = 7.2832;
/// The camera's state (`GET_PLAYER_SWITCH_STATE`) while it waits to hear of the place.
const WAITS_FOR_THE_PLACE: i64 = 6;

/// What the camera is started with (0x40 bytes).
#[repr(C, align(16))]
struct Start {
    from: [f32; 4],
    to: [f32; 4],
    models: [u64; 2],
    heading: f32,
    indoors: u32,
    flags: u32,
    kind: u32,
}

const _: () = assert!(size_of::<Start>() == 0x40);

/// Where the player stands and which way they look, in radians.
pub(super) fn stands(game: &Game) -> Option<([f32; 3], f32)> {
    let ped = game.ped()?;
    let at = game.vector(native!("GET_ENTITY_COORDS"), &[ped.clone(), json!(false)])?;
    let heading = game.float(native!("GET_ENTITY_HEADING"), &[ped]);
    Some((at, heading.unwrap_or(0.0)))
}

/// Start the camera from `from`: it pulls out and waits in the sky.
pub(super) fn pull_out(game: &Game, from: [f32; 3]) {
    let [x, y, z] = from;
    let start = Start {
        from: [x, y, z, 0.0],
        to: [x, y, z, 0.0],
        models: [0; 2],
        heading: NO_HEADING,
        indoors: 0,
        flags: STOPS_IN_THE_SKY | PLACE_COMES_LATER,
        kind: 0,
    };
    // SAFETY: the one argument is the struct's address, as large as the native reads it, alive through
    // the call.
    unsafe {
        game.raw(
            native!("_START_PLAYER_SWITCH_LONG"),
            &[(&raw const start) as u64],
        );
    }
}

pub(super) fn facts(game: &Game) -> Facts {
    let camera = game.bool(native!("IS_PLAYER_SWITCH_IN_PROGRESS"), &[]);
    Facts {
        camera,
        waits: camera
            && game.int(native!("GET_PLAYER_SWITCH_STATE"), &[]) == Some(WAITS_FOR_THE_PLACE),
        ready: camera && game.bool(native!("IS_SWITCH_READY_FOR_DESCENT"), &[]),
        loading: game.bool(native!("GET_IS_LOADING_SCREEN_ACTIVE"), &[]),
        black: game.bool(native!("IS_SCREEN_FADED_OUT"), &[]),
        picture: game.bool(native!("IS_SCREEN_FADED_IN"), &[]),
    }
}

/// The fade out that brings the game's loading screen with it, black within `ms`.
fn raise(ms: i64) -> (&'static NamedNative, Vec<Value>) {
    let with_the_loading_screen = true;
    (
        native!("_INITIATE_SCREEN_FADE_OUT"),
        vec![
            json!(FADE_OWNER),
            json!(ms),
            json!(0),
            json!(0),
            json!(0),
            json!(with_the_loading_screen),
            json!(0),
            json!(FADE_KIND),
        ],
    )
}

/// The fade back in within `ms`, which takes the loading screen along.
fn lower(ms: i64) -> (&'static NamedNative, Vec<Value>) {
    (
        native!("_REVOKE_SCREEN_FADE_OUT"),
        vec![json!(FADE_OWNER), json!(ms), json!(FADE_KIND)],
    )
}

/// The loading screen goes, whatever is drawn over it.
pub(super) fn let_the_screen_go(game: &Game) {
    let (native, args) = lower(FADE_MS);
    game.run(native, &args);
}

pub(super) fn act(game: &Game, what: Act, to: Option<([f32; 3], f32)>) {
    let (native, args) = match what {
        Act::Raise => raise(FADE_MS),
        Act::RaiseAgain => raise(AT_ONCE_MS),
        Act::Lower => {
            join::set_cover(Cover::Gone);
            lower(FADE_MS)
        }
        Act::HandOver => lower(HAND_OVER_MS),
        Act::Plain => {
            tracing::warn!("sky: the game's loading screen did not come; the plain cover is up");
            return join::set_cover(Cover::Plain);
        }
        Act::Aim => {
            let Some(([x, y, z], heading)) = to else {
                return;
            };
            let place = json!({ "x": x, "y": y, "z": z });
            (
                native!("_SET_SWITCH_TARGET_POS_AND_HEADING"),
                vec![place, json!(heading)],
            )
        }
        Act::Descend => (native!("_CLEAR_HALT_DESCENT"), Vec::new()),
        Act::Cut => (native!("STOP_PLAYER_SWITCH"), Vec::new()),
        Act::Show => return join::set_covered(false),
    };
    game.run(native, &args);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fade_brings_the_loading_screen_and_is_taken_back_under_its_own_owner() {
        let owner = romevi_game::ui::list_menu::joaat("romevi_switch_cover");
        assert_eq!(owner, FADE_OWNER);
        for (native, args) in [raise(FADE_MS), raise(AT_ONCE_MS), lower(FADE_MS)] {
            assert_eq!(args[0], json!(owner));
            assert_eq!(args.last(), Some(&json!(FADE_KIND)));
            let native = romevi_natives::table()
                .find(native.name())
                .expect("in the table");
            assert!(romevi_natives::prepare(native, &args).is_ok());
        }
        assert_eq!(raise(AT_ONCE_MS).1[5], json!(true));
    }
}
