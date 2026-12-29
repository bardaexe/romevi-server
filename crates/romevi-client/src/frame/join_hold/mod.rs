// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The join hold: the game's own loading screen stays up until the player stands at the
//! server's spawn in their look, with the story ended and the camera above them in the sky, from where it
//! comes down (`crate::world::sky::arrive`), and the framework's UI is hidden until
//! then (`crate::platform::join`). Once per game run, right after the world's step.
//!
//! The screen is held by `romevi_game::hooks::loading` (placed at attach unless
//! `ROMEVI_JOIN_HOLD=0`); [`rule`] decides when it comes down, and this takes it down
//! (`SHUTDOWN_LOADING_SCREEN`, which passes the released gate). When the game asked is also when
//! free roam ends the story ([`world_up_since`]).
//!
//! A switch to another server arms the hold again ([`arm_for_switch`]): its "screen up" is the
//! switch's cover (`crate::frame::switch`), and the release lowers the cover instead of the
//! game's loading screen.

mod rule;
mod shows;
mod switching;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::hooks::loading;

use crate::game::{Game, native};
use crate::platform::join;
use crate::world::sky::{self, Arrival};

use rule::{Facts, Rule, Stage, Step};

pub(crate) use switching::{arm_for_switch, released};

/// The hold, and what the log was last told.
struct Hold {
    rule: Rule,
    /// What the hold last said it waits for.
    awaited: Option<Vec<&'static str>>,
    /// When the look was first seen idle, the spawn placed and landed, after the game asked.
    look_done: Option<Instant>,
    placed: Option<Instant>,
    landed: Option<Instant>,
    /// Armed for a switch to another server: the cover is the screen.
    switching: bool,
    /// The loading screen the game started with went over to that of the way over the sky.
    handed: bool,
}

static HOLD: Mutex<Hold> = Mutex::new(Hold {
    rule: Rule::new(),
    awaited: None,
    look_done: None,
    placed: None,
    landed: None,
    switching: false,
    handed: false,
});

fn hold() -> std::sync::MutexGuard<'static, Hold> {
    HOLD.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// When the game asked to take its loading screen down (or, without the gate, when it went
/// down) and the server had let the player in, the later of the two: free roam ends the story
/// half a second later. While a resource of the server holds the join, the story waits.
pub(super) fn world_up_since() -> Option<Instant> {
    hold().rule.ready_since()
}

/// This frame's facts. For a switch the cover is the screen, and the gate is the cover.
fn facts(game: &Game, isolated: bool, joined: bool, switching: bool) -> Facts {
    let (asked, gate, screen_up) = if switching {
        (true, true, join::covered())
    } else {
        (
            loading::asked(),
            loading::held(),
            game.bool(native!("GET_IS_LOADING_SCREEN_ACTIVE"), &[]),
        )
    };
    Facts {
        joined,
        asked,
        gate,
        screen_up,
        isolated,
        look_busy: crate::world::look::busy(),
        spawn_placed: crate::world::spawn::placed(),
        spawn_landed: crate::world::spawn::landed(),
        spawn_held: crate::world::spawn::held(),
        shows: shows::now(),
        ended: crate::platform::sky::ends_the_screen(),
        camera: switching,
    }
}

/// Once a frame, right after the world's step: take the loading screen down when the join is
/// done. `isolated`: free roam's story is ended; `joined`: the server let the player in.
pub(super) fn tick(game: &Game, isolated: bool, joined: bool) {
    let mut hold = hold();
    if hold.rule.stage() == Stage::Shown {
        return;
    }
    let mut facts = facts(game, isolated, joined, hold.switching);
    // A switch has its camera up from the start; here it goes up once all else is ready.
    if !hold.switching {
        facts.gate |= hold.handed;
        if facts.asked && facts.gate && rule::unready(&facts).is_empty() {
            let arrival = sky::arrive(game, facts.spawn_landed);
            facts.camera = arrival == Arrival::Above;
            if arrival == Arrival::TakesOver {
                hold.handed = true;
                end_the_first(game);
            }
        }
    }
    let now = Instant::now();
    let step = hold.rule.step(facts, now);
    note(&mut hold, &facts, now);
    match step {
        Step::Wait => {}
        Step::Release { waited } => release(game, &hold, &facts, waited, None),
        Step::ReleaseLate { waited, missing } => {
            release(game, &hold, &facts, waited, Some(&missing))
        }
    }
}

/// Note when each fact first held, and log what the hold waits for when it changes.
fn note(hold: &mut Hold, facts: &Facts, now: Instant) {
    if hold.rule.asked_at().is_none() || !facts.gate {
        return;
    }
    if !facts.look_busy {
        hold.look_done.get_or_insert(now);
    }
    if facts.spawn_placed {
        hold.placed.get_or_insert(now);
    }
    if facts.spawn_landed {
        hold.landed.get_or_insert(now);
    }
    let awaited = rule::missing(facts);
    if hold.awaited.as_ref() != Some(&awaited) {
        if hold.awaited.is_none() {
            tracing::info!("join: the game asked to take its loading screen down; it is held");
        }
        if !awaited.is_empty() {
            tracing::info!("join: the loading screen waits for {}", awaited.join(", "));
        }
        hold.awaited = Some(awaited);
    }
}

/// How long after the game asked `at` was, for the log.
fn after(asked: Option<Instant>, at: Option<Instant>) -> String {
    match (asked, at) {
        (Some(asked), Some(at)) => format!("{:.1} s", at.duration_since(asked).as_secs_f32()),
        _ => "not seen".to_owned(),
    }
}

/// The loading screen the game started with goes.
fn end_the_first(game: &Game) {
    loading::release();
    game.run(native!("SHUTDOWN_LOADING_SCREEN"), &[]);
}

/// Take the loading screen down (when it is held) and show the UI; one line in the log, a
/// warning when `missing` was still awaited.
fn release(
    game: &Game,
    hold: &Hold,
    facts: &Facts,
    waited: Duration,
    missing: Option<&[&'static str]>,
) {
    join::shown();
    if hold.switching {
        return switching::lowered(game, (hold, facts), waited, missing);
    }
    if !facts.gate {
        if join::enabled() {
            tracing::info!("join: the game took its loading screen down; the pages are shown");
        }
        return;
    }
    if !hold.handed {
        end_the_first(game);
    }
    sky::show(game);
    let cutscene = game.bool(native!("_IS_CUTSCENE_PLAYING"), &[]);
    let asked = hold.rule.asked_at();
    let spawn = if facts.spawn_held {
        "held by a resource".to_owned()
    } else {
        after(asked, hold.placed)
    };
    let summary = format!(
        "join: the loading screen comes down {:.1} s after the game asked (look {}, spawn {}, landing {}; a cutscene playing: {cutscene})",
        waited.as_secs_f32(),
        after(asked, hold.look_done),
        spawn,
        after(asked, hold.landed),
    );
    match missing {
        None => tracing::info!("{summary}; ended by {}", rule::ended_by(facts)),
        Some(missing) => tracing::warn!(
            "{summary}: the limit of {} s passed still waiting for {}",
            rule::JOIN_HOLD_LIMIT.as_secs(),
            missing.join(", ")
        ),
    }
}
