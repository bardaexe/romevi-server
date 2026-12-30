// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The stages of a join from single player, in order, as a rule alone. The player's story is left as it
//! is up to [`Stage::Story`]: whatever fails before it, the player is back in it. From there on only a
//! restart of the game helps.

use std::time::{Duration, Instant};

use crate::platform::launcher::SwitchTo;

/// The stages, once the framework's parts are in the running game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Stage {
    /// The framework's script thread runs, and the player is in control in the world.
    Ready,
    /// The camera pulled out, and the game's loading screen is up.
    Cover,
    /// The session made, and the server let the player in; the saves are proven to be held back.
    Join,
    /// The point of no return: the story is ended from here on, and the player is made plain:
    /// their own weapons go.
    Story,
    /// The server's spawn, under the cover, then the cover down.
    Arrive,
}

/// How long the player may take to be in control: a death, a fall and a short scene are waited out.
const READY_LIMIT: Duration = Duration::from_secs(60);
/// How long the framework's first frame may take, its script thread's start included.
const FIRST_FRAME_LIMIT: Duration = Duration::from_secs(15);
/// How long the camera and the game's loading screen may take, and a save that is being written.
const COVER_LIMIT: Duration = Duration::from_secs(20);
/// How long the join may take, as a switch's: the launcher signs in and the server answers.
const JOIN_LIMIT: Duration = Duration::from_secs(75);
/// How long the player's weapons may take to go; they give up sooner themselves (`weapons.rs`).
const STORY_LIMIT: Duration = Duration::from_secs(10);
/// How long the arrival may take, as a switch's.
const ARRIVE_LIMIT: Duration = Duration::from_secs(90);

impl Stage {
    pub(crate) const ALL: [Stage; 5] = [
        Stage::Ready,
        Stage::Cover,
        Stage::Join,
        Stage::Story,
        Stage::Arrive,
    ];

    /// The stage's name, in the log and in a failure's reason.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Stage::Ready => "ready",
            Stage::Cover => "cover",
            Stage::Join => "join",
            Stage::Story => "story",
            Stage::Arrive => "arrive",
        }
    }

    /// The longest the stage may wait for its fact.
    pub(crate) fn limit(self) -> Duration {
        match self {
            Stage::Ready => READY_LIMIT,
            Stage::Cover => COVER_LIMIT,
            Stage::Join => JOIN_LIMIT,
            Stage::Story => STORY_LIMIT,
            Stage::Arrive => ARRIVE_LIMIT,
        }
    }

    /// What the launcher is told when the stage is done (`switch-state`). `cleared` before the join
    /// begins, as for a switch: a server's queue is waited for from there without a limit.
    pub(crate) fn told(self) -> &'static [&'static str] {
        match self {
            Stage::Ready => &[],
            Stage::Cover => &["covered", "left", "cleared"],
            Stage::Join => &["joining"],
            Stage::Story => &[],
            Stage::Arrive => &["done"],
        }
    }

    /// Whether the player's story is not theirs any more once this stage has begun.
    pub(crate) fn is_past_the_story(self) -> bool {
        self >= Stage::Story
    }

    fn next(self) -> Option<Stage> {
        let at = Stage::ALL.iter().position(|&stage| stage == self)?;
        Stage::ALL.get(at + 1).copied()
    }
}

/// Why a stage is not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    /// Something the player can wait for or change (a scene, the server's own no): words for them. A
    /// restart would not help.
    Player(String),
    /// The running game cannot do it: a restart can. Words for the log.
    Game(String),
    /// The player gave the join up.
    Cancelled,
}

/// What a stage's fact says this frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fact {
    Waiting,
    /// Waiting on the server's own time (a queue, a check): the limit counts from the end of it.
    Held,
    Done,
    Failed(Why),
}

/// What the stages do and see: the game, the session and the launcher.
pub(crate) trait Steps {
    /// Start `stage`, once.
    fn begin(&mut self, stage: Stage, to: &SwitchTo);
    /// Whether `stage` is done, asked every frame after it began, the frame it began too.
    fn fact(&mut self, stage: Stage) -> Fact;
    /// Why `stage` is still not done at its limit.
    fn late(&mut self, stage: Stage) -> Why;
    /// Tell the launcher how far the join got.
    fn tell(&mut self, id: u64, stage: &'static str);
}

/// Where the join is after a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Progress {
    Going,
    Done,
    /// The story was not touched: the player goes on with it, or the game restarts into the server.
    Back(Why),
    /// The story is over and the server is not there: the game restarts into the server.
    Lost(String),
}

/// A join under way.
#[derive(Clone, Debug)]
pub(crate) struct Walk {
    pub(crate) to: SwitchTo,
    pub(crate) stage: Stage,
    /// When the stage's limit began to count; none until it began.
    limit_from: Option<Instant>,
    /// When the stage began, and the join itself, for the log.
    stage_began: Instant,
    began: Instant,
}

impl Walk {
    pub(crate) fn new(to: SwitchTo, now: Instant) -> Walk {
        Walk {
            to,
            stage: Stage::ALL[0],
            limit_from: None,
            stage_began: now,
            began: now,
        }
    }

    /// One frame of the join at `now`.
    pub(crate) fn step(&mut self, steps: &mut impl Steps, now: Instant) -> Progress {
        let from = *self.limit_from.get_or_insert_with(|| {
            steps.begin(self.stage, &self.to);
            now
        });
        match steps.fact(self.stage) {
            Fact::Done => self.advance(steps, now),
            Fact::Failed(why) => self.fail(why, now),
            Fact::Held => {
                self.limit_from = Some(now);
                Progress::Going
            }
            Fact::Waiting if now.saturating_duration_since(from) >= self.stage.limit() => {
                let why = steps.late(self.stage);
                self.fail(why, now)
            }
            Fact::Waiting => Progress::Going,
        }
    }

    /// Whether `stage` is the one that runs now: begun, and not done.
    pub(crate) fn runs(&self, stage: Stage) -> bool {
        self.stage == stage && self.limit_from.is_some()
    }

    /// No frame of the framework's has come since the join began: whether that is too long at `now`.
    pub(crate) fn never_ran(&self, now: Instant) -> bool {
        self.limit_from.is_none() && now.saturating_duration_since(self.began) >= FIRST_FRAME_LIMIT
    }

    fn times(&self, now: Instant) -> String {
        format!(
            "{} ms, {} ms since the join began",
            now.saturating_duration_since(self.stage_began).as_millis(),
            now.saturating_duration_since(self.began).as_millis()
        )
    }

    fn advance(&mut self, steps: &mut impl Steps, now: Instant) -> Progress {
        tracing::info!(
            "join in place: {} done ({})",
            self.stage.name(),
            self.times(now)
        );
        for told in self.stage.told() {
            steps.tell(self.to.id, told);
        }
        match self.stage.next() {
            Some(next) => {
                self.stage = next;
                self.limit_from = None;
                self.stage_began = now;
                Progress::Going
            }
            None => Progress::Done,
        }
    }

    fn fail(&self, why: Why, now: Instant) -> Progress {
        tracing::warn!(
            "join in place: {} failed ({}): {why:?}",
            self.stage.name(),
            self.times(now)
        );
        match why {
            why if !self.stage.is_past_the_story() => Progress::Back(why),
            Why::Player(why) | Why::Game(why) => {
                Progress::Lost(format!("{}: {why}", self.stage.name()))
            }
            Why::Cancelled => Progress::Lost(format!("{}: cancelled", self.stage.name())),
        }
    }
}
