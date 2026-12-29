// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A join from single player as the frame walks it, and how it ends: on the server, back in the story, or
//! with a restart of the game.

use std::sync::MutexGuard;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use romevi_game::saves;

use crate::frame::away::words;
use crate::game::Game;
use crate::pages::card;
use crate::platform::launcher::SwitchTo;
use crate::platform::session;
use crate::platform::target::{self, Target};
use crate::world::sky;

use super::super::machine::FAILED;
use super::super::still::Still;
use super::super::weapons::Weapons;
use super::super::{RESTART_WAIT, Way, cover, poll};
use super::live::Live;
use super::machine::{Progress, Stage, Walk, Why};
use super::ready::{Control, Now};
use super::{FAILED_HERE, REFUSED};

/// How long the player has the reason before them before the cover comes down.
const READ_FOR: Duration = Duration::from_secs(4);
/// How long a join that needs a restart after all waits under its cover for the launcher's order of it.
/// Without one the launcher asks the player first, and they see their story and its question.
const ORDERED_WITHIN: Duration = Duration::from_secs(4);
/// What the launcher is told of a join the player gave up.
const CANCELLED: &str = "You cancelled the join.";

/// A join from single player under way.
pub(in crate::frame::switch) struct Entering {
    walk: Walk,
    control: Control,
    /// What the game last said while it was asked whether the story can be left.
    asked: Now,
    still: Still,
    /// The cover is on its way down.
    lowered: bool,
    weapons: Weapons,
    /// The framework's frames ended for good.
    frames_ended: bool,
    over: Option<Over>,
}

/// It did not come about.
enum Over {
    /// The story goes on once the cover is down, at the latest at this time.
    Back { until: Instant },
    /// The story is over: the launcher restarts the game, else it closes for this reason.
    Lost { since: Instant, reason: String },
}

/// What the frame does after a step.
pub(in crate::frame::switch) enum After {
    /// The join goes on; whether the rest of the frame runs.
    Under { rest: bool },
    /// It is over: on the server (the rest of the frame runs), or back in the story.
    Ended { online: bool },
    /// The launcher did not restart the game: it closes, for this reason.
    Close(String),
}

impl After {
    /// Carry it out, with the switch's lock (`held`): whether the rest of the frame runs.
    pub(in crate::frame::switch) fn carry_out(self, mut held: MutexGuard<'_, Option<Way>>) -> bool {
        match self {
            After::Under { rest } => rest,
            After::Ended { online } => {
                *held = None;
                online
            }
            After::Close(reason) => {
                // The launcher's line takes the lock too.
                drop(held);
                crate::platform::fatal::offline(&reason)
            }
        }
    }
}

impl Entering {
    pub(super) fn new(to: SwitchTo, now: Instant) -> Self {
        Self {
            walk: Walk::new(to, now),
            control: Control::default(),
            asked: Now::default(),
            still: Still::default(),
            lowered: false,
            weapons: Weapons::default(),
            frames_ended: false,
            over: None,
        }
    }

    /// One frame at `now`, inside the framework's script thread.
    pub(in crate::frame::switch) fn frame(&mut self, game: &Game, now: Instant) -> After {
        match &self.over {
            Some(Over::Back { until }) if now >= *until && !super::restarts_now() => {
                return self.back_down(game);
            }
            Some(Over::Lost { since, reason })
                if poll::launcher_gone()
                    || now.saturating_duration_since(*since) >= RESTART_WAIT =>
            {
                return After::Close(reason.clone());
            }
            Some(_) => return After::Under { rest: false },
            None => {}
        }
        let name = self.walk.to.name.clone();
        let mut live = Live {
            game,
            control: &mut self.control,
            asked: &mut self.asked,
            still: &mut self.still,
            name: &name,
            weapons: &mut self.weapons,
        };
        match self.walk.step(&mut live, now) {
            Progress::Going => After::Under {
                rest: self.walk.runs(Stage::Arrive),
            },
            Progress::Done => {
                tracing::info!(
                    "join in place: on {} now (session {})",
                    self.walk.to.name,
                    session::generation()
                );
                After::Ended { online: true }
            }
            Progress::Back(why) => {
                self.go_back(why, now);
                After::Under { rest: false }
            }
            Progress::Lost(reason) => {
                tracing::warn!("join in place: the launcher restarts the game: {reason}");
                poll::tell(self.walk.to.id, FAILED, Some(reason.clone()));
                cover::text(cover::restarting(&self.walk.to.name));
                self.over = Some(Over::Lost { since: now, reason });
                After::Under { rest: false }
            }
        }
    }

    /// The join does not come about, and the player's story was not touched: it goes on, its saves go
    /// through again, and the player reads why, or the launcher restarts the game.
    pub(super) fn go_back(&mut self, why: Why, now: Instant) {
        if let Some(session) = session::take() {
            session.leave();
        }
        crate::pages::notice::hide_hold();
        card::hide();
        target::switch_to(Target::default());
        saves::let_through();
        let id = self.walk.to.id;
        let stays = match why {
            Why::Player(words) => {
                tracing::info!("join in place: the story goes on: {words}");
                cover::make_way_for_a_card();
                card::show(words::story_goes_on(&words));
                poll::tell(id, REFUSED, Some(words));
                READ_FOR
            }
            Why::Cancelled => {
                tracing::info!("join in place: the player gave it up");
                poll::tell(id, REFUSED, Some(CANCELLED.into()));
                Duration::ZERO
            }
            Why::Game(reason) => {
                tracing::warn!("join in place: not in this game run, by a restart: {reason}");
                FAILED_HERE.store(true, Ordering::Release);
                cover::text(cover::restarting(&self.walk.to.name));
                poll::tell(id, FAILED, Some(reason));
                ORDERED_WITHIN
            }
        };
        self.over = Some(Over::Back { until: now + stays });
    }

    /// The framework's frames ended for good: the launcher's line sees to the rest ([`super::watch`]).
    pub(super) fn frames_ended(&mut self) {
        self.frames_ended = true;
    }

    /// No frame of the framework's comes at `now`, or none has come for too long ([`super::watch`]).
    pub(super) fn has_no_frames(&self, now: Instant) -> bool {
        self.frames_ended || self.walk.never_ran(now)
    }

    /// Whether it is given up, and whether its cover has been up for long enough at `now`.
    pub(super) fn given_up(&self, now: Instant) -> Option<bool> {
        match self.over.as_ref()? {
            Over::Back { until } => Some(now >= *until && !super::restarts_now()),
            Over::Lost { .. } => Some(false),
        }
    }

    /// The camera comes down onto the player where the join found them; over once it is there.
    fn back_down(&mut self, game: &Game) -> After {
        if !self.lowered {
            self.lowered = true;
            self.still.let_go(game);
            cover::lower(game);
        }
        if sky::runs() {
            After::Under { rest: false }
        } else {
            After::Ended { online: false }
        }
    }
}
