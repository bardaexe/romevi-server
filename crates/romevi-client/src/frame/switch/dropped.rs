// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Not on the server any more (the connection did not come back, a kick, a ban, a join that failed): the
//! camera is over the sky, and a card (`crate::pages::card`) says why and what the player can do. They
//! have all the time they want. A game that never was on the server can try again at once; else they
//! leave: back to single player by a restart that is the launcher's to carry out ([`super::leaving`]),
//! which the game asks for (`server-lost`) and the launcher orders on the switch's line, or, in a game
//! ROME VI started itself, the game closes and the launcher says why as well.
//!
//! Where no card can be seen or answered (a safe start draws nothing over the game) the game leaves by
//! itself after [`READ_FOR`].

use std::sync::MutexGuard;
use std::time::{Duration, Instant};

use crate::frame::away::words;
use crate::game::Game;
use crate::pages::card::{self, Answer};
use crate::platform::recorder::{self, Reason};
use crate::platform::session::{self, Session};
use crate::platform::{fatal, join};

use super::machine::Stage;
use super::{RESTART_WAIT, Way, cover, poll, switching};

/// How long the game stays when the player cannot be asked.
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

/// A game that is not on its server any more.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Dropped {
    /// For the player.
    reason: String,
    began: Instant,
    /// The launcher can take the game home: it runs as a mod in the player's own game.
    goes_home: bool,
    /// Since when it leaves.
    leaves: Option<Instant>,
    asked: Asked,
    /// The launcher's order, by its number.
    order: Option<u64>,
    told: bool,
}

/// What one frame knows of the player and the launcher.
#[derive(Clone, Copy, Debug)]
struct Facts {
    answer: Option<Answer>,
    /// The card can be seen and answered.
    works: bool,
    /// The launcher stopped answering.
    gone: bool,
}

/// What this frame does for it.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    Wait,
    /// Another session tries to join.
    Again,
    /// The game leaves from now on: the card goes.
    Leave,
    /// The launcher hears that the cover is up, for this order: it closes the game.
    TellCovered(u64),
    /// The launcher does not take the game home: it closes on its own, for this reason.
    Close(String),
}

impl Step {
    /// Carry it out, with the switch's lock (`held`) let go first: the launcher's line takes it
    /// too. Whether the rest of the frame runs.
    pub(super) fn carry_out(self, game: &Game, mut held: MutexGuard<'_, Option<Way>>) -> bool {
        if self == Step::Again {
            *held = None;
        }
        drop(held);
        match self {
            Step::Wait => {}
            Step::Again => join_again(game),
            Step::Leave => going_home(),
            Step::TellCovered(id) => {
                if let Some(told) = Stage::Cover.told() {
                    poll::tell(id, told, None);
                }
            }
            Step::Close(reason) => fatal::offline(&reason),
        }
        false
    }
}

/// Another session tries to join the same server, which the one before never was on. Under the loading
/// screen the game started with, that one's hold goes on; else the cover comes down as after a switch.
fn join_again(game: &Game) {
    card::hide();
    if join::loading() {
        cover::text(cover::again());
    } else {
        cover::raise(game, cover::again());
        crate::frame::join_hold::arm_for_switch(Instant::now());
    }
    let generation = session::replace(Session::start());
    tracing::info!("the player tries again: session {generation}");
}

/// The card was answered: the cover says what comes.
fn going_home() {
    card::hide();
    cover::draw(cover::leaving());
}

/// The game is not on its server any more, for good, for `reason`: the player reads why and says what
/// comes next. From the game's main thread.
pub(crate) fn drop_from_server(game: &Game, session: &Session, reason: &str) {
    let dropped = off(game, session, reason);
    let card = if session.has_entered() {
        words::left(reason, false)
    } else {
        words::not_joined(reason)
    };
    card::show(card);
    *switching() = Some(Way::Dropped(dropped));
}

/// The player left the server they lost the connection to, for `reason`.
pub(crate) fn leave_server(game: &Game, session: &Session, reason: &str) {
    let mut dropped = off(game, session, reason);
    dropped.leaves = Some(dropped.began);
    going_home();
    *switching() = Some(Way::Dropped(dropped));
}

