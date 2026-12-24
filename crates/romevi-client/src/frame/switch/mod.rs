// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Switching servers in place: the game leaves its server, puts itself back as it was before any
//! server, and joins the next one without restarting, under a cover. The launcher
//! allows it for every online start; whenever anything of the old server cannot be taken back, it
//! restarts the game into the next server instead.
//!
//! The launcher queues the switch ([`poll`]); [`tick`] runs first in every frame and walks the
//! stages ([`machine`]): the cover up ([`cover`]), the old session's teardown, the resources'
//! functions closed, every part of the framework put back ([`inventory`], [`player`]), a fresh
//! script thread, the census of what is left, the new session, and its spawn under the cover
//! (the join hold, armed again, lowers it). The way back to single player ([`leaving`]) comes on the
//! same line and is a restart: the cover goes up and the launcher starts the game again. While the old server is being left the rest of the
//! frame is skipped. A game that lost its server for good goes the same way back, asked for by the
//! game ([`drop_from_server`], [`dropped`]). A failure keeps the cover up, tells the launcher why, and the launcher
//! restarts the game; if the launcher is gone, the game closes as when a session goes offline.

mod cover;
mod dropped;
mod inventory;
mod leaving;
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

use leaving::{Leaving, Step};
use machine::{Progress, Stage, Under};
use poll::Order;
use stages::Live;

pub(crate) use cover::lower;
pub(crate) use dropped::drop_from_server;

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

/// What is under way: to another server, or back to single player (the player's wish, or because
/// the server was lost).
enum Way {
    Switch(Box<Switching>),
    Leave(Leaving),
    Dropped(dropped::Dropped),
}

static SWITCHING: Mutex<Option<Way>> = Mutex::new(None);

fn switching() -> MutexGuard<'static, Option<Way>> {
    SWITCHING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// In single player, from attach on: the launcher is asked for orders without a frame of ours.
pub(crate) fn listen() {
    poll::start();
}

/// Whether a switch is under way (or failed, or waits for the restart).
pub(crate) fn under_way() -> bool {
    switching().is_some()
}

/// Once a frame, first, inside the framework's script thread `owner`: take a switch the launcher
/// gave and walk it one step. Whether the rest of the frame runs.
pub(crate) fn tick(game: &Game, owner: u32) -> bool {
    poll::start();
    let mut guard = switching();
    let now = Instant::now();
    if guard.is_none() {
        *guard = poll::take().and_then(|order| taken(game, order, now));
    }
    let switch = match guard.as_mut() {
        None => return true,
        Some(Way::Switch(switch)) => switch,
        Some(Way::Leave(leaving)) => {
            let step = leaving.step(cover::faded(game), poll::launcher_gone(), now);
            drop(guard);
            leave(step);
            return false;
        }
        Some(Way::Dropped(dropped)) => {
            dropped.frame(now).carry_out(guard);
            return false;
        }
    };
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

/// What the game does with an order, if anything.
fn taken(game: &Game, order: Order, now: Instant) -> Option<Way> {
    match order {
        Order::Switch(to) => accepted(&to).then(|| {
            Way::Switch(Box::new(Switching {
                under: Under::accept(to),
                old: None,
                recycled: None,
                failed: None,
            }))
        }),
        Order::Leave(to) => match leaving::accept(&to, now) {
            Ok(leaving) => {
                tracing::info!("leave: to single player by a restart (the launcher's)");
                cover::raise(game, cover::leaving());
                Some(Way::Leave(leaving))
            }
            Err(why) => {
                tracing::warn!("leave: asked in place, which this build cannot");
                poll::tell(to.id, machine::FAILED, Some(why.to_owned()));
                None
            }
        },
    }
}

/// Carry out this frame's step of a way back to single player.
fn leave(step: Step) {
    match step {
        Step::Wait => {}
        Step::TellCovered(id) => {
            if let Some(told) = Stage::Cover.told() {
                poll::tell(id, told, None);
            }
        }
        Step::Close => crate::platform::fatal::offline(
            "The game could not be restarted into single player. Start it again from ROME VI.",
        ),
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
