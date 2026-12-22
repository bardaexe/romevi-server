// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Switching servers in place: the game leaves its server, puts itself back as it was before any
//! server, and joins the next one without restarting, under a cover. Off unless the player
//! turned on the launcher's developer setting "Switch servers in place"; otherwise, and whenever
//! anything of the old server cannot be taken back, the launcher restarts the game into the
//! next server.
//!
//! The launcher queues the switch ([`poll`]); [`tick`] runs first in every frame and walks the
//! stages ([`machine`]): the cover up ([`cover`]), the old session's teardown, the resources'
//! functions closed, every part of the framework put back ([`inventory`], [`player`]), a fresh
//! script thread, the census of what is left, the new session, and its spawn under the cover
//! (the join hold, armed again, lowers it). While the old server is being left the rest of the
//! frame is skipped. A failure keeps the cover up, tells the launcher why, and the launcher
//! restarts the game; if the launcher is gone, the game closes as when a session goes offline.

mod cover;
mod inventory;
mod machine;
mod player;
mod poll;
mod stages;

#[cfg(test)]
mod machine_tests;
#[cfg(test)]
mod statics;
#[cfg(test)]
mod tests;

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::game::Game;
use crate::platform::launcher::{SwitchTo, SwitchWay};
use crate::platform::session::{self, Session};

use machine::{Progress, Stage, Under};
use stages::Live;

pub(crate) use cover::lower;

/// How long a failed switch waits under its cover for the launcher to restart the game before
/// the game closes on its own.
const RESTART_WAIT: Duration = Duration::from_secs(30);

/// A switch under way, and what its stages keep between frames.
struct Switching {
    under: Under,
    /// The old session, while it leaves.
    old: Option<Session>,
    /// The framework's script thread when a fresh one was asked for.
    recycled: Option<u32>,
    /// When the switch failed, and why: the cover stays up while the launcher restarts.
    failed: Option<(Instant, String)>,
}

static SWITCHING: Mutex<Option<Switching>> = Mutex::new(None);

fn switching() -> MutexGuard<'static, Option<Switching>> {
    SWITCHING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether a switch is under way (or failed and waits for the restart).
pub(crate) fn under_way() -> bool {
    switching().is_some()
}

/// Once a frame, first, inside the framework's script thread `owner`: take a switch the launcher
/// gave and walk it one step. Whether the rest of the frame runs.
pub(crate) fn tick(game: &Game, owner: u32) -> bool {
    poll::start();
    let mut guard = switching();
    if guard.is_none() {
        let Some(to) = poll::take() else {
            return true;
        };
        if !accepted(&to) {
            return true;
        }
        *guard = Some(Switching {
            under: Under::accept(to),
            old: None,
            recycled: None,
            failed: None,
        });
    }
    let Some(switch) = guard.as_mut() else {
        return true;
    };
    let now = Instant::now();
    if let Some((at, reason)) = switch.failed.clone() {
        if poll::launcher_gone() || now.saturating_duration_since(at) >= RESTART_WAIT {
            drop(guard);
            crate::platform::fatal::offline(&reason);
        }
        return false;
    }
    let mut live = Live {
        game,
        owner,
        old: &mut switch.old,
        recycled: &mut switch.recycled,
    };
    match switch.under.step(&mut live, now) {
        Progress::Going => switch.under.stage >= Stage::Join,
        Progress::Done => {
            tracing::info!(
                "switch: on {} now (session {})",
                switch.under.to.name,
                session::generation()
            );
            *guard = None;
            true
        }
        Progress::Failed { reason, .. } => {
            tracing::warn!("switch: failed, the launcher restarts the game: {reason}");
            switch.failed = Some((now, reason));
            false
        }
    }
}

/// Whether the game takes `to` in place: the launcher asked for that and the game can now. A
/// restart is the launcher's to carry out.
fn accepted(to: &SwitchTo) -> bool {
    if to.way != SwitchWay::InPlace {
        tracing::info!("switch: to {} by a restart (the launcher's)", to.name);
        return false;
    }
    // None is under way: the caller holds the switch's lock and found it empty.
    let (in_place, why) = poll::ability(false);
    if !in_place {
        let why = why.unwrap_or_default();
        tracing::warn!(
            "switch: to {} asked in place, but the game cannot ({why})",
            to.name
        );
        poll::tell(to.id, machine::FAILED, Some(format!("not in place: {why}")));
        return false;
    }
    tracing::info!("switch: to {} ({}) in place", to.name, to.address);
    true
}
