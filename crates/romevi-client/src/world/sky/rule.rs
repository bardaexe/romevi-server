// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The way over the sky, step by step, as a rule alone: what the game says goes in ([`Facts`]), what is
//! to be done comes out ([`Act`]). The camera pulls out from the player, the game's own loading screen
//! goes up for as long as the work takes, and the camera comes down at the new place.

use std::time::{Duration, Instant};

use romevi_session::sky;

/// How long the camera may take to its place in the sky before the loading screen goes up all the same.
const RISE_LIMIT: Duration = Duration::from_secs(6);
/// The same where the game ends soon and the launcher waits for the word that the screen is covered.
const SHORT_RISE: Duration = Duration::from_millis(2_000);
/// How long after it was asked the camera must be on its way; it is left out else.
const STARTS_WITHIN: Duration = Duration::from_millis(700);
/// How long the loading screen may take to be up before the plain cover stands in for it.
pub(super) const SCREEN_LIMIT: Duration = Duration::from_secs(4);
/// How long the camera may take over the place below, and that place to load, once the player stands
/// there, before the way down is cut short; and how long the way down itself may take.
pub(super) const LOAD_LIMIT: Duration = Duration::from_secs(30);
const DOWN_LIMIT: Duration = Duration::from_secs(15);
/// How long the game's exposure takes to settle on the world after its first loading screen.
const EXPOSURE_SETTLES: Duration = Duration::from_millis(2_500);
/// How long the picture may take to come back once the loading screen was let go.
pub(super) const PICTURE_LIMIT: Duration = Duration::from_secs(3);

/// What the game says, in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Facts {
    /// The game moves its camera over the sky.
    pub(crate) camera: bool,
    /// That camera stands in the sky and waits to hear where it goes down.
    pub(crate) waits: bool,
    /// The place it goes down to is loaded.
    pub(crate) ready: bool,
    /// The game's loading screen is up.
    pub(crate) loading: bool,
    /// The world's picture is wholly gone, or wholly there.
    pub(crate) black: bool,
    pub(crate) picture: bool,
}

/// What is to be done now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// The game's loading screen goes up, or is let go.
    Raise,
    Lower,
    /// The loading screen went while it was wanted (a switch ends the script thread that asked for it, and
    /// the game takes back what that thread asked): it is asked for again, without a fade.
    RaiseAgain,
    /// The game's first loading screen goes over to the way's own. A fade out brings the loading screen only
    /// if the game faded in since the last one, and a game that just started never did: so it does now, too
    /// slowly to be seen, and [`Act::RaiseAgain`] follows once the first one is gone.
    HandOver,
    /// The loading screen did not come: the plain cover stands in for it.
    Plain,
    /// The camera hears where it goes down.
    Aim,
    /// The camera comes down.
    Descend,
    /// The camera is ended at once.
    Cut,
    /// The framework's pages and the player's keys are back.
    Show,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Not in use.
    Down,
    /// The camera pulls out.
    Rising,
    /// The same for a game that starts on a server. The loading screen it started with, which the join
    /// holds (`crate::frame::join_hold`), goes over to the way's own first, and that stays until the
    /// camera waits above.
    Arriving,
    /// The loading screen is up, or on its way.
    Covered,
    /// The camera waits in the sky with the world to be seen under it: a resource holds the spawn, or the
    /// place below still loads.
    Open,
    /// The loading screen is on its way out, the camera still up.
    Clearing,
    /// The camera comes down.
    Falling,
}

/// Where the way is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rule {
    stage: Stage,
    since: Option<Instant>,
    /// The camera is on its way, or was once.
    seen: bool,
    short: bool,
    plain: bool,
    /// The loading screen was up since it was last asked for.
    loaded: bool,
    /// The place below is known, and the camera heard of it.
    aimed: Option<bool>,
    /// Since when the way down is wished for.
    landing: Option<Instant>,
    /// The pages were shown already while the camera waited.
    shown: bool,
    /// Since when the game's first loading screen is gone, and whether the way's own may go too: the
    /// camera is above, or none came.
    taken_over: Option<Instant>,
    arrived: bool,
}

impl Rule {
    pub(crate) const fn new() -> Self {
        Self {
            stage: Stage::Down,
            since: None,
            seen: false,
            short: false,
            plain: false,
            loaded: false,
            aimed: None,
            landing: None,
            shown: false,
            taken_over: None,
            arrived: false,
        }
    }

    fn enter(&mut self, stage: Stage, now: Instant) {
        self.stage = stage;
        self.since = Some(now);
    }

