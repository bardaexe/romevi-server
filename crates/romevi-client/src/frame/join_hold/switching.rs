// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The hold armed again for a switch to another server: the switch's cover is the screen, and the
//! release lowers the cover.

use std::time::{Duration, Instant};

use super::Hold;
use super::report::after;
use super::rule::{self, Facts, Rule, Stage};
use crate::game::Game;

/// A switch to another server joins at `now`, under its cover: the hold waits again for the
/// story, the look and the new server's spawn, and lowers the cover then.
pub(crate) fn arm_for_switch(now: Instant) {
    *super::hold() = Hold {
        rule: Rule::for_switch(now),
        awaited: None,
        look_done: None,
        placed: None,
        landed: None,
        switching: true,
        handed: false,
    };
}

/// Whether the hold is done: the screen (or a switch's cover) came down.
pub(crate) fn released() -> bool {
    super::hold().rule.stage() == Stage::Shown
}

/// The cover comes down (`crate::frame::switch`), or, with the spawn held, opens for the resource's
/// page: one line in the log, a warning when `missing`
/// was still awaited at the limit.
pub(super) fn lowered(
    game: &Game,
    (hold, facts): (&Hold, &Facts),
    waited: Duration,
    missing: Option<&[&'static str]>,
) {
    if facts.spawn_held || facts.ended && !facts.spawn_landed {
        crate::frame::switch::open(game);
    } else {
        crate::frame::switch::lower(game);
    }
    let asked = hold.rule.asked_at();
    let summary = format!(
        "switch: the cover comes down {:.1} s after the join (look {}, spawn {}, landing {})",
        waited.as_secs_f32(),
        after(asked, hold.look_done),
        after(asked, hold.placed),
        after(asked, hold.landed),
    );
    match missing {
        None => tracing::info!("{summary}; ended by {}", rule::ended_by(facts)),
        Some(missing) => tracing::warn!("{summary}: still waiting for {}", missing.join(", ")),
    }
}
