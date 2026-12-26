// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a player may see: the server's check that keeps a game from being sent what its player
//! cannot see (anti-ESP), and the cover check on hits.
//!
//! "In view" is line of sight, not where the camera faces: in range, in the same routing
//! bucket, and not behind cover from anywhere the player's camera could be now or within the
//! look-ahead. A turn is faster than a round trip, so culling by facing would pop in on every
//! turn. What blocks sight is the [`Scene`]: the owner's and the resources' occluder boxes
//! ([`boxes`]) and the baked occlusion map ([`map`], walked by [`march`], its rays round a pair
//! shared through [`cells`]). Nothing that moves or breaks blocks sight.
//!
//! **On doubt, show.** A false "hidden" is an invisible enemy who can shoot; a false "shown" is
//! only a leak. So a pair is judged cheapest test first and the first that says "shown" ends it
//! ([`verdict`]): what the viewer simulates or sits in, a resource's marks ([`marks`]), the near
//! bubble, what is heard ([`loud`]), the hold after it was last in sight, then rays: eye to target now, then between
//! points round the eye and round the target (the third-person camera, the target's size, a few
//! metres before a corner), then both moved along their velocity by the look-ahead. A pair the
//! ray budget could not check in time is shown ([`pairs`]).
//!
//! Hidden is "absent from the view": the delta format already says it, and the game filters
//! nothing. Pure: no locks, clocks or files; the time is an argument.
pub(crate) mod book;
pub(crate) mod boxes;
pub(crate) mod cells;
pub(crate) mod loud;
pub(crate) mod map;
pub(crate) mod march;
pub(crate) mod marks;
pub(crate) mod pairs;
pub(crate) mod points;
pub(crate) mod scene;
pub(crate) mod verdict;
pub(crate) mod watch;

#[cfg(test)]
mod tests;

pub(crate) use book::Book;
pub(crate) use boxes::{Occluder, Occluders};
pub(crate) use marks::Marks;
pub(crate) use pairs::Pairs;
pub(crate) use scene::Scene;
pub(crate) use verdict::{Reason, Subject};
pub(crate) use watch::{SIGHT_EVERY, Watch};

use std::time::Duration;

use crate::config::{Setting, Takes, Value, place};

/// The eye above a player's place (their root, about the hips): metres.
pub(crate) const EYE_HEIGHT: f32 = 0.7;
/// How far above the eye the orbit camera may rise: metres.
pub(crate) const CAMERA_RISE: f32 = 2.0;
/// The farthest the look-ahead moves a mover: metres.
pub(crate) const LOOKAHEAD_REACH: f32 = 40.0;
/// A pair whose ends moved less than this (metres) since it was judged, in the same scene,
/// keeps its verdict without a ray.
pub(crate) const STILL: f32 = 0.5;
/// How long a viewer remembers what left its view: what a hit on it is judged against.
pub(crate) const DROPPED_KEEP: Duration = Duration::from_secs(2);
/// Beyond the hit-rewind window, how long a target that left the shooter's view may still be
/// hit: the shot's way to the server.
pub(crate) const UNSEEN_GRACE: Duration = Duration::from_secs(1);

/// The defaults and limits of the settings.
pub(crate) const DEFAULT_LOOKAHEAD_MS: u64 = 750;
pub(crate) const MAX_LOOKAHEAD_MS: u64 = 2000;
pub(crate) const DEFAULT_MARGIN: f64 = 3.0;
pub(crate) const MAX_MARGIN: f64 = 10.0;
pub(crate) const DEFAULT_HOLD_MS: u64 = 1500;
pub(crate) const MAX_HOLD_MS: u64 = 10_000;
pub(crate) const DEFAULT_NEAR: f64 = 10.0;
pub(crate) const MAX_NEAR: f64 = 50.0;
pub(crate) const DEFAULT_RAYS: u64 = 600;
pub(crate) const MIN_RAYS: u64 = 50;
pub(crate) const MAX_RAYS: u64 = 5000;

/// The settings of visibility and of the cover check on hits.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        "visibility",
        place("visibility", "enabled"),
        Takes::Switch,
        Value::Switch(true),
        module_path!(),
    ),
    Setting::live(
        "visibility_lookahead_ms",
        place("visibility", "lookahead_ms"),
        Takes::Whole(0, MAX_LOOKAHEAD_MS, " milliseconds"),
        Value::Whole(DEFAULT_LOOKAHEAD_MS),
        module_path!(),
    ),
    Setting::live(
        "visibility_margin",
        place("visibility", "margin"),
        Takes::Number(0.0, MAX_MARGIN, " metres"),
        Value::Number(DEFAULT_MARGIN),
        module_path!(),
    ),
    Setting::live(
        "visibility_hold_ms",
        place("visibility", "hold_ms"),
        Takes::Whole(0, MAX_HOLD_MS, " milliseconds"),
        Value::Whole(DEFAULT_HOLD_MS),
        module_path!(),
    ),
    Setting::live(
        "visibility_near",
        place("visibility", "near"),
        Takes::Number(0.0, MAX_NEAR, " metres"),
        Value::Number(DEFAULT_NEAR),
        module_path!(),
    ),
    Setting::live(
        "visibility_rays",
        place("visibility", "rays"),
        Takes::Whole(MIN_RAYS, MAX_RAYS, " rays"),
        Value::Whole(DEFAULT_RAYS),
        module_path!(),
    ),
    Setting::live(
        "hit_cover",
        place("visibility", "hit_cover"),
        Takes::Choice(HIT_COVER_WORDS),
        Value::Word("log"),
        module_path!(),
    ),
];

/// What a hit through cover gets (`hit_cover`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum HitCover {
    /// Not checked.
    Off,
    /// Taken, and logged and counted as one that would be refused. The default until the game
    /// confirms what its bullets pass through.
    #[default]
    Log,
    /// Refused (the fights' `Refusal::Cover`).
    Refuse,
}

/// The words of `hit_cover`.
const HIT_COVER_WORDS: &[&str] = &["off", "log", "refuse"];

impl HitCover {
    /// The setting's word; none for one it does not take.
    pub(crate) fn parse(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "log" => Some(Self::Log),
            "refuse" => Some(Self::Refuse),
            _ => None,
        }
    }
}

/// The owner's settings, as a view and a hit are judged with them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Settings {
    /// Whether cover hides (`visibility`).
    pub(crate) on: bool,
    pub(crate) lookahead: Duration,
    /// Metres round the eye and the target sight is tried.
    pub(crate) margin: f32,
    pub(crate) hold: Duration,
    /// Always shown within this, in metres.
    pub(crate) near: f32,
    /// The most rays one view may cost.
    pub(crate) rays: u32,
    pub(crate) hit_cover: HitCover,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            on: true,
            lookahead: Duration::from_millis(DEFAULT_LOOKAHEAD_MS),
            margin: DEFAULT_MARGIN as f32,
            hold: Duration::from_millis(DEFAULT_HOLD_MS),
            near: DEFAULT_NEAR as f32,
            rays: DEFAULT_RAYS as u32,
            hit_cover: HitCover::default(),
        }
    }
}