    /// The way begins at `now`; `short`: the game ends soon. False when one is under way: it is covered
    /// again then, from wherever it is.
    pub(crate) fn rise(&mut self, short: bool, now: Instant) -> bool {
        let fresh = self.stage == Stage::Down;
        if fresh {
            *self = Self::new();
            self.enter(Stage::Rising, now);
        } else if self.stage != Stage::Covered {
            self.enter(Stage::Rising, now);
        }
        self.short = short || !fresh;
        self.landing = None;
        self.shown = false;
        fresh
    }

    /// The game itself starts on a server, its own loading screen still up: the way's own goes up over it
    /// at once, and the camera under both. Nothing when a way is under way.
    pub(crate) fn arrive(&mut self, now: Instant) -> Vec<Act> {
        if self.stage != Stage::Down {
            return Vec::new();
        }
        *self = Self::new();
        self.enter(Stage::Arriving, now);
        vec![Act::RaiseAgain]
    }

    /// The way's own loading screen has the picture (`facts`), so the game's first one is to go now. True
    /// once.
    pub(crate) fn takes_over(&mut self, facts: &Facts, now: Instant) -> bool {
        let takes = self.stage == Stage::Arriving && self.taken_over.is_none() && facts.black;
        if takes {
            self.taken_over = Some(now);
            // The first one's end takes the way's own along: it is asked for again in the next frame.
            self.loaded = true;
        }
        takes
    }

    /// Whether the way's own loading screen may go.
    pub(crate) fn has_arrived(&self) -> bool {
        self.stage != Stage::Arriving || self.arrived
    }

    /// It goes now: the camera comes down, or waits in the sky while the spawn is held.
    pub(crate) fn show(&mut self, now: Instant) -> Vec<Act> {
        if self.stage != Stage::Arriving {
            return Vec::new();
        }
        if self.landing.is_some() {
            self.enter(Stage::Clearing, now);
            return vec![Act::Lower];
        }
        self.enter(Stage::Open, now);
        self.shown = true;
        vec![Act::Lower, Act::Show]
    }

    /// The place the player comes to is known, or another one than before; the camera hears the last one
    /// before the way down.
    pub(crate) fn aim(&mut self) {
        if self.aimed != Some(true) {
            self.aimed = Some(false);
        }
    }

    /// The player stands there: down from `now` on.
    pub(crate) fn land(&mut self, now: Instant) {
        self.landing.get_or_insert(now);
    }

    /// A resource holds the spawn and its page is to be seen: the loading screen goes, the camera waits.
    /// Whether that is so now.
    pub(crate) fn open(&mut self, now: Instant) -> bool {
        let covered = self.stage == Stage::Covered && self.landing.is_none();
        if covered {
            self.enter(Stage::Open, now);
            self.shown = true;
        }
        covered
    }

    /// A resource ended the loading screen while the place below still loads: it goes, and the camera
    /// comes down once that is there.
    pub(crate) fn uncover(&mut self, now: Instant) -> Vec<Act> {
        if self.stage != Stage::Covered || self.landing.is_none() {
            return Vec::new();
        }
        self.enter(Stage::Open, now);
        self.shown = true;
        vec![Act::Lower, Act::Show]
    }

    /// Whether the loading screen is up for the way itself, or on its way up.
    pub(crate) fn wants_the_screen(&self) -> bool {
        matches!(self.stage, Stage::Covered | Stage::Arriving)
    }

    /// Where its camera is, as the server is told.
    pub(crate) fn told(&self, facts: &Facts) -> sky::Stage {
        match self.stage {
            Stage::Rising if self.seen => sky::Stage::Rising,
            Stage::Arriving | Stage::Covered | Stage::Open | Stage::Clearing if facts.camera => {
                sky::Stage::Up
            }
            Stage::Falling => sky::Stage::Landing,
            _ => sky::Stage::Down,
        }
    }

    /// Whether it is in use.
    pub(crate) fn runs(&self) -> bool {
        self.stage != Stage::Down
    }

    /// Whether the camera waits over the world for a spawn that is held.
    pub(crate) fn is_open(&self) -> bool {
        self.stage == Stage::Open
    }

    /// Whether it is that of a game that starts on a server, still covered.
    pub(crate) fn is_arriving(&self) -> bool {
        self.stage == Stage::Arriving
    }

    /// Whether the loading screen (or what stands in for it) hides the world.
    pub(crate) fn covers(&self, facts: &Facts) -> bool {
        self.stage == Stage::Covered && facts.black && (facts.loading || self.plain)
    }

