// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pages drawn into the world (DUIs): a resource's page (one of its `dui_pages`) drawn into a
//! picture of its own and shown on surfaces in the world, such as a flat quad. What the code in
//! a game asks for ([`crate::packet::Page`]'s `Dui*` words), its bounds, and a quad's place.

use serde::{Deserialize, Serialize};

/// The narrowest and widest DUI, in pixels.
pub const WIDTH: (u32, u32) = (64, 1920);
/// The lowest and highest DUI, in pixels.
pub const HEIGHT: (u32, u32) = (64, 1080);
/// A DUI's size when none is given.
pub const DEFAULT_SIZE: (u32, u32) = (1280, 720);
/// The fewest and most pictures a second a DUI's page is painted.
pub const FPS: (u32, u32) = (5, 60);
/// A DUI's pictures a second when none is given.
pub const DEFAULT_FPS: u32 = 30;
/// The most surfaces one DUI is shown on.
pub const MAX_SURFACES: usize = 8;
/// The most DUIs one in-game function's run has at once.
pub const MAX_PER_RUN: usize = 4;
/// The most DUIs the in-game functions of one game have at once, all resources together.
pub const MAX_IN_GAME: usize = 8;
/// The most pixels of all the DUIs of one game together: two pictures of 1920 x 1080.
pub const MAX_PIXELS: u64 = 2 * 1920 * 1080;
/// The longest name of a surface.
pub const MAX_NAME: usize = 64;
/// The largest side of a quad, in metres.
pub const MAX_QUAD_SIDE: f32 = 200.0;
/// How far from the camera a quad is still drawn, in metres (from its nearest edge).
pub const DRAW_DISTANCE: f32 = 60.0;
/// The size of a DUI shown on the game phone's own screen (`dui:SetOnPhone`), in pixels: the
/// phone's screen is twice as tall as it is wide, and the page fills it.
pub const PHONE_SCREEN: (u32, u32) = (512, 1024);
/// The most DUIs on game models' own screens (`dui:SetOnModelScreen`) in one game, all
/// resources together; a model is claimed by one DUI at a time.
pub const MAX_MODEL_SCREENS: usize = 4;
/// The most models one DUI is claimed for.
pub const MODELS_PER_SCREEN: usize = 8;
/// The most game actions a DUI on a used screen holds (`hold`).
pub const HOLD_MOST: usize = 16;

/// A DUI's picture: its size and how often it is painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Black behind the page when false (a screen); the world shows through when true.
    pub transparent: bool,
    pub fps: u32,
}

impl Picture {
    /// Why a picture of this size and rate cannot be, or `None` when it can.
    pub fn problem(&self) -> Option<String> {
        if !(WIDTH.0..=WIDTH.1).contains(&self.width) {
            return Some(format!(
                "width must be {} to {} pixels, not {}",
                WIDTH.0, WIDTH.1, self.width
            ));
        }
        if !(HEIGHT.0..=HEIGHT.1).contains(&self.height) {
            return Some(format!(
                "height must be {} to {} pixels, not {}",
                HEIGHT.0, HEIGHT.1, self.height
            ));
        }
        if !(FPS.0..=FPS.1).contains(&self.fps) {
            return Some(format!(
                "fps must be {} to {}, not {}",
                FPS.0, FPS.1, self.fps
            ));
        }
        None
    }

    /// Why this picture cannot be shown on the phone's screen ([`PHONE_SCREEN`]), or `None`.
    pub fn phone_problem(&self) -> Option<String> {
        let (width, height) = PHONE_SCREEN;
        ((self.width, self.height) != PHONE_SCREEN).then(|| {
            format!(
                "a DUI on the phone's screen is {width} by {height} pixels, not {} by {}",
                self.width, self.height
            )
        })
    }

    /// Its pixels.
    pub fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

/// A flat surface in the world a DUI is shown on: a rectangle standing at `position` (its
/// centre), turned by `rotation` (degrees, as an entity's: pitch, roll, heading), `width` by
/// `height` metres. Unturned, its page faces north (+y): it is read by someone looking south,
/// its top up.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quad {
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub width: f32,
    pub height: f32,
}

impl Quad {
    /// Why this quad cannot be shown, or `None` when it can.
    pub fn problem(&self) -> Option<String> {
        let finite = self
            .position
            .iter()
            .chain(&self.rotation)
            .all(|value| value.is_finite());
        if !finite {
            return Some("its position and rotation must be numbers".into());
        }
        for (name, side) in [("width", self.width), ("height", self.height)] {
            if !(side > 0.0 && side <= MAX_QUAD_SIDE) {
                return Some(format!(
                    "{name} must be more than 0 and at most {MAX_QUAD_SIDE} metres, not {side}"
                ));
            }
        }
        None
    }
}

/// Why `name` cannot name a surface, or `None` when it can.
pub fn name_problem(name: &str) -> Option<String> {
    (name.is_empty() || name.len() > MAX_NAME)
        .then(|| format!("a surface's name is 1 to {MAX_NAME} bytes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_rates_quads_and_names_are_bounded() {
        let picture = |width, height, fps| Picture {
            width,
            height,
            transparent: false,
            fps,
        };
        assert!(picture(1280, 720, 30).problem().is_none());
        assert!(picture(WIDTH.1, HEIGHT.1, FPS.1).problem().is_none());
        assert!(picture(WIDTH.0, HEIGHT.0, FPS.0).problem().is_none());
        assert!(picture(63, 720, 30).problem().unwrap().contains("width"));
        assert!(picture(1921, 720, 30).problem().unwrap().contains("width"));
        assert!(
            picture(1280, 1081, 30)
                .problem()
                .unwrap()
                .contains("height")
        );
        assert!(picture(1280, 720, 61).problem().unwrap().contains("fps"));
        assert!(picture(1280, 720, 4).problem().unwrap().contains("fps"));
        assert_eq!(picture(1920, 1080, 30).pixels() * 2, MAX_PIXELS);
        // The phone's screen takes a picture of its own size, which is a picture a DUI can be.
        let (phone_width, phone_height) = PHONE_SCREEN;
        assert!(picture(phone_width, phone_height, 30).problem().is_none());
        assert!(
            picture(phone_width, phone_height, 30)
                .phone_problem()
                .is_none()
        );
        assert!(
            picture(1280, 720, 30)
                .phone_problem()
                .unwrap()
                .contains("512 by 1024")
        );
        let quad = Quad {
            position: [1.0, 2.0, 3.0],
            rotation: [0.0, 0.0, 90.0],
            width: 8.0,
            height: 4.5,
        };
        assert!(quad.problem().is_none());
        for bad in [
            Quad { width: 0.0, ..quad },
            Quad {
                height: -1.0,
                ..quad
            },
            Quad {
                width: MAX_QUAD_SIDE + 1.0,
                ..quad
            },
            Quad {
                position: [f32::NAN, 0.0, 0.0],
                ..quad
            },
            Quad {
                rotation: [0.0, f32::INFINITY, 0.0],
                ..quad
            },
        ] {
            assert!(bad.problem().is_some(), "{bad:?}");
        }
        assert!(name_problem("wall").is_none());
        assert!(name_problem("").is_some());
        assert!(name_problem(&"x".repeat(MAX_NAME + 1)).is_some());
    }
}
