// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Joining a server from single player in the running game (`docs/design/ROMEVI-MOD.md`, "Joining from
//! single player"). The launcher orders it on the switch's line when the game said that it can
//! ([`why_not`]).
//!
//! It begins on that line's thread ([`start`]): the drawn cover goes up, and the framework's parts go into
//! the running game, the saves' first. From then on it is walked by the frame ([`joining`]), a
//! stage at a time ([`machine`]). The player's story is not touched before the server let them in and the
//! saves are proven to be held back: until then a failure gives it back as it was. After that only a
//! restart into the server helps, as for a switch that failed.

mod joining;
mod live;
mod machine;
#[cfg(test)]
mod machine_tests;
mod ready;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use romevi_game::saves;

use crate::platform::launcher::SwitchTo;

use super::{Way, cover, poll, switching};
pub(super) use joining::Entering;
use machine::Why;
use ready::Offer;

/// What the launcher is told when the join did not come about and a restart would not help: the player is
/// in their story and reads why.
const REFUSED: &str = "refused";
/// How long the player may take to close the game's menu, and how often it is looked at.
const MENU_LIMIT: Duration = Duration::from_secs(30);
const MENU_LOOK: Duration = Duration::from_millis(200);

/// Places the framework's parts in the running game, or says why it cannot (`crate::attach`).
pub(crate) type Place = fn() -> Result<(), String>;
static PLACE: OnceLock<Place> = OnceLock::new();
/// The running game could not do it once: later joins restart it.
static FAILED_HERE: AtomicBool = AtomicBool::new(false);
/// What the game said about a join until now.
static OFFER: Mutex<Offer> = Mutex::new(Offer::new());

/// How the parts are placed, said once.
pub(super) fn place_with(place: Place) {
    let _ = PLACE.set(place);
}

/// Why a server cannot be joined from single player without a restart now; none when it can.
pub(super) fn why_not() -> Option<&'static str> {
    let before = ready::before(FAILED_HERE.load(Ordering::Acquire));
    let mut offer = OFFER.lock().unwrap_or_else(PoisonError::into_inner);
    offer.why_not(before, Instant::now())
}

/// The launcher's order to join `to`, on its line's own thread: nothing of the frame's lock is held.
pub(super) fn start(to: SwitchTo) {
    tracing::info!("join in place: to {} ({})", to.name, to.address);
    if !menu_closed(&to) {
        let why = "Close the game's menu, then join again.";
        poll::tell(to.id, REFUSED, Some(why.into()));
        return;
    }
    saves::hold_back();
    cover::draw(cover::entering(&to.name));
    let began = Instant::now();
    let place = PLACE.get().ok_or("nothing to place".to_owned());
    let placed = place.and_then(|place| place());
    let now = Instant::now();
    let mut entering = Entering::new(to, now);
    match placed {
        Ok(()) => tracing::info!(
            "join in place: the framework is in the game ({} ms)",
            (now - began).as_millis()
        ),
        Err(why) => entering.go_back(Why::Game(why), now),
    }
    *switching() = Some(Way::Enter(Box::new(entering)));
}

/// Wait for the player to close the game's own menu, which pauses the game: whether it is closed.
fn menu_closed(to: &SwitchTo) -> bool {
    let began = Instant::now();
    while ready::menu_open() {
        if began.elapsed() >= MENU_LIMIT {
            crate::pages::notice::hide_hold();
            return false;
        }
        let words = format!("Close the game's menu to join {}", to.name);
        crate::pages::notice::show_hold(&words, None);
        std::thread::sleep(MENU_LOOK);
    }
    crate::pages::notice::hide_hold();
    true
}

/// On the launcher's line, now and then: a join whose frames do not come is given up, and its cover taken
/// down, from here.
pub(super) fn watch() {
    let mut guard = switching();
    let Some(Way::Enter(entering)) = guard.as_mut() else {
        return;
    };
    let now = Instant::now();
    if !entering.has_no_frames(now) {
        return;
    }
    match entering.given_up(now) {
        None => entering.go_back(Why::Game("the framework's frames do not come".into()), now),
        Some(true) => {
            cover::undraw();
            *guard = None;
        }
        Some(false) => {}
    }
}

/// The framework's frame failed too often and is off for good, while the story still runs: it goes on
/// without ROME VI, and a join under way is given up ([`watch`]). From the frame driver, after the frame.
pub(super) fn frames_ended() {
    FAILED_HERE.store(true, Ordering::Release);
    if let Some(Way::Enter(entering)) = switching().as_mut() {
        entering.frames_ended();
    }
}

/// In a game that came from single player the player's own story is in the save folder: every job of the
/// saves' queue is told in the log, by its kind (`romevi_game::saves::queue`).
pub(super) fn tell_saves() {
    if !crate::platform::host::joined_here() {
        return;
    }
    for (kind, count) in saves::queue::news() {
        tracing::info!("saves: {count} of kind {kind:#x} asked for");
    }
}
