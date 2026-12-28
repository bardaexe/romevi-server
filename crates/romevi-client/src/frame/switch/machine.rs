// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The switch's stages, in order, as a rule alone: each stage starts once and advances on a
//! fact, never on a timer, and each has one limit after which the switch fails. What the stages
//! do and see is behind [`Steps`], so the rule runs in tests without the game.

use std::time::{Duration, Instant};

use crate::platform::launcher::SwitchTo;

/// The stages after the switch was accepted (the plan's stages 2 to 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Stage {
    /// Input withheld, the fade out asked, the drawn cover shown.
    Cover,
    /// The old session stopped: its thread's teardown, the lease given back.
    Leave,
    /// The resources' in-game functions, the game's UI they opened, the phone and the pages
    /// in the world.
    Resources,
    /// Every part's undo and delete; deletes run over frames.
    World,
    /// The pages' host ended and started again.
    Pages,
    /// The framework's script thread ended and a fresh one started.
    Recycle,
    /// What is left of the old server, counted.
    Census,
    /// The next server's values in place, a new session started.
    Join,
    /// The new server's spawn, under the cover, then the cover down.
    Arrive,
}

/// How long the session's teardown may take: its requests to the launcher (the lease given
/// back) are answered within the launcher's own minute, usually at once.
const LEAVE_LIMIT: Duration = Duration::from_secs(20);
/// How long the camera may take to pull out and the game's loading screen to come.
const COVER_LIMIT: Duration = Duration::from_secs(20);
/// How long a stage done within one frame may take.
const FRAME_STAGE_LIMIT: Duration = Duration::from_secs(5);
/// How long the deletes of the world may take, done a few a frame.
const WORLD_LIMIT: Duration = Duration::from_secs(15);
/// How long the pages' host may take to start again and answer.
const PAGES_LIMIT: Duration = Duration::from_secs(20);
/// How long the join may take: the launcher signs in (the portal) and the server answers.
const JOIN_LIMIT: Duration = Duration::from_secs(75);
/// How long the arrival may take: as long as a first join's hold (`JOIN_HOLD_LIMIT`), and
/// the first orders before it.
const ARRIVE_LIMIT: Duration = Duration::from_secs(90);

impl Stage {
    pub(crate) const ALL: [Stage; 9] = [
        Stage::Cover,
        Stage::Leave,
        Stage::Resources,
        Stage::World,
        Stage::Pages,
        Stage::Recycle,
        Stage::Census,
        Stage::Join,
        Stage::Arrive,
    ];

    /// The stage's name, in the log and in a failure's reason.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Stage::Cover => "cover",
            Stage::Leave => "leave",
            Stage::Resources => "resources",
            Stage::World => "world",
            Stage::Pages => "pages",
            Stage::Recycle => "recycle",
            Stage::Census => "census",
            Stage::Join => "join",
            Stage::Arrive => "arrive",
        }
    }

    /// The longest the stage may wait for its fact.
    pub(crate) fn limit(self) -> Duration {
        match self {
            Stage::Cover => COVER_LIMIT,
            Stage::Leave => LEAVE_LIMIT,
            Stage::Resources | Stage::Recycle | Stage::Census => FRAME_STAGE_LIMIT,
            Stage::World => WORLD_LIMIT,
            Stage::Pages => PAGES_LIMIT,
            Stage::Join => JOIN_LIMIT,
            Stage::Arrive => ARRIVE_LIMIT,
        }
    }

    /// What the launcher is told when the stage is done (`switch-state`), if anything.
    pub(crate) fn told(self) -> Option<&'static str> {
        match self {
            Stage::Cover => Some("covered"),
            Stage::Leave => Some("left"),
            Stage::Census => Some("cleared"),
            Stage::Join => Some("joining"),
            Stage::Arrive => Some("done"),
            Stage::Resources | Stage::World | Stage::Pages | Stage::Recycle => None,
        }
    }

    fn next(self) -> Option<Stage> {
        let at = Stage::ALL.iter().position(|&stage| stage == self)?;
        Stage::ALL.get(at + 1).copied()
    }
}

/// What a stage's fact says this frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fact {
    Waiting,
    /// Waiting on the server's own time (a resource holds the join: a queue, a check): the
    /// stage's limit counts from the end of it.
    Held,
    Done,
    /// The stage cannot be done, and why.
    Failed(String),
    /// The new server does not take the player, and why: a restart into it would end the same.
    Refused(String),
}

/// What the stages do and see: the game, the session, the pages' host and the launcher.
pub(crate) trait Steps {
    /// Start `stage`, once, for the switch to `to`.
    fn begin(&mut self, stage: Stage, to: &SwitchTo);
    /// Whether `stage` is done (asked every frame after it began, the frame it began too).
    fn fact(&mut self, stage: Stage, to: &SwitchTo) -> Fact;
    /// Tell the launcher how far switch `id` got.
    fn tell(&mut self, id: u64, stage: &'static str, reason: Option<String>);
    /// The switch failed: the cover stays up and says the game restarts into `to`.
    fn failed(&mut self, to: &SwitchTo);
}

/// A switch under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Under {
    pub(crate) to: SwitchTo,
    pub(crate) stage: Stage,
    /// When the stage began; none until it did.
    pub(crate) began: Option<Instant>,
}

/// Where a switch is after a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Progress {
    Going,
    Done,
    /// It failed in `stage`, for `reason` (told to the launcher).
    Failed {
        stage: Stage,
        reason: String,
    },
    /// The new server does not take the player, for this reason: on no server now.
    Refused(String),
}

impl Under {
    /// A switch to `to`, accepted: it starts with the cover.
    pub(crate) fn accept(to: SwitchTo) -> Under {
        Under {
            to,
            stage: Stage::Cover,
            began: None,
        }
    }

    /// One frame of the switch at `now`.
    pub(crate) fn step(&mut self, steps: &mut impl Steps, now: Instant) -> Progress {
        let began = *self.began.get_or_insert_with(|| {
            steps.begin(self.stage, &self.to);
            now
        });
        match steps.fact(self.stage, &self.to) {
            Fact::Done => self.advance(steps),
            Fact::Failed(reason) => self.fail(steps, reason),
            Fact::Refused(reason) => Progress::Refused(reason),
            Fact::Held => {
                self.began = Some(now);
                Progress::Going
            }
            Fact::Waiting if now.saturating_duration_since(began) >= self.stage.limit() => {
                let reason = format!(
                    "{} did not end within {} s",
                    self.stage.name(),
                    self.stage.limit().as_secs()
                );
                self.fail(steps, reason)
            }
            Fact::Waiting => Progress::Going,
        }
    }

    fn advance(&mut self, steps: &mut impl Steps) -> Progress {
        if let Some(told) = self.stage.told() {
            steps.tell(self.to.id, told, None);
        }
        match self.stage.next() {
            Some(next) => {
                self.stage = next;
                self.began = None;
                Progress::Going
            }
            None => Progress::Done,
        }
    }

    fn fail(&mut self, steps: &mut impl Steps, reason: String) -> Progress {
        let reason = format!("{}: {reason}", self.stage.name());
        steps.tell(self.to.id, FAILED, Some(reason.clone()));
        steps.failed(&self.to);
        Progress::Failed {
            stage: self.stage,
            reason,
        }
    }
}

/// What the launcher is told when a switch failed.
pub(crate) const FAILED: &str = "failed";
