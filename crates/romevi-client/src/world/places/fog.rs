// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The fog of war: revealed by a pass over the grid, a slice of points a frame, or reset; the
//! radar's own flag set beside it.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::game::{Game, native};

use super::grid;
use super::tick::Done;

pub(super) const FOG_EVERY: Duration = Duration::from_secs(5);

/// The fog of war the game's scripts reveal, test and reset: the one id they all use.
pub(super) const FOG_ID: u32 = 0x3654_8962;

/// The fog natives, by name.
pub(super) const SHOULD_UPDATE: &str = "_SET_MINIMAP_FOW_SHOULD_UPDATE";

pub(super) const IS_REVEALED: &str = "_IS_LOCATION_REVEALED_IN_FOW_AREA";

pub(super) const REVEAL: &str = "SET_MINIMAP_FOW_REVEAL_COORDINATE";

pub(super) const RESET: &str = "RESET_MINIMAP_FOW";

/// Where the fog pass is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reveal {
    /// Not run yet this session (or the setting turned off): free roam with `map_revealed` on
    /// starts it.
    Due,
    /// Walking the grid.
    Walking(Walk),
    /// Walked this session: nothing until a new session or the setting turns on again.
    Walked,
    /// A fog native failed: nothing more this session.
    Stopped,
}

/// A pass over the grid so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Walk {
    /// The next point.
    pub(super) next: usize,
    /// Points tested.
    pub(super) checked: u32,
    /// Points found fogged and revealed: each opens one region.
    pub(super) opened: u32,
    /// Of those, points that still read as fogged right after their reveal.
    pub(super) stayed: u32,
}

/// What the fog pass does this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Nothing,
    Start,
    Continue,
    /// The setting turned off after this game opened the fog: fog it again, once.
    Reset,
}

/// What the fog pass does, from where it is, whether this game opened the fog and the setting.
pub(super) fn reveal_step(reveal: Reveal, opened: bool, revealed: bool) -> Step {
    match (revealed, reveal) {
        (true, Reveal::Due) => Step::Start,
        (true, Reveal::Walking(_)) => Step::Continue,
        (true, Reveal::Walked | Reveal::Stopped) => Step::Nothing,
        (false, _) if opened => Step::Reset,
        (false, _) => Step::Nothing,
    }
}

/// How a slice of the pass ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Progress {
    /// Points are left for the next frame.
    More,
    /// The last point is done.
    Finished,
    /// This native failed: the pass stops.
    Failed(&'static str),
}

/// Walk at most `budget` points of the grid: test each (`is_revealed`; none when the native
/// failed) and reveal the ones fogged (`open`; whether it ran), testing them again after.
pub(super) fn walk(
    walk: &mut Walk,
    budget: usize,
    mut is_revealed: impl FnMut(f32, f32) -> Option<bool>,
    mut open: impl FnMut(f32, f32) -> bool,
) -> Progress {
    for _ in 0..budget {
        let Some((x, y)) = grid::point(walk.next) else {
            return Progress::Finished;
        };
        let Some(revealed) = is_revealed(x, y) else {
            return Progress::Failed(IS_REVEALED);
        };
        walk.checked += 1;
        if !revealed {
            if !open(x, y) {
                return Progress::Failed(REVEAL);
            }
            walk.opened += 1;
            match is_revealed(x, y) {
                Some(true) => {}
                Some(false) => walk.stayed += 1,
                None => return Progress::Failed(IS_REVEALED),
            }
        }
        walk.next += 1;
    }
    if grid::point(walk.next).is_some() {
        Progress::More
    } else {
        Progress::Finished
    }
}

/// The line for a finished pass, and whether it is a warning. `first`: the first pass of this
/// game, when the map has its saved fog.
pub(super) fn revealed_line(walk: &Walk, first: bool) -> (String, bool) {
    let mut line = format!(
        "map: fog of war revealed ({} regions opened, {} points checked)",
        walk.opened, walk.checked
    );
    let mut warn = false;
    if walk.stayed > 0 {
        warn = true;
        line.push_str(&format!(
            "; {} of those points still read as fogged right after {REVEAL}: the reveal does not \
             open the fog as expected",
            walk.stayed
        ));
    }
    if walk.opened == 0 && first {
        warn = true;
        line.push_str(&format!(
            "; nothing read as fogged: if the pause map still shows fog, {IS_REVEALED} does not \
             read the fog as expected"
        ));
    }
    (line, warn)
}

