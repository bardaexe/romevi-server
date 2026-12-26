// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Switching servers in place: the game leaves its server, puts itself back as it was before any
//! server, and joins the next one without restarting, under a cover. The launcher
//! allows it for every online start, and restarts the game when the old server cannot be undone.
//!
//! The launcher queues the switch ([`poll`]); [`tick`] runs first in every frame and walks the
//! stages ([`machine`]): the cover up ([`cover`]), the old session's teardown, the resources'
//! functions closed, every part of the framework put back ([`inventory`], [`player`]), a fresh
//! script thread, the census of what is left, the new session, and its spawn under the cover
//! (the join hold, armed again, lowers it). While the old server is being left the rest of the frame is
//! skipped. The way back to single player ([`leaving`]) comes on the same line and is a restart, and so
//! does the way in from there ([`entering`]), with stages of its own. A game that lost its server for good
//! asks for the way back itself ([`drop_from_server`], [`dropped`]). A failure keeps the cover up and the
//! launcher restarts the game; if it is gone, the game closes as when a session goes offline.

mod cover;
mod dropped;
mod entering;
mod inventory;
mod leaving;
mod machine;
mod player;
mod poll;
mod stages;
mod weapons;

#[cfg(test)]
mod machine_tests;
#[cfg(test)]
mod statics;
#[cfg(test)]
mod tests;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::game::Game;
use crate::platform::launcher::{SwitchTo, SwitchWay};
use crate::platform::session::{self, Session};

use entering::{Entering, Place};
use leaving::Leaving;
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

/// What is under way: to another server, from single player to one, or back to single player (the
/// player's wish, or because the server was lost).
enum Way {
    Switch(Box<Switching>),
    Enter(Box<Entering>),
    Leave(Leaving),
    Dropped(dropped::Dropped),
}

static SWITCHING: Mutex<Option<Way>> = Mutex::new(None);

fn switching() -> MutexGuard<'static, Option<Way>> {
    SWITCHING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// In single player, from attach on: the launcher is asked for orders without a frame of ours. `place`
/// puts the framework into the running game once the player joins a server.
pub(crate) fn listen(place: Place) {
    entering::place_with(place);
    poll::start();
}

/// The framework's frame is off for good before the player's own story ended: the game goes on.
pub(crate) fn frames_ended() {
    entering::frames_ended();
}

/// Whether a switch is under way (or failed, or waits for the restart).
pub(crate) fn under_way() -> bool {
    switching().is_some()
}

/// Once a frame, first, inside the framework's script thread `owner`: take a switch the launcher
/// gave and walk it one step. Whether the rest of the frame runs.
pub(crate) fn tick(game: &Game, owner: u32) -> bool {
    poll::start();
    entering::tell_saves();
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
            step.carry_out();
            return false;
        }
        Some(Way::Dropped(dropped)) => {
            dropped.frame(now).carry_out(guard);
            return false;
        }
        Some(Way::Enter(entering)) => {
            let after = entering.frame(game, now);
            return after.carry_out(guard);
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
        Progress::Refused(reason) => {
            *guard = None;
            drop(guard);
            if let Some(session) = session::current() {
                drop_from_server(game, &session, &reason);
            }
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