/// End `session` and cover the world. Without a launcher the game closes: nobody could take it anywhere.
fn off(game: &Game, session: &Session, reason: &str) -> Dropped {
    if poll::launcher_gone() {
        fatal::offline(reason);
    }
    tracing::error!("not on the server any more: {reason}");
    recorder::write_in_background(Reason::SessionEnd);
    session.leave();
    if join::loading() {
        // The card says it all.
        crate::pages::notice::uncover();
    } else {
        cover::for_a_card(game);
    }
    let goes_home = crate::platform::host::other_runtime().is_some();
    Dropped::new(reason.to_owned(), goes_home, Instant::now())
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
    pub(super) fn new(reason: String, goes_home: bool, now: Instant) -> Self {
        Self {
            reason,
            began: now,
            goes_home,
            leaves: None,
            asked: Asked::NotYet,
            order: None,
            told: false,
        }
    }

    /// The reason to tell the launcher, once, when the game leaves and the launcher is to take it home.
    pub(super) fn take_question(&mut self) -> Option<String> {
        let asks = self.asked == Asked::NotYet && self.goes_home && self.leaves.is_some();
        asks.then(|| {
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

    /// This frame, with what the launcher ordered and the player answered.
    pub(super) fn frame(&mut self, now: Instant) -> Step {
        if let Some(order) = poll::take() {
            self.ordered(order.id());
        }
        let facts = Facts {
            answer: card::answer(),
            works: card::works(now),
            gone: poll::launcher_gone(),
        };
        self.step(facts, now)
    }

    /// One frame at `now`.
    fn step(&mut self, facts: Facts, now: Instant) -> Step {
        let Some(leaves) = self.leaves else {
            return self.asks(facts, now);
        };
        let waited = now.saturating_duration_since(leaves);
        let alone = !self.goes_home || facts.gone || self.asked == Asked::Refused;
        if alone || waited >= RESTART_WAIT {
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

    /// The card is up: whether the player has answered it, in the launcher or its overlay too (an
    /// order), or cannot.
    fn asks(&mut self, facts: Facts, now: Instant) -> Step {
        if facts.answer == Some(Answer::TryAgain) && self.order.is_none() {
            return Step::Again;
        }
        let waited = now.saturating_duration_since(self.began);
        let unseen = !facts.works && waited >= READ_FOR;
        if facts.answer.is_none() && self.order.is_none() && !unseen {
            return Step::Wait;
        }
        self.leaves = Some(now);
        Step::Leave
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHY: &str = "You were removed from this server: Spamming the chat";
    /// The card is up and the player reads.
    const READS: Facts = Facts {
        answer: None,
        works: true,
        gone: false,
    };
    const LEAVES: Facts = Facts {
        answer: Some(Answer::Leave),
        ..READS
    };

    fn dropped(goes_home: bool, now: Instant) -> Dropped {
        Dropped::new(WHY.into(), goes_home, now)
    }

    #[test]
    fn the_player_has_all_the_time_they_want_to_read_why() {
        let start = Instant::now();
        let mut dropped = dropped(true, start);
        for minutes in [0, 1, 60] {
            let now = start + Duration::from_secs(minutes * 60);
            assert_eq!(dropped.step(READS, now), Step::Wait);
            assert_eq!(
                dropped.take_question(),
                None,
                "the launcher is not asked yet"
            );
        }
    }

    #[test]
    fn who_leaves_goes_home_by_the_launcher_s_restart() {
        let start = Instant::now();
        let mut dropped = dropped(true, start);
        assert_eq!(dropped.step(LEAVES, start), Step::Leave);
        assert_eq!(dropped.take_question().as_deref(), Some(WHY));
        assert_eq!(dropped.take_question(), None);
        dropped.answered(true);
        assert_eq!(dropped.step(READS, start), Step::Wait);
        dropped.ordered(7);
        assert_eq!(dropped.step(READS, start), Step::TellCovered(7));
        assert_eq!(dropped.step(READS, start), Step::Wait);
        // It was told, and did nothing.
        let given_up = dropped.step(READS, start + RESTART_WAIT);
        assert_eq!(given_up, Step::Close(WHY.into()));
    }

    #[test]
    fn without_a_launcher_that_takes_it_home_the_game_closes_once_the_player_leaves() {
        let start = Instant::now();
        let closes = Step::Close(WHY.to_owned());
        // ROME VI's own game: the launcher says why again.
        let mut own = dropped(false, start);
        assert_eq!(own.step(READS, start + READ_FOR), Step::Wait);
        assert_eq!(own.step(LEAVES, start), Step::Leave);
        assert_eq!(own.take_question(), None);
        assert_eq!(own.step(READS, start), closes);
        let mut refused = dropped(true, start);
        refused.step(LEAVES, start);
        refused.answered(false);
        assert_eq!(refused.step(READS, start), closes);
        let mut gone = dropped(true, start);
        let nobody = Facts {
            gone: true,
            ..READS
        };
        assert_eq!(gone.step(nobody, start), Step::Wait, "still to be read");
        gone.step(LEAVES, start);
        assert_eq!(gone.step(nobody, start), closes);
    }

    #[test]
    fn a_choice_in_the_launcher_is_an_answer_too() {
        let start = Instant::now();
        let mut dropped = dropped(true, start);
        dropped.ordered(9);
        assert_eq!(dropped.step(READS, start), Step::Leave);
        assert_eq!(dropped.step(READS, start), Step::TellCovered(9));
    }

    #[test]
    fn a_player_who_cannot_be_asked_does_not_stay_for_ever() {
        let start = Instant::now();
        let mut dropped = dropped(true, start);
        let unseen = Facts {
            works: false,
            ..READS
        };
        assert_eq!(dropped.step(unseen, start), Step::Wait);
        assert_eq!(dropped.step(unseen, start + READ_FOR), Step::Leave);
    }

    #[test]
    fn trying_again_ends_it() {
        let start = Instant::now();
        let again = Facts {
            answer: Some(Answer::TryAgain),
            ..READS
        };
        assert_eq!(dropped(true, start).step(again, start), Step::Again);
    }
}