/// Whether the radar's flag is set this frame, and to what: on a change, and again every
/// [`FOG_EVERY`] while the map is revealed.
pub(super) fn fog_due(done: &Done, revealed: bool, now: Instant) -> Option<bool> {
    match done.fog {
        Some(hidden) if hidden != revealed => Some(revealed),
        None if revealed => Some(true),
        // Not revealed and never touched: the game's own fog, left alone.
        None => None,
        Some(true) => done
            .fog_at
            .is_none_or(|at| now.saturating_duration_since(at) >= FOG_EVERY)
            .then_some(true),
        Some(false) => None,
    }
}

/// The fog of war's pass this frame: start, go on, or reset it.
pub(super) fn fog_of_war(game: &Game, done: &mut Done, revealed: bool) {
    match reveal_step(done.reveal, done.opened, revealed) {
        Step::Nothing => return,
        Step::Reset => {
            reset_fog(game, done);
            return;
        }
        Step::Start => {
            if !start_fog(game, done) {
                return;
            }
        }
        Step::Continue => {}
    }
    let Reveal::Walking(mut state) = done.reveal else {
        return;
    };
    let at = |x: f32, y: f32| json!({"x": x, "y": y, "z": 0.0});
    let progress = walk(
        &mut state,
        grid::PER_FRAME,
        |x, y| {
            game.call(native!(IS_REVEALED), &[at(x, y), json!(FOG_ID)])?
                .first()
                .and_then(Value::as_bool)
        },
        |x, y| game.run(native!(REVEAL), &[at(x, y), json!(FOG_ID)]),
    );
    match progress {
        Progress::More => done.reveal = Reveal::Walking(state),
        Progress::Finished => {
            done.reveal = Reveal::Walked;
            let (line, warn) = revealed_line(&state, done.passes == 1);
            if warn {
                tracing::warn!("{line}");
            } else {
                tracing::info!("{line}");
            }
        }
        Progress::Failed(native) => {
            done.reveal = Reveal::Stopped;
            tracing::warn!(
                "map: the fog of war pass stopped at point {} of {}: {native} failed (the line \
                 above says why); {} regions opened, {} points checked so far",
                state.next + 1,
                grid::points(),
                state.opened,
                state.checked
            );
        }
    }
}

/// The fog of war reset: the map fogged again, places already visited included.
pub(super) fn reset_fog(game: &Game, done: &mut Done) {
    done.reveal = Reveal::Due;
    done.opened = false;
    tracing::info!("map: resetting the fog of war {FOG_ID:08X} (map_revealed off)");
    if game.run(native!(RESET), &[json!(FOG_ID)]) {
        tracing::info!(
            "map: fog of war reset (map_revealed off): the map is fogged again, places \
             already visited included"
        );
    } else {
        tracing::warn!("map: {RESET} was not run: the map stays uncovered until the game restarts");
    }
}

/// A pass over the fog of war started; false when the fog's updates could not be turned on.
fn start_fog(game: &Game, done: &mut Done) -> bool {
    done.passes += 1;
    done.opened = true;
    tracing::info!(
        "map: revealing the fog of war {FOG_ID:08X} (map_revealed on): {} points, x {} to \
         {}, y {} to {}, every {} m, {} a frame",
        grid::points(),
        grid::X_FROM,
        grid::X_TO,
        grid::Y_FROM,
        grid::Y_TO,
        grid::STEP,
        grid::PER_FRAME
    );
    // A script ended half-way may have left the fog's updates off.
    if !game.run(native!(SHOULD_UPDATE), &[json!(true), json!(FOG_ID)]) {
        tracing::warn!(
            "map: {SHOULD_UPDATE} was not run: the fog of war is not revealed this session"
        );
        done.reveal = Reveal::Stopped;
        return false;
    }
    done.reveal = Reveal::Walking(Walk::default());
    true
}
