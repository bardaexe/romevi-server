// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The overlay in the game: the player's own overlay (friends, messages, servers, settings),
//! which slides down from the top of the screen when they press its key (Home).
//!
//! It is drawn by a host of its own that the launcher starts and answers
//! ([`romevi_nui::social`]); what it shows does not pass through here. The game's part is small:
//!
//! - when it is open ([`rule`]), from each input poll ([`poll`]), which comes before the pages, the
//!   in-game functions and the game hear of a key;
//! - while it is open, the player's input as words for its host ([`hands`], [`pad`]), and for
//!   everything else a poll with nothing held;
//! - until its page has drawn, its place in the frame ([`opening()`]), with what it waits for or why
//!   it failed;
//! - as the cover of a switch between servers goes up it closes, and may be opened again under it;
//! - its picture for each frame ([`shown`]), drawn over all else by `crate::pages::compose`;
//! - its links and settings, asked of the launcher ([`link`]).
//!
//! **Nothing of a server's knows of it.** No order, function or event names it, the session is not
//! told, and a server's page that has the focus keeps it: it gets no input meanwhile, as when the
//! player is in another window. Only the framework's own drawing, input export and attach use
//! this module (a test holds that).

mod club;
mod desk;
mod hands;
mod link;
mod opening;
mod overlay;
mod pad;
mod rule;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use romevi_nui::social::ipc::Cursor;

use club::Social;
pub(in crate::pages) use desk::{Desk, Windows};
pub(in crate::pages) use hands::{Hands, Poll};
pub(in crate::pages) use opening::over;
pub(crate) use opening::{Opening, State, Why};

use super::dui::Memory;
use super::host::Input;

use super::host::Pad;

/// Who a poll's input is for.
#[derive(Debug, PartialEq)]
pub(crate) enum Share {
    /// The overlay's alone; it wants this cursor.
    Overlay(Cursor),
    /// The pages', the in-game functions' and the game's, as if the overlay were not there.
    Rest {
        /// The poll's keys without the ones the overlay took; none when it took none.
        keys: Option<Vec<u32>>,
        /// The game gets no keys although nothing else has them: one the overlay took is held.
        withheld: bool,
    },
}

/// What every frame shows of it while a test says so, without a launcher or a host.
#[cfg(test)]
pub(crate) static SHOWN_IN_TESTS: Mutex<Option<Shown>> = Mutex::new(None);

/// What a frame shows of it.
#[derive(Clone)]
pub(crate) struct Shown {
    pub(crate) picture: Arc<Memory>,
    /// Which of its host's pictures: of the open overlay, full or compact, or of the closed one's
    /// toasts.
    pub(crate) of: u32,
    /// A newer picture may be taken. Not while it slides up: the page draws for the closed
    /// overlay by then.
    pub(crate) fresh: bool,
    /// How much of it is on the screen, from the top, from 0 to 1.
    pub(crate) share: f32,
    /// How much of its page is there, from 0 to 1: it fades in over its place ([`opening()`]).
    pub(crate) over: f32,
    /// The player wants no motion.
    pub(crate) still: bool,
}

static SOCIAL: Social = Social::new();

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// At attach: ask the launcher for the player's overlay, for the whole game run. Not in a safe
/// start, which draws nothing over the game.
pub(crate) fn start() {
    if crate::platform::settings::drawing_layer() {
        super::compose::warm();
        link::start(&SOCIAL);
    }
}

/// The game has no launcher yet, or none any more: the player's key opens the overlay all the same, and
/// says so to whoever waits with [`wanted_within`], who starts one.
pub(crate) fn wait_for_a_launcher() {
    if crate::platform::settings::drawing_layer() {
        SOCIAL.without_a_launcher();
    }
}

/// Wait `time`, less when the player presses the overlay's key: whether they want it now.
pub(crate) fn wanted_within(time: std::time::Duration) -> bool {
    SOCIAL.rest(time);
    SOCIAL.asked().start
}

/// An opening has failed with `why` for the player; nothing without one.
pub(crate) fn cannot_open(why: &str) {
    SOCIAL.troubled(why.to_owned());
}

/// The runtime's input poll, before anyone else hears of it: who it is for.
///
/// # Safety
/// As [`super::host::input`].
pub(crate) unsafe fn poll(input: *const Input) -> Share {
    // SAFETY: the caller's contract.
    let Some(poll) = (unsafe { read(input) }) else {
        return Share::rest();
    };
    let now = Instant::now();
    SOCIAL.cover(crate::platform::join::covered(), now);
    SOCIAL.poll(&poll, now, &Windows)
}

/// What the runtime's poll holds, the pad's with it.
///
/// # Safety
/// As [`super::host::input`]; the keys are the caller's, for as long as the poll is.
pub(in crate::pages) unsafe fn read<'a>(input: *const Input) -> Option<Poll<'a>> {
    // SAFETY: the caller's contract.
    let (read, keys) = unsafe { super::host::keys_of(input) }?;
    let pad = if read.size as usize >= std::mem::size_of::<Input>() + std::mem::size_of::<Pad>() {
        // SAFETY: a runtime that says this size put the pad there, right after the poll.
        unsafe { input.add(1).cast::<Pad>().read() }
    } else {
        Pad::default()
    };
    Some(Poll {
        keys,
        front: read.flags == 0,
        pointer: (read.x, read.y),
        size: (read.width, read.height),
        wheel: read.wheel,
        pad,
    })
}

/// What this frame shows of it; none (and no work) while it is closed and has no toast.
pub(crate) fn shown() -> Option<Shown> {
    #[cfg(test)]
    if let Some(shown) = lock(&SHOWN_IN_TESTS).clone() {
        return Some(shown);
    }
    SOCIAL.shown(Instant::now(), crate::platform::join::hides_ui())
}

/// The game presents a frame, a generated one or its own: said to a host that wants to hear of them.
pub(crate) fn presented() {
    SOCIAL.presented();
}

/// Its place at `now` until its page covers it, or why it did not open; none (and no work) else.
pub(crate) fn opening(now: Instant) -> Option<Opening> {
    SOCIAL.opening(now)
}

/// Its notice at `now`, drawn by the framework: a new message while its host does not run to say
/// so itself.
pub(crate) fn notice(now: Instant) -> Option<[String; 2]> {
    SOCIAL.notice(now)
}

impl Share {
    fn rest() -> Self {
        Share::Rest {
            keys: None,
            withheld: false,
        }
    }
}
