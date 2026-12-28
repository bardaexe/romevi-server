// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The camera over the sky in a resource's hands (`SkyCamera`), as a rule alone: where it is and what is
//! to be shown, from the server's wishes, the time and what the game says of the player ([`Stands`]).
//! It is a camera of the framework's own: the game's switch camera goes to one place only, and says
//! nothing of its height, its angle and its time.

use std::time::{Duration, Instant};

use romevi_session::sky::{Over, Stage};

use super::flight::{Flight, View, apart};

/// The camera lands once the player is this near the place it was sent to, in metres.
const NEAR: f32 = 50.0;
/// How long the player may take to be there with the ground loaded before it lands all the same.
pub(super) const GROUND_LIMIT: Duration = Duration::from_secs(30);
/// How long the picture takes from the camera's last place to the player's own, in milliseconds.
pub(super) const EASE_MS: u32 = 600;
/// The player's own view where the game does not say it: behind them, looking a little down.
const BEHIND: Over = Over {
    at: None,
    height: 1.8,
    angle: 30.0,
    heading: 0.0,
    ms: 0,
};

/// What the game says of the player.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Stands {
    pub(super) at: Option<[f32; 3]>,
    /// A spawn or a teleport is on its way.
    pub(super) travels: bool,
    /// The ground around them is loaded.
    pub(super) loaded: bool,
    /// What they see through their own camera.
    pub(super) own: Option<View>,
}

/// How the world has the player while the camera is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Body {
    /// As it is.
    Free,
    /// Out of sight, frozen and out of harm.
    Hidden,
    /// In sight already, still frozen and out of harm: the camera comes down onto them.
    Seen,
}

/// What a frame is to show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Show {
    /// This view; the world loads around this place.
    View(View, [f32; 3]),
    /// The picture goes over to the player's own camera.
    Ease,
    /// It is there: the framework's camera goes.
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Course {
    /// Not in use.
    Down,
    /// Above, or on its way there.
    Up,
    /// It is to come down: over the player's place, until the ground there is loaded.
    Landing,
    Falling,
    Easing,
}

/// Where it comes down, how long that takes, and since when it is wished for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Landing {
    at: Option<[f32; 3]>,
    takes: Duration,
    since: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Held {
    course: Course,
    /// It is on its way from one place above to another, not from the ground.
    moves: bool,
    over: Over,
    /// The place it looks at.
    looks: [f32; 3],
    flight: Option<Flight>,
    /// What it showed last.
    last: Option<View>,
    landing: Option<Landing>,
    eased: Option<Instant>,
}

impl Held {
    pub(super) const fn new() -> Self {
        Self {
            course: Course::Down,
            moves: false,
            over: BEHIND,
            looks: [0.0; 3],
            flight: None,
            last: None,
            landing: None,
            eased: None,
        }
    }

    pub(super) fn runs(&self) -> bool {
        self.course != Course::Down
    }

    pub(super) fn body(&self) -> Body {
        match self.course {
            Course::Down | Course::Easing => Body::Free,
            Course::Up | Course::Landing => Body::Hidden,
            Course::Falling => Body::Seen,
        }
    }

    /// What the server is told of it at `now`.
    pub(super) fn stage(&self, now: Instant) -> Stage {
        let there = self.flight.is_none_or(|flight| flight.is_over(now));
        match self.course {
            Course::Down => Stage::Down,
            Course::Up if there => Stage::Up,
            Course::Up if self.moves => Stage::Moving,
            Course::Up => Stage::Rising,
            Course::Landing | Course::Falling | Course::Easing => Stage::Landing,
        }
    }

    /// Whether it is above and on no way down.
    pub(super) fn is_up(&self) -> bool {
        self.course == Course::Up
    }

    /// Up, or on: to stand as `over` says, from what the player sees (`sees`), who is at `stands`.
    pub(super) fn go(&mut self, over: Over, sees: View, stands: [f32; 3], now: Instant) {
        let from = self.last.filter(|_| self.runs()).unwrap_or(sees);
        self.moves = matches!(self.course, Course::Up | Course::Landing);
        self.course = Course::Up;
        (self.landing, self.eased) = (None, None);
        self.over = over;
        self.fly(from, over.at.unwrap_or(stands), now);
    }

    /// The way from `from` to stand over `place`.
    fn fly(&mut self, from: View, place: [f32; 3], now: Instant) {
        self.looks = place;
        self.flight = Some(Flight {
            from,
            to: View::over(place, &self.over),
            since: now,
            takes: Duration::from_millis(u64::from(self.over.ms)),
        });
        self.last = Some(from);
    }

    /// Down, onto a player who is to stand near `at`, in `ms` milliseconds. Nothing while it is not up.
    pub(super) fn land(&mut self, at: Option<[f32; 3]>, ms: u32, now: Instant) {
        if self.is_up() {
            self.course = Course::Landing;
            self.landing = Some(Landing {
                at,
                takes: Duration::from_millis(u64::from(ms)),
                since: now,
            });
        }
    }

    /// One frame at `now`.
    pub(super) fn step(&mut self, stands: &Stands, now: Instant) -> Option<Show> {
        match self.course {
            Course::Down => return None,
            Course::Up => {}
            Course::Landing => self.settle(stands, now),
            Course::Falling => return Some(self.fall(stands, now)),
            Course::Easing => {
                let takes = Duration::from_millis(u64::from(EASE_MS));
                let since = *self.eased.get_or_insert(now);
                if now.saturating_duration_since(since) < takes {
                    return None;
                }
                *self = Self::new();
                return Some(Show::End);
            }
        }
        let view = self.flight?.view(now);
        self.last = Some(view);
        Some(Show::View(view, self.looks))
    }

    /// Before the way down: over to where the player comes to, and on once they stand there.
    fn settle(&mut self, stands: &Stands, now: Instant) {
        let (Some(landing), Some(last)) = (self.landing, self.last) else {
            return;
        };
        let shown = self.flight.map_or(last, |flight| flight.view(now));
        let place = landing.at.or(stands.at).unwrap_or(self.looks);
        if apart(place, self.looks) > NEAR {
            self.fly(shown, place, now);
        }
        let there = match (landing.at, stands.at) {
            (Some(to), Some(at)) => apart(to, at) <= NEAR,
            (_, at) => at.is_some(),
        };
        let ready = there && stands.loaded && !stands.travels;
        let late = now.saturating_duration_since(landing.since) >= GROUND_LIMIT;
        let above = self.flight.is_none_or(|flight| flight.is_over(now));
        if above && ready || late {
            self.course = Course::Falling;
            self.flight = Some(Flight {
                from: shown,
                to: shown,
                since: now,
                takes: landing.takes,
            });
        }
    }

    /// The way down: to what the player sees through their own camera, wherever that is by now.
    fn fall(&mut self, stands: &Stands, now: Instant) -> Show {
        let place = stands.at.unwrap_or(self.looks);
        let own = stands.own.unwrap_or_else(|| View::over(place, &BEHIND));
        let Some(flight) = self.flight.as_mut() else {
            self.course = Course::Easing;
            return Show::Ease;
        };
        flight.to = own;
        if flight.is_over(now) {
            self.course = Course::Easing;
            self.eased = Some(now);
            return Show::Ease;
        }
        let view = flight.view(now);
        self.last = Some(view);
        Show::View(view, place)
    }
}
