// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the framework itself says to the player, over whatever is on the screen: that the connection is
//! lost and tried again, or that they are not on the server any more, why, and what they can do
//! (`crate::frame::away`, `crate::frame::switch`). It is drawn without the pages' host and answered with
//! the mouse, the keyboard or the controller, also under a loading screen, where nothing of a server's is
//! drawn or asked.
//!
//! [`table`] holds what is said and what the player does with it, [`rule`] what their keys mean,
//! [`draw`] where everything goes and [`paint`] its words, in the look of the player's own overlay
//! (`crate::pages::opening`). That overlay opens over it.

mod draw;
mod paint;
mod rule;
mod table;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use romevi_nui::social::ipc::Cursor;

use super::host::Input;
use super::notice::Panel;
use super::social::{Desk, Windows, read};
use table::Table;

pub(in crate::pages) use draw::{lay_out, room};
pub(in crate::pages) use paint::Words;
pub(in crate::pages) use table::View;

/// What the player can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    TryAgain,
    Leave,
    /// The join is given up, and the story goes on.
    Cancel,
}

impl Answer {
    fn words(self) -> &'static str {
        match self {
            Answer::TryAgain => "Try again",
            Answer::Leave => "Leave",
            Answer::Cancel => "Cancel",
        }
    }
}

/// How it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// One small line at the top; the game goes on under it.
    Strip,
    /// A panel in the middle.
    Middle,
}

/// Something to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Card {
    pub(crate) place: Place,
    pub(crate) heading: String,
    pub(crate) note: String,
    /// What the player can answer, in the order of the buttons.
    pub(crate) answers: Vec<Answer>,
    /// The first button is chosen from the start; else the player chooses one before they can press it.
    pub(crate) ready: bool,
}

static TABLE: Mutex<Table> = Mutex::new(Table::new());

fn table() -> MutexGuard<'static, Table> {
    TABLE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Say `card` from now on. Called again with other words it changes them where it is.
pub(crate) fn show(card: Card) {
    let mut table = table();
    if !table.says(&card) {
        table.show(card, Windows.still(), Instant::now());
    }
}

/// There is nothing more to say.
pub(crate) fn hide() {
    table().hide(Instant::now());
}

/// What the player answered, once.
pub(crate) fn answer() -> Option<Answer> {
    table().take_answer()
}

/// Whether the player can see it and answer at `now`: it is being drawn, and the runtime asks for their
/// input. Not in a safe start, which draws nothing over the game.
pub(crate) fn works(now: Instant) -> bool {
    table().works(now)
}

/// Whether a panel in the middle is up: nothing else of the framework's is said there.
pub(super) fn has_the_middle() -> bool {
    table().has_the_middle()
}

/// What this frame shows of it at `now`; none (and no work) while there is nothing to say.
pub(super) fn shown(now: Instant) -> Option<View> {
    table().view(now)
}

/// It was drawn at `now`, its buttons at `places` of the frame.
pub(super) fn drawn(places: Vec<Panel>, now: Instant) {
    table().drawn(places, now);
}

/// The runtime's input poll, after the player's own overlay had it (`mine`: that did not take it): the
/// cursor to show while a card has the input, none when it is everyone else's.
///
/// # Safety
/// As [`super::host::input`].
pub(crate) unsafe fn poll(input: *const Input, mine: bool) -> Option<Cursor> {
    // SAFETY: the caller's contract.
    let poll = unsafe { read(input) }?;
    table().poll(&poll, mine, Instant::now(), &Windows)
}