    /// One frame at `now`.
    pub(crate) fn step(&mut self, facts: &Facts, now: Instant) -> Vec<Act> {
        let Some(since) = self.since else {
            return Vec::new();
        };
        let waited = now.saturating_duration_since(since);
        self.seen |= facts.camera;
        let mut acts = Vec::new();
        // The game takes one place for each way, so it hears it only once the player stands there: a
        // teleport right after the spawn would leave the camera coming down at the spawn.
        // And it hears it once it is to be seen, so that the player sees all of the way down.
        let seen = self.landing.is_some() && self.stage == Stage::Open;
        if facts.camera && self.aimed == Some(false) && seen {
            self.aimed = Some(true);
            acts.push(Act::Aim);
        }
        match self.stage {
            Stage::Down => {}
            Stage::Rising => self.rising(facts, waited, now, &mut acts),
            Stage::Arriving => {
                if self.taken_over.is_some() {
                    self.loaded |= facts.loading;
                    if self.loaded && !facts.loading {
                        self.loaded = false;
                        acts.push(Act::RaiseAgain);
                    }
                }
                self.arrived = self.is_settled(waited, now) && self.is_above(facts, waited);
            }
            Stage::Covered => {
                self.loaded |= facts.loading;
                if self.loaded && !facts.loading && !self.plain {
                    self.loaded = false;
                    acts.push(Act::RaiseAgain);
                    self.since = Some(now);
                } else if !facts.loading && !self.plain && waited >= SCREEN_LIMIT {
                    self.plain = true;
                    acts.push(Act::Plain);
                }
                if self.may_be_seen(facts, now) {
                    acts.push(Act::Lower);
                    self.enter(Stage::Clearing, now);
                }
            }
            Stage::Open if self.may_go_down(facts, now) => self.fall(facts, now, &mut acts),
            Stage::Open => {}
            Stage::Clearing if facts.picture || waited >= PICTURE_LIMIT => {
                self.enter(Stage::Open, now);
            }
            Stage::Clearing => {}
            Stage::Falling if !facts.camera => self.end(&mut acts),
            Stage::Falling if waited >= DOWN_LIMIT => {
                acts.push(Act::Cut);
                self.end(&mut acts);
            }
            Stage::Falling => {}
        }
        acts
    }

    fn rising(&mut self, facts: &Facts, waited: Duration, now: Instant, acts: &mut Vec<Act>) {
        let limit = if self.short { SHORT_RISE } else { RISE_LIMIT };
        let never_began = !self.seen && waited >= STARTS_WITHIN;
        let ended = self.seen && !facts.camera;
        if facts.waits && !self.short || never_began || ended || waited >= limit {
            acts.push(Act::Raise);
            self.loaded = false;
            self.enter(Stage::Covered, now);
        }
    }

    /// Whether the game drew the world for long enough under the way's own loading screen: it does not
    /// while its first one is up, and what comes after that is white until its exposure has settled.
    fn is_settled(&self, waited: Duration, now: Instant) -> bool {
        let settled = |since: Instant| now.saturating_duration_since(since) >= EXPOSURE_SETTLES;
        // Without the way's own loading screen there is nothing to wait under.
        self.taken_over.map_or(waited >= SCREEN_LIMIT, settled)
    }

    /// Whether the camera that went up under the loading screen is where it is to be seen:
    /// in the sky. So it is, too, when there is none.
    fn is_above(&self, facts: &Facts, waited: Duration) -> bool {
        if facts.camera {
            facts.waits || waited >= RISE_LIMIT
        } else {
            self.seen || waited >= STARTS_WITHIN
        }
    }

    /// Whether the loading screen may go: the player stands at the new place, and the camera waits in the
    /// sky, or there is none, or it took too long.
    fn may_be_seen(&self, facts: &Facts, now: Instant) -> bool {
        self.landing.is_some_and(|wished| {
            let late = now.saturating_duration_since(wished) >= LOAD_LIMIT;
            !facts.camera || facts.waits || late
        })
    }

    /// Whether the way down may begin: wished for, and the place loaded, or there is no camera, or it
    /// took too long.
    fn may_go_down(&self, facts: &Facts, now: Instant) -> bool {
        self.landing.is_some_and(|wished| {
            let aimed = self.aimed == Some(true) && facts.ready;
            !facts.camera || aimed || now.saturating_duration_since(wished) >= LOAD_LIMIT
        })
    }

    fn fall(&mut self, facts: &Facts, now: Instant, acts: &mut Vec<Act>) {
        if facts.camera && facts.ready && self.aimed == Some(true) {
            acts.push(Act::Descend);
            self.enter(Stage::Falling, now);
            return;
        }
        if facts.camera {
            acts.push(Act::Cut);
        }
        self.end(acts);
    }

    fn end(&mut self, acts: &mut Vec<Act>) {
        if !self.shown {
            acts.push(Act::Show);
        }
        *self = Self::new();
    }

    /// The camera is not wanted any more (a resource shows its own): over at once.
    pub(crate) fn cut(&mut self) -> Vec<Act> {
        let mut acts = vec![Act::Cut];
        self.end(&mut acts);
        acts
    }
}
