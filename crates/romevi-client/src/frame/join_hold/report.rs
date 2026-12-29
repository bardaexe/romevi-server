// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the log is told of the join hold.

use std::time::{Duration, Instant};

use crate::game::{Game, native};

use super::Hold;
use super::rule::{self, Facts};

/// Note when each fact first held, and log what the hold waits for when it changes.
pub(super) fn note(hold: &mut Hold, facts: &Facts, now: Instant) {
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
pub(super) fn after(asked: Option<Instant>, at: Option<Instant>) -> String {
    match (asked, at) {
        (Some(asked), Some(at)) => format!("{:.1} s", at.duration_since(asked).as_secs_f32()),
        _ => "not seen".to_owned(),
    }
}

/// The loading screen came down: how long all of it took, a warning when `missing` was still awaited.
pub(super) fn released(
    game: &Game,
    hold: &Hold,
    facts: &Facts,
    waited: Duration,
    missing: Option<&[&'static str]>,
) {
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
