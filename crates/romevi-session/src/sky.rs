// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's loading screen and their camera over the sky, as resources take them over
//! (`LoadingScreen`, `SkyCamera`): what the server wishes of a game, whole each time, and where the
//! game says it is.
//!
//! No older game or server hears of it, so the protocol's number stays: a server that has it names
//! [`ANNOUNCED`] among the features' systems, which older games keep and never read; only a game that
//! finds it there answers `sky.support`, and only a game that answered is sent a [`Wish`].

use serde::{Deserialize, Serialize};

/// The name a server that has them adds to the features' systems.
pub const ANNOUNCED: &str = "sky_camera";
/// Bytes of the line over the loading screen.
pub const MAX_TEXT: usize = 120;
/// How high over the place it looks at the camera may stand, in metres.
pub const HEIGHTS: std::ops::RangeInclusive<f32> = 50.0..=1500.0;
/// How far down from level it may look, in degrees: 90 is straight down.
pub const ANGLES: std::ops::RangeInclusive<f32> = 30.0..=90.0;
/// How long one of its ways may take, in milliseconds.
pub const WAY_MS: std::ops::RangeInclusive<u32> = 500..=30_000;

/// Where the camera stands: over `at` (none: over the player), looking at it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Over {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f32; 3]>,
    /// Metres over the place.
    pub height: f32,
    /// Degrees down from level.
    pub angle: f32,
    /// Degrees: which way is up in the picture; 0 is north.
    pub heading: f32,
    /// Milliseconds the way there takes.
    pub ms: u32,
}

/// `value` within `range`; its start when it is no number.
fn within(value: f32, range: &std::ops::RangeInclusive<f32>) -> f32 {
    if value.is_finite() {
        value.clamp(*range.start(), *range.end())
    } else {
        *range.start()
    }
}

impl Over {
    /// The same within the bounds both sides hold to; a place that is none is left out.
    #[must_use]
    pub fn bounded(self) -> Self {
        Self {
            at: self
                .at
                .filter(|at| at.iter().all(|value| value.is_finite())),
            height: within(self.height, &HEIGHTS),
            angle: within(self.angle, &ANGLES),
            heading: if self.heading.is_finite() {
                self.heading.rem_euclid(360.0)
            } else {
                0.0
            },
            ms: self.ms.clamp(*WAY_MS.start(), *WAY_MS.end()),
        }
    }
}

/// What the server wishes of the camera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "camera", rename_all = "snake_case")]
pub enum Camera {
    /// The game's own course. One that is up comes down at the player's spawn.
    #[default]
    Auto,
    /// Up, or on to another place while it is up.
    Up(Over),
    /// Down onto the player, once they stand near `at` (none: where they are) and the ground there is
    /// loaded.
    Down {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<[f32; 3]>,
        ms: u32,
    },
}

/// Everything the server wishes now; `serial` grows with each.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Wish {
    pub serial: u32,
    /// The loading screen up (`true`) or gone; none: the game's own course.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<bool>,
    /// The line over the loading screen instead of the framework's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(flatten)]
    pub camera: Camera,
}

impl Wish {
    /// The wish as a game takes it: its words cleaned and its numbers within their bounds.
    #[must_use]
    pub fn bounded(mut self) -> Self {
        self.text = self.text.map(|text| crate::gameui::clean(&text, MAX_TEXT));
        self.camera = match self.camera {
            Camera::Auto => Camera::Auto,
            Camera::Up(over) => Camera::Up(over.bounded()),
            Camera::Down { at, ms } => Camera::Down {
                at: at.filter(|at| at.iter().all(|value| value.is_finite())),
                ms: ms.clamp(*WAY_MS.start(), *WAY_MS.end()),
            },
        };
        self
    }
}

/// Where a game's camera over the sky is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Not in use: the player sees through their own.
    #[default]
    Down,
    Rising,
    Up,
    /// On its way to another place, in the sky.
    Moving,
    Landing,
}

impl Stage {
    /// The word a script reads.
    pub fn word(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Rising => "rising",
            Self::Up => "up",
            Self::Moving => "moving",
            Self::Landing => "landing",
        }
    }
}

/// What a game says of both, each time it changes: `serial` is that of the last [`Wish`] it took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub serial: u32,
    /// The loading screen hides the world.
    pub screen: bool,
    pub camera: Stage,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wish_is_kept_within_its_bounds() {
        let wish = Wish {
            serial: 4,
            screen: Some(true),
            text: Some("Choo\u{0}sing".into()),
            camera: Camera::Up(Over {
                at: Some([f32::NAN, 0.0, 0.0]),
                height: 9000.0,
                angle: 1.0,
                heading: -90.0,
                ms: 0,
            }),
        }
        .bounded();
        assert_eq!(wish.text.as_deref(), Some("Choosing"));
        assert_eq!(
            wish.camera,
            Camera::Up(Over {
                at: None,
                height: 1500.0,
                angle: 30.0,
                heading: 270.0,
                ms: 500,
            })
        );
        let odd = Over {
            at: None,
            height: f32::NAN,
            angle: f32::INFINITY,
            heading: f32::NAN,
            ms: u32::MAX,
        }
        .bounded();
        assert_eq!((odd.height, odd.angle, odd.heading), (50.0, 30.0, 0.0));
        assert_eq!(odd.ms, 30_000);
    }

    #[test]
    fn a_wish_travels_flat_and_short() {
        let auto = serde_json::to_string(&Wish::default()).unwrap();
        assert_eq!(auto, r#"{"serial":0,"camera":"auto"}"#);
        let down = Wish {
            serial: 2,
            camera: Camera::Down {
                at: Some([1.0, 2.0, 3.5]),
                ms: 3000,
            },
            ..Wish::default()
        };
        let text = serde_json::to_string(&down).unwrap();
        assert_eq!(
            text,
            r#"{"serial":2,"camera":"down","at":[1.0,2.0,3.5],"ms":3000}"#
        );
        assert_eq!(serde_json::from_str::<Wish>(&text).unwrap(), down);
    }
}
