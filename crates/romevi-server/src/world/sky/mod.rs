// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' loading screens and their cameras over the sky, as resources take them over
//! (`LoadingScreen`, `SkyCamera`): who holds what of whom and until when, what each game is told
//! ([`Wish`]) and what it said last ([`Told`]).
//!
//! - **Three parts, each with its own holder**: the loading screen, its line and the camera. A second
//!   resource is refused ([`Refused::NotYours`]). A part nobody holds goes the game's own course.
//! - **Never stuck.** A hold ends with its resource, with its player and at its time; the game's own
//!   course goes on from there (`course`; the resources' calls are `calls`). The body of a player who is in the
//!   world comes down with it.
//! - **Older games.** Only a game that answered [`Skies::supported`] is sent a wish. What resources ask
//!   before the answer waits for it, at most [`ANSWER_WITHIN`]; after that it ends as `unsupported`.
//!
//! Pure rules: the time is an argument, and nothing is sent from here ([`Skies::take`]).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::sky::{Camera, Told, Wish};

mod calls;
mod course;
#[cfg(test)]
mod tests;

/// How long a game has to say that it knows this, from the join on.
pub(crate) const ANSWER_WITHIN: Duration = Duration::from_secs(15);
/// How long a hold lasts when its resource gives no time.
pub(crate) const HOLD: Duration = Duration::from_secs(120);
/// The shortest and the longest time a resource may give.
pub(crate) const HOLDS: std::ops::RangeInclusive<f64> = 1.0..=900.0;
/// How long a camera on its way down may take before the server no longer waits for it: the ground
/// there loaded and the longest way.
pub(crate) const DOWN_WITHIN: Duration = Duration::from_secs(75);
/// How long the way down takes when nobody said, in milliseconds.
pub(crate) const DOWN_MS: u32 = 3000;

/// Why a call was refused, or a promise ended without its answer: the word a script reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The player left, or their game connected anew.
    Gone,
    /// Another resource holds it.
    NotYours,
    /// The player's game is older, or cannot hold a camera.
    Unsupported,
    /// The player is not in the world: `player:Spawn` brings the camera down there.
    NotSpawned,
    /// The camera is not up in this resource's hands.
    NotUp,
    /// No loading screen shows.
    NotShown,
    /// A newer call of the same part took its place.
    Replaced,
    /// The hold's time ran out.
    Limit,
    /// The game did not come to it in time.
    Timeout,
}

impl Refused {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Gone => "gone",
            Self::NotYours => "not-yours",
            Self::Unsupported => "unsupported",
            Self::NotSpawned => "not-spawned",
            Self::NotUp => "not-up",
            Self::NotShown => "not-shown",
            Self::Replaced => "replaced",
            Self::Limit => "limit",
            Self::Timeout => "timeout",
        }
    }
}

/// What a script's promise waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Awaits {
    Screen(bool),
    CameraUp,
    CameraDown,
}

impl Awaits {
    fn is_screen(self) -> bool {
        matches!(self, Self::Screen(_))
    }
}

/// A promise of a script's.
#[derive(Clone, Copy, Debug)]
struct Wait {
    token: u32,
    awaits: Awaits,
    /// The wish that asks for it: an older answer of the game is not it.
    serial: u32,
}

/// Who holds a part, and until when.
#[derive(Clone, Debug)]
struct Hold<T> {
    owner: String,
    until: Instant,
    wish: T,
}

/// What a player's game knows of this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Support {
    Asked,
    /// Whether it can hold a camera too.
    Known {
        camera: bool,
    },
    None,
}

/// One player's.
#[derive(Debug)]
struct Sky {
    since: Instant,
    support: Support,
    serial: u32,
    /// The wish differs from the one last sent.
    changed: bool,
    screen: Option<Hold<bool>>,
    /// The line over the loading screen, and whose it is.
    text: Option<(String, String)>,
    camera: Option<Hold<Camera>>,
    told: Option<Told>,
    waits: Vec<Wait>,
    /// Their body is out of the world: from the first wish up until the game said it is down.
    above: bool,
}

/// What the host carries out, in this order.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Out {
    /// Promises that ended, by token: as asked, or why not.
    pub(crate) settled: Vec<(u32, Option<Refused>)>,
    pub(crate) heard: Vec<(u64, Heard)>,
    /// Whose body is out of the world now and the place their camera looks at (none: themselves), or
    /// who is back in it.
    pub(crate) bodies: Vec<(u64, Body)>,
    pub(crate) wishes: Vec<(u64, Wish)>,
    /// What the console is told.
    pub(crate) lines: Vec<(u64, String)>,
}

/// What the resources' hooks hear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    Shown,
    Hidden,
    Up,
    Landed,
}

/// Where the world has a player's body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Body {
    /// In nobody's sight, the view from this place or from the body's own.
    Above(Option<[f32; 3]>),
    Back,
}

/// Every player's.
#[derive(Debug, Default)]
pub(crate) struct Skies {
    players: BTreeMap<u64, Sky>,
    last_token: u32,
    out: Out,
}
