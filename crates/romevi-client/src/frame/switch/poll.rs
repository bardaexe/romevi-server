// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The switch's line to the launcher: a thread for the game run that asks once a second whether
//! the player chose another server or to leave this one (`switch`), telling the launcher what
//! the game can do now, and sends what the switch under way tells (`switch-state`). An older
//! launcher refuses `switch`; then the thread stops, and every switch is a restart.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::platform::host::{self, Role};
use crate::platform::launcher::{
    self, ConnectionState, Error, LeaveTo, Link, Request, SwitchAnswer, SwitchTo, SwitchWay,
};
use crate::platform::session::{Session, Status};

use super::dropped::{Dropped, waits_for_an_order, with_dropped};

/// How often the launcher is asked.
const ASK_EVERY: Duration = Duration::from_secs(1);
/// How many asks in a row may fail before the launcher counts as gone.
const LOST_AFTER: u32 = 5;

/// Why the game cannot switch in place now, as the launcher is told.
pub(crate) const WHY_OFF: &str = "off";
pub(crate) const WHY_STREAMED: &str = "streamed";
pub(crate) const WHY_SWITCHING: &str = "switching";

/// What the launcher orders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    /// To another server.
    Switch(SwitchTo),
    /// Back to single player.
    Leave(LeaveTo),
}

impl Order {
    /// The launcher's number for it.
    pub(crate) fn id(&self) -> u64 {
        match self {
            Order::Switch(to) => to.id,
            Order::Leave(to) => to.id,
        }
    }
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
        let why = super::entering::why_not();
        why.or(switching.then_some(WHY_SWITCHING))
    } else if crate::mods::any() {
        Some(crate::mods::WHY)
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

/// Why the launcher restarts the game to leave the server.
fn leave_why() -> &'static str {
    if crate::mods::any() {
        crate::mods::WHY
    } else {
        WHY_OFF
    }
}

/// Whether the game takes `to` in place: the launcher asked for that and the game can now. A
/// restart is the launcher's to carry out.
pub(super) fn accepted(to: &SwitchTo) -> bool {
    if to.way != SwitchWay::InPlace {
        tracing::info!("switch: to {} by a restart (the launcher's)", to.name);
        return false;
    }
    // None is under way: the caller holds the switch's lock and found it empty.
    let (in_place, why) = ability(false);
    if !in_place {
        let why = why.unwrap_or_default();
        tracing::warn!(
            "switch: to {} asked in place, but the game cannot ({why})",
            to.name
        );
        tell(
            to.id,
            super::machine::FAILED,
            Some(format!("not in place: {why}")),
        );
        return false;
    }
    tracing::info!("switch: to {} ({}) in place", to.name, to.address);
    true
}

/// How the game is connected to its server at `now`, as the launcher shows it, and while the
/// connection is lost the seconds left to get back. The frame keeps the time, so this is true
/// whatever the session thread does.
fn connection(session: &Session, now: Instant) -> (ConnectionState, Option<u64>) {
    let left = crate::net::reconnect::seconds_left(&session.watch, now);
    let state = match session.status() {
        _ if left.is_some() => ConnectionState::Lost,
        Status::Online { .. } => ConnectionState::Connected,
        Status::Connecting | Status::Held { .. } => ConnectionState::Connecting,
        Status::Offline(_) => ConnectionState::Lost,
    };
    (state, left)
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
        ask_home(next());
        super::entering::watch();
        let (in_place, why) = ability(super::under_way());
        let session = crate::platform::session::current();
        let in_world = session.as_ref().is_some_and(|session| session.in_world());
        let (connection, seconds_left) = session
            .filter(|_| !single_player())
            .map(|session| {
                let now = Instant::now();
                crate::frame::away::close_menus_when_lost(&session, now);
                connection(&session, now)
            })
            .unzip();
        let request = Request::Switch {
            protocol: romevi_session::VERSION.to_owned(),
            in_place,
            why,
            in_world,
            started_alone: crate::platform::host::started_alone(),
            // Until going back in the running game is proven, the launcher restarts it.
            leave_in_place: (!single_player()).then_some(false),
            leave_why: (!single_player()).then(|| leave_why().to_owned()),
            connection,
            seconds_left: seconds_left.flatten(),
        };
        match Link::of_game().and_then(|link| link.request(next(), &request)) {
            Ok(value) => {
                failed = 0;
                GONE.store(false, Ordering::Release);
                offered(value);
            }
            Err(Error::Refused(reason)) => {
                tracing::info!("switch: the launcher does not switch in place ({reason})");
                // Nor does it take a game home that lost its server: nothing waits for it.
                GONE.store(true, Ordering::Release);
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

/// A game that was dropped from its server asks to be taken back to single player, once. `number`
/// is the request's.
fn ask_home(number: u64) {
    let Some(Some(reason)) = with_dropped(Dropped::take_question) else {
        return;
    };
    let asked = Request::ServerLost {
        reason: crate::platform::fatal::short(&reason),
    };
    let taken = Link::of_game().and_then(|link| link.request(number, &asked));
    if let Err(error) = &taken {
        tracing::warn!("switch: the launcher does not take the game home: {error}");
    }
    with_dropped(|dropped| dropped.answered(taken.is_ok()));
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
    if single_player() {
        return from_single_player(order);
    }
    // The frame takes the switch's lock before this one: asked first, apart, never inside it.
    if super::under_way() && !waits_for_an_order() {
        return;
    }
    if let Ok(mut pending) = PENDING.lock()
        && pending.is_none()
    {
        *pending = Some(order);
    }
}

/// An order in single player: a server to join, in the running game when it can. No frame of the
/// framework's runs there, so it begins here.
fn from_single_player(order: Order) {
    let Order::Switch(to) = order else {
        return;
    };
    // One in place that failed is still coming down when its restart is ordered.
    if to.way == SwitchWay::Restart {
        return super::entering::restart(&to);
    }
    if super::under_way() {
        return;
    }
    match super::entering::why_not() {
        None => super::entering::start(to),
        Some(why) => {
            tracing::warn!(
                "join: to {} asked in place, but the game cannot ({why})",
                to.name
            );
            tell(
                to.id,
                super::machine::FAILED,
                Some(format!("not in place: {why}")),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launcher_hears_the_real_connection_whatever_the_session_thread_last_said() {
        let session = Session::default();
        let start = Instant::now();
        assert_eq!(
            connection(&session, start),
            (ConnectionState::Connecting, None)
        );
        session.set_status(Status::Online { player: 7 });
        session.watch.heard(start);
        assert_eq!(
            connection(&session, start),
            (ConnectionState::Connected, None)
        );
        // Lost while the status still says online: the thread hangs.
        let lost = session.watch.returning(start);
        let later = lost + Duration::from_secs(18);
        assert_eq!(
            connection(&session, later),
            (ConnectionState::Lost, Some(42))
        );
        session.watch.over();
        session.set_status(Status::Offline("The server closed.".into()));
        assert_eq!(connection(&session, later), (ConnectionState::Lost, None));
    }
}
