// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commits dc54648c and 7f158665:
// `mods/sixm/src/roll.rs` (`Roll`, `can_go_on`, `can_start`, `ahead`, `glide`, `go_on`,
// `start`). Changed by the ROME VI contributors, 2026: what the game says of the player comes
// from the frame's reading; a hit (health lost) ends the roll; every roll is an aimed one; the
// clock is passed in; split into steps.

//! A roll under way: the body kept turned the way it aimed, carried along its way, stopped at
//! walls, steps and drops, and the actions the roll needs kept from the game.

use std::time::Instant;

use romevi_game::roll::Remembered;
use romevi_game::roll::keys::{SECONDS, wrap};
use serde_json::Value;

use crate::game::Game;
use crate::game::local::Reading;

use super::body::{self, Rolled};
use super::game::{self as said, AIM, ATTACK, DUCK, JUMP, SPRINT};
use romevi_game::roll::glide::{BEYOND, choose, lines, onward, pace, pushed_back, rise, toward};

/// How fast the body turns back to where it aimed (radians a second).
const TURN: f32 = 12.0;
/// A turn smaller than this (radians) is not made.
const LEAST_TURN: f32 = 0.02;
/// The aim is kept from the game, and the body held facing where it aimed, for this share of
/// the roll: then the player may aim again.
pub(super) const AIM_AGAIN: f32 = 0.72;
/// The longest frame a step of the glide is measured over (seconds): a held-up game does not
/// throw the body.
const LONGEST_STEP: f32 = 0.05;
/// A body pushed back this many steps in a row met something...
const PUSHED_STEPS: u8 = 2;
/// ...and one this far (metres) from where it was put strayed.
const STRAYED: f32 = 1.0;

/// A roll under way.
pub(super) struct Going {
    pub(super) ped: Value,
    pub(super) since: Instant,
    last: Instant,
    /// The way it goes (a heading, radians), and how fast the body went into it (m/s).
    way: f32,
    entered: f32,
    /// Where the body faced (aimed) at the start (a heading, radians).
    faced: f32,
    /// Where the body was put last, and how long that step was.
    put: Option<[f32; 3]>,
    step: f32,
    pushed_back: u8,
    /// Why the glide stopped, where it did: the pose goes on to its end.
    pub(super) stopped: Option<&'static str>,
    /// The health at the start: less is a hit, which ends the roll.
    health: i64,
    pub(super) rolled: Rolled,
    /// Let go early: only the pose goes on, back to the game's own.
    pub(super) released: bool,
}

impl Going {
    /// How far into the roll it is at `now`, seconds.
    pub(super) fn seconds(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.since).as_secs_f32()
    }
}

impl Going {
    /// Whether the roll must end at once, not let go: death, a seat, falling over or a hit.
    pub(super) fn cut_short(&self, reading: &Reading) -> bool {
        said::flags_cut_short(reading.flags) || reading.health < self.health
    }
}

fn can_go_on(game: &Game, going: &Going, reading: &Reading) -> bool {
    !going.cut_short(reading) && said::flags_go_on(reading.flags) && !said::busy(game, &reading.ped)
}

/// How much the body rises on its step from `here` along `way`, `length` long: why not, where it
/// may not go on (a wall, a drop, a high step, unknown ground).
fn ahead(
    game: &Game,
    ped: &Value,
    here: [f32; 3],
    way: [f32; 2],
    length: f32,
) -> Result<f32, &'static str> {
    let ground = |far: f32| {
        said::ground_under(
            game,
            [here[0] + way[0] * far, here[1] + way[1] * far, here[2]],
        )
    };
    let rise = rise(
        here[2],
        ground(0.0),
        ground(length),
        ground(length + BEYOND),
    )?;
    for (from, to) in lines(here, way, length) {
        match said::clear_between(game, from, to, ped) {
            Some(true) => {}
            Some(false) => return Err("a wall"),
            None => return Err("no answer about walls"),
        }
    }
    Ok(rise)
}

/// One step of the glide over `dt` seconds, `t` seconds into the roll.
fn glide(game: &Game, going: &mut Going, here: [f32; 3], (dt, t): (f32, f32)) {
    if let Some(put) = going.put {
        going.pushed_back = if pushed_back(put, here, going.way, going.step) {
            going.pushed_back + 1
        } else {
            0
        };
        if going.pushed_back >= PUSHED_STEPS || (here[0] - put[0]).hypot(here[1] - put[1]) > STRAYED
        {
            going.stopped = Some("pushed back");
            return;
        }
    }
    let way = toward(going.way);
    let step = pace(going.entered, t) * dt.min(LONGEST_STEP);
    let length = onward(
        here,
        going.put.filter(|_| going.pushed_back == 0),
        way,
        step,
    );
    match ahead(game, &going.ped, here, way, length) {
        Ok(rise) => {
            let to = [
                here[0] + way[0] * length,
                here[1] + way[1] * length,
                here[2] + rise,
            ];
            if said::put(game, &going.ped, to) {
                (going.put, going.step) = (Some(to), step);
            }
        }
        Err(why) => going.stopped = Some(why),
    }
}

/// The body kept facing where it aimed, for the first part of the roll; where it faces now.
fn hold_facing(game: &Game, going: &Going, facing: f32, dt: f32) -> f32 {
    let turn = wrap(going.faced - facing).clamp(-TURN * dt, TURN * dt);
    if turn.abs() > LEAST_TURN && said::face(game, &going.ped, facing + turn) {
        return facing + turn;
    }
    facing
}

/// One frame of a roll at `now`: whether it goes on.
pub(super) fn go_on(game: &Game, going: &mut Going, reading: &Reading, now: Instant) -> bool {
    let dt = now.saturating_duration_since(going.last).as_secs_f32();
    going.last = now;
    let t = going.seconds(now);
    if t >= SECONDS || !can_go_on(game, going, reading) {
        return false;
    }
    said::block(game, &[JUMP, ATTACK, SPRINT, DUCK]);
    let mut facing = reading.heading.to_radians();
    if t / SECONDS < AIM_AGAIN {
        said::block(game, &[AIM]);
        facing = hold_facing(game, going, facing, dt);
    }
    going.rolled.tumble.steer(wrap(going.way - facing));
    if going.stopped.is_none() {
        glide(game, going, reading.position, (dt, t));
    }
    true
}

/// Whether a roll may start now.
fn can_start(game: &Game, reading: &Reading) -> bool {
    said::flags_start(reading.flags) && !said::busy(game, &reading.ped)
}

/// A roll started now, if one can start; why not, when it is refused.
pub(super) fn start(
    game: &Game,
    reading: &Reading,
    remembered: &mut Remembered,
    now: Instant,
) -> Result<Going, &'static str> {
    if !can_start(game, reading) {
        return Err("busy");
    }
    let faced = reading.heading.to_radians();
    let [x, y, _] = reading.velocity;
    let way = choose([x, y], faced);
    let rolled = body::begin(game, reading, wrap(way - faced), remembered)?;
    let mut going = Going {
        ped: reading.ped.clone(),
        since: now,
        last: now,
        way,
        entered: x.hypot(y),
        faced,
        put: None,
        step: 0.0,
        pushed_back: 0,
        stopped: None,
        health: reading.health,
        rolled,
        released: false,
    };
    if go_on(game, &mut going, reading, now) {
        Ok(going)
    } else {
        Err("cannot go on")
    }
}
