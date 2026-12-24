// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The switch's line to the launcher: a thread for the game run that asks once a second whether
//! the player chose another server or to leave this one (`switch`), telling the launcher what
//! the game can do now, and sends what the switch under way tells (`switch-state`). An older
//! launcher refuses `switch`; then the thread stops, and every switch is a restart.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::platform::host::{self, Role};
use crate::platform::launcher::{self, Error, LeaveTo, Link, Request, SwitchAnswer, SwitchTo};

/// How often the launcher is asked.
const ASK_EVERY: Duration = Duration::from_secs(1);
/// How many asks in a row may fail before the launcher counts as gone.
const LOST_AFTER: u32 = 5;

/// Why the game cannot switch in place now, as the launcher is told.
pub(crate) const WHY_OFF: &str = "off";
pub(crate) const WHY_STREAMED: &str = "streamed";
pub(crate) const WHY_SWITCHING: &str = "switching";
/// No server's world was entered in this game run: a join starts the game again.
const WHY_SINGLE_PLAYER: &str = "single-player";

/// What the launcher orders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    /// To another server.
    Switch(SwitchTo),
    /// Back to single player.
    Leave(LeaveTo),
}

/// The order the launcher gave and the frame has not taken yet.
static PENDING: Mutex<Option<Order>> = Mutex::new(None);
/// What the switch under way tells, oldest first: its id, stage and reason.
static OUTBOX: Mutex<VecDeque<(u64, &'static str, Option<String>)>> = Mutex::new(VecDeque::new());
/// The launcher stopped answering.
static GONE: AtomicBool = AtomicBool::new(false);
/// The thread runs.
static ASKS: AtomicBool = AtomicBool::new(false);

/// Start the thread, unless it runs, when a launcher answers: it started the game for a server, or the
/// player may join one from single player.
pub(crate) fn start() {
    if ASKS.swap(true, Ordering::AcqRel) {
        return;
    }
    let one_answers =
        Link::of_game().is_ok() && (single_player() || crate::platform::target::server().is_some());
    if !one_answers {
        ASKS.store(false, Ordering::Release);
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("romevi-switch".to_owned())
        .spawn(|| {
            run();
            // Online, a launcher that refused stays refused: the frame starts this again and again.
            if single_player() {
                ASKS.store(false, Ordering::Release);
            }
        });
    if let Err(error) = spawned {
        tracing::warn!("switch: the launcher is not asked for switches: {error}");
    }
}

fn single_player() -> bool {
    host::current() != Role::Online
}

/// The order the launcher gave, taken.
pub(crate) fn take() -> Option<Order> {
    PENDING.lock().ok()?.take()
}

/// Tell the launcher how far switch `id` got.
pub(crate) fn tell(id: u64, stage: &'static str, reason: Option<String>) {
    if let Ok(mut outbox) = OUTBOX.lock() {
        outbox.push_back((id, stage, reason));
    }
}

/// Whether the launcher stopped answering.
pub(crate) fn launcher_gone() -> bool {
    GONE.load(Ordering::Acquire)
}

/// What the game can do now: in place or not, and why not; `switching`: a switch is under way.
pub(crate) fn ability(switching: bool) -> (bool, Option<String>) {
    let why = if single_player() {
        Some(WHY_SINGLE_PLAYER)
    } else if !crate::platform::settings::switch_in_place() {
        Some(WHY_OFF)
    } else if crate::assets::gave_anything() {
        Some(WHY_STREAMED)
    } else if switching {
        Some(WHY_SWITCHING)
    } else {
        None
    };
    (why.is_none(), why.map(str::to_owned))
}

/// The thread: send what is told, ask, wait. Each goes to the link the game has then.
fn run() {
    let counter = launcher::counter();
    let next = || counter.fetch_add(1, Ordering::AcqRel) + 1;
    let mut failed = 0u32;
    loop {
        let told: Vec<_> = OUTBOX
            .lock()
            .map(|mut outbox| outbox.drain(..).collect())
            .unwrap_or_default();
        for (id, stage, reason) in told {
            let request = Request::SwitchState {
                id,
                stage: stage.to_owned(),
                reason,
            };
            let told = Link::of_game().and_then(|link| link.request(next(), &request));
            if let Err(error) = told {
                tracing::warn!("switch: the launcher was not told {stage}: {error}");
            }
        }
        let (in_place, why) = ability(super::under_way());
        let in_world =
            crate::platform::session::current().is_some_and(|session| session.in_world());
        let request = Request::Switch {
            protocol: romevi_session::VERSION.to_owned(),
            in_place,
            why,
            in_world,
            // Until going back in the running game is proven, the launcher restarts it.
            leave_in_place: (!single_player()).then_some(false),
            leave_why: (!single_player()).then(|| WHY_OFF.to_owned()),
        };
        match Link::of_game().and_then(|link| link.request(next(), &request)) {
            Ok(value) => {
                failed = 0;
                GONE.store(false, Ordering::Release);
                offered(value);
            }
            Err(Error::Refused(reason)) => {
                tracing::info!("switch: the launcher does not switch in place ({reason})");
                return;
            }
            Err(error) => {
                failed += 1;
                if failed >= LOST_AFTER {
                    GONE.store(true, Ordering::Release);
                }
                tracing::debug!("switch: the launcher did not answer: {error}");
            }
        }
        std::thread::sleep(ASK_EVERY);
    }
}

/// The launcher's answer: an order is kept for the frame unless one is waiting.
fn offered(value: serde_json::Value) {
    let Ok(answer) = serde_json::from_value::<SwitchAnswer>(value) else {
        tracing::warn!("switch: the launcher's answer was not understood");
        return;
    };
    let switch = answer.switch.map(Order::Switch);
    let Some(order) = switch.or(answer.leave.map(Order::Leave)) else {
        return;
    };
    // No frame of the framework's runs in single player: the launcher restarts the game.
    if single_player() {
        tracing::info!("switch: from single player by a restart (the launcher's)");
        return;
    }
    // The frame takes the switch's lock before this one: asked first, apart, never inside it.
    if super::under_way() {
        return;
    }
    if let Ok(mut pending) = PENDING.lock()
        && pending.is_none()
    {
        *pending = Some(order);
    }
}
