// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The switcher's own few textures, drawn here in code and put in the game's picture store once:
//! a plain white, the shade behind the row, and the outline of somebody whose portrait is not
//! there. None of them is the game's or a picture of one.

use romevi_game::image::Image;

use super::portraits::Picture;

/// The textures' names in the store.
const WHITE: &str = "romevi_switcher_white";
const SHADE: &str = "romevi_switcher_shade";
const OUTLINE: &str = "romevi_switcher_outline";
/// Their sides in pixels.
const WHITE_SIDE: u32 = 8;
const SHADE_WIDTH: u32 = 8;
const SHADE_HEIGHT: u32 = 256;
const OUTLINE_SIDE: u32 = 256;
/// The person, with nothing behind them, as the game's portraits have.
const PERSON: [u8; 4] = [104, 108, 118, 255];
/// The person, in parts of the side: the head's middle and half its size, then the shoulders'.
const HEAD: ([f32; 2], [f32; 2]) = ([0.5, 0.40], [0.165, 0.205]);
const SHOULDERS: ([f32; 2], [f32; 2]) = ([0.5, 1.04], [0.40, 0.37]);
/// How far an edge is softened, in parts of the side.
const SOFT: f32 = 0.006;

/// The three textures.
#[derive(Clone, Copy, Debug)]
pub(super) struct Art {
    pub(super) white: Picture,
    pub(super) shade: Picture,
    pub(super) outline: Picture,
}

impl Art {
    /// The textures put in the store.
    pub(super) fn put(image: &Image) -> Result<Self, String> {
        let put = |name, width, height, pixels: Vec<u8>| {
            romevi_game::phone::put_picture(image, name, width, height, &pixels)
        };
        Ok(Self {
            white: put(
                WHITE,
                WHITE_SIDE,
                WHITE_SIDE,
                pixels(WHITE_SIDE, WHITE_SIDE, |_, _| [u8::MAX; 4]),
            )?,
            shade: put(
                SHADE,
                SHADE_WIDTH,
                SHADE_HEIGHT,
                pixels(SHADE_WIDTH, SHADE_HEIGHT, shade),
            )?,
            outline: put(
                OUTLINE,
                OUTLINE_SIDE,
                OUTLINE_SIDE,
                pixels(OUTLINE_SIDE, OUTLINE_SIDE, outline),
            )?,
        })
    }
}

/// An RGBA picture, each pixel by its middle's place (0 to 1).
fn pixels(width: u32, height: u32, of: impl Fn(f32, f32) -> [u8; 4]) -> Vec<u8> {
    const MIDDLE: f32 = 0.5;
    let at = |place: u32, side: u32| (place as f32 + MIDDLE) / side as f32;
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| of(at(x, width), at(y, height)))
        .collect()
}

/// White, from nothing at the top to whole at the bottom, slow at both ends.
fn shade(_x: f32, y: f32) -> [u8; 4] {
    let whole = y * y * (3.0 - 2.0 * y);
    [
        u8::MAX,
        u8::MAX,
        u8::MAX,
        (whole * f32::from(u8::MAX)) as u8,
    ]
}

/// Head and shoulders, and nothing around them.
fn outline(x: f32, y: f32) -> [u8; 4] {
    let inside = |([across, down], [half_width, half_height]): ([f32; 2], [f32; 2])| {
        let (dx, dy) = ((x - across) / half_width, (y - down) / half_height);
        let from_the_edge = (1.0 - dx.hypot(dy)) * half_width.min(half_height);
        (from_the_edge / SOFT + 0.5).clamp(0.0, 1.0)
    };
    let person = inside(HEAD).max(inside(SHOULDERS));
    let [red, green, blue, whole] = PERSON;
    [red, green, blue, (f32::from(whole) * person).round() as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_outline_is_a_person_with_nothing_around_them() {
        assert_eq!(outline(HEAD.0[0], HEAD.0[1]), PERSON);
        assert_eq!(outline(0.5, 0.97), PERSON);
        assert_eq!(outline(0.02, 0.02)[3], 0);
        let drawn = pixels(OUTLINE_SIDE, OUTLINE_SIDE, outline);
        assert_eq!(drawn.len(), (OUTLINE_SIDE * OUTLINE_SIDE * 4) as usize);
    }

    #[test]
    fn the_shade_grows_downwards() {
        let alpha = |y| shade(0.0, y)[3];
        assert_eq!((alpha(0.0), alpha(1.0)), (0, u8::MAX));
        assert!(alpha(0.3) < alpha(0.6));
    }
}
