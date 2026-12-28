// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Dropped from the server (the connection did not come back, a kick, a ban, a join that failed)
//! in a game another launcher started: the player goes back to single player as when they leave
//! ([`super::leaving`]), by a restart that is the launcher's to carry out. Here it is the game that
//! asks for it (`server-lost`); the launcher's order to leave comes on the switch's line. The
//! cover says why, and stays long enough to be read.

use std::sync::MutexGuard;
use std::time::{Duration, Instant};

use crate::game::Game;
use crate::platform::fatal;
use crate::platform::recorder::{self, Reason};
use crate::platform::session::Session;

use super::machine::Stage;
use super::{RESTART_WAIT, Way, cover, poll, switching};

/// How long the player has the reason before them at least, before the game closes for its
/// restart. The launcher waits 5 s for the word that the cover is up.
const READ_FOR: Duration = Duration::from_secs(4);

/// How far the launcher was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    NotYet,
    /// The question is on its way, or was taken: its order comes.
    Yes,
    /// The launcher does not take the game home (an older one, or it is gone).
    Refused,
}

/// A game on its way out of its server.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Dropped {
    /// For the player.
    reason: String,
    began: Instant,
    asked: Asked,
    /// The launcher's order, by its number.
    order: Option<u64>,
    told: bool,
}

/// What this frame does for it.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    Wait,
    /// The launcher hears that the cover is up, for this order: it closes the game.
    TellCovered(u64),
    /// The launcher does not take the game home: it closes on its own, for this reason.
    Close(String),
}

impl Step {
    /// Carry it out, with the switch's lock (`held`) let go first: the launcher's line takes it
    /// too.
    pub(super) fn carry_out(self, held: MutexGuard<'_, Option<Way>>) {
        drop(held);
        match self {
            Step::Wait => {}
            Step::TellCovered(id) => {
                if let Some(told) = Stage::Cover.told() {
                    poll::tell(id, told, None);
                }
            }
            Step::Close(reason) => fatal::offline(&reason),
        }
    }
}

/// The game is not on its server any more, for good: it goes back to single player when it runs as a
/// mod in the player's own game, with `reason` on the cover, and else closes, the launcher showing
/// why. From the game's main thread.
pub(crate) fn drop_from_server(game: &Game, session: &Session, reason: &str) {
    if crate::platform::host::other_runtime().is_none() || poll::launcher_gone() {
        fatal::offline(reason);
    }
    tracing::error!("not on the server any more, back to single player: {reason}");
    recorder::write_in_background(Reason::SessionEnd);
    session.leave();
    crate::pages::notice::hide();
    cover::raise_to_end(game, cover::dropped(reason));
    *switching() = Some(Way::Dropped(Dropped::new(
        reason.to_owned(),
        Instant::now(),
    )));
}

/// Whether the launcher's order is waited for by a game that was dropped.
pub(super) fn waits_for_an_order() -> bool {
    matches!(switching().as_ref(), Some(Way::Dropped(_)))
}

/// Look at the game that was dropped, if there is one.
pub(super) fn with_dropped<Answer>(look: impl FnOnce(&mut Dropped) -> Answer) -> Option<Answer> {
    match switching().as_mut() {
        Some(Way::Dropped(dropped)) => Some(look(dropped)),
        _ => None,
    }
}

impl Dropped {
    pub(super) fn new(reason: String, now: Instant) -> Self {
        Self {
            reason,
            began: now,
            asked: Asked::NotYet,
            order: None,
            told: false,
        }
    }

    /// The reason to tell the launcher, once.
    pub(super) fn take_question(&mut self) -> Option<String> {
        (self.asked == Asked::NotYet).then(|| {
            self.asked = Asked::Yes;
            self.reason.clone()
        })
    }

    /// The launcher answered the question.
    pub(super) fn answered(&mut self, taken: bool) {
        self.asked = if taken { Asked::Yes } else { Asked::Refused };
    }

    /// The launcher's order `id` came: home, or to a server the player chose meanwhile. Both are
    /// its restart.
    fn ordered(&mut self, id: u64) {
        self.order = Some(id);
    }

    /// This frame, with what the launcher ordered.
    pub(super) fn frame(&mut self, now: Instant) -> Step {
        if let Some(order) = poll::take() {
            self.ordered(order.id());
        }
        self.step(poll::launcher_gone(), now)
    }

    /// One frame at `now`; `gone`: the launcher stopped answering.
    fn step(&mut self, gone: bool, now: Instant) -> Step {
        let waited = now.saturating_duration_since(self.began);
        if waited < READ_FOR {
            return Step::Wait;
        }
        if gone || self.asked == Asked::Refused || waited >= READ_FOR + RESTART_WAIT {
            return Step::Close(self.reason.clone());
        }
        match self.order {
            Some(id) if !self.told => {
                self.told = true;
                Step::TellCovered(id)
            }
            _ => Step::Wait,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHY: &str = "You were removed from this server: Spamming the chat";

    #[test]
    fn the_launcher_is_told_why_once_and_restarts_it_after_the_reason_was_read() {
        let start = Instant::now();
        let mut dropped = Dropped::new(WHY.into(), start);
        assert_eq!(dropped.take_question().as_deref(), Some(WHY));
        assert_eq!(dropped.take_question(), None);
        dropped.answered(true);
        dropped.ordered(7);
        assert_eq!(dropped.step(false, start), Step::Wait);
        let read = start + READ_FOR;
        assert_eq!(dropped.step(false, read), Step::TellCovered(7));
        assert_eq!(dropped.step(false, read), Step::Wait);
        // It was told, and did nothing.
        let given_up = dropped.step(false, read + RESTART_WAIT);
        assert_eq!(given_up, Step::Close(WHY.into()));
    }

    #[test]
    fn a_launcher_that_cannot_take_it_home_lets_the_player_read_why_first() {
        let start = Instant::now();
        let mut refused = Dropped::new(WHY.into(), start);
        refused.answered(false);
        assert_eq!(refused.step(false, start), Step::Wait);
        let closes = Step::Close(WHY.to_owned());
        assert_eq!(refused.step(false, start + READ_FOR), closes);
        let mut gone = Dropped::new(WHY.into(), start);
        assert_eq!(gone.step(true, start), Step::Wait);
        assert_eq!(gone.step(true, start + READ_FOR), closes);
    }
}
