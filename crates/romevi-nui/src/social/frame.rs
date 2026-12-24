// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The size the social host draws at, and where the pointer is on its picture.
//!
//! The engine draws on the processor, so the picture is capped at 1080p, whatever the game's
//! frame: the game stretches it. The shape stays the frame's.

/// The largest picture the overlay is drawn at.
pub const MAX_WIDTH: u32 = 1920;
pub const MAX_HEIGHT: u32 = 1080;
/// The smallest, so a page always has room to lay itself out.
const MIN_WIDTH: u32 = 320;
const MIN_HEIGHT: u32 = 200;

/// The picture's size for a game frame of `width` x `height`: the frame's, or as much of it as
/// [`MAX_WIDTH`] x [`MAX_HEIGHT`] holds in the same shape.
pub fn fit(width: u32, height: u32) -> (u32, u32) {
    let share = (f64::from(MAX_WIDTH) / f64::from(width.max(1)))
        .min(f64::from(MAX_HEIGHT) / f64::from(height.max(1)))
        .min(1.0);
    let scaled = |length: u32| (f64::from(length) * share).round() as u32;
    (
        scaled(width).clamp(MIN_WIDTH, MAX_WIDTH),
        scaled(height).clamp(MIN_HEIGHT, MAX_HEIGHT),
    )
}

/// The compact overlay's picture is this large at most ...
const COMPACT_WIDTH: u32 = 880;
const COMPACT_HEIGHT: u32 = 640;
/// ... and at most this share of the full one's width and height.
const COMPACT_SHARE: f64 = 0.78;

/// The size of the open overlay's picture for a game frame of size `frame`.
pub fn size(compact: bool, frame: (u32, u32)) -> (u32, u32) {
    let (width, height) = fit(frame.0, frame.1);
    if !compact {
        return (width, height);
    }
    let held = |most: u32, of: u32| most.min((f64::from(of) * COMPACT_SHARE).round() as u32);
    (held(COMPACT_WIDTH, width), held(COMPACT_HEIGHT, height))
}

/// Where the open overlay lies on a game frame, in the frame's pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The open overlay's place on a game frame of size `frame`: all of it, or, `compact`, hanging
/// from the middle of its top edge.
pub fn place(compact: bool, frame: (u32, u32)) -> Place {
    if !compact {
        return Place {
            x: 0,
            y: 0,
            width: frame.0,
            height: frame.1,
        };
    }
    let (full, held) = (fit(frame.0, frame.1), size(true, frame));
    let scaled = |length: u32, of: u32, to: u32| {
        (f64::from(length) * f64::from(to) / f64::from(of)).round() as u32
    };
    let width = scaled(held.0, full.0, frame.0);
    Place {
        x: (frame.0 - width.min(frame.0)) / 2,
        y: 0,
        width,
        height: scaled(held.1, full.1, frame.1),
    }
}

impl Place {
    /// Whether `x`, `y` of the frame is on it.
    pub fn holds(&self, x: f32, y: f32) -> bool {
        let (right, bottom) = (self.x + self.width, self.y + self.height);
        x >= self.x as f32 && x < right as f32 && y >= self.y as f32 && y < bottom as f32
    }
}

/// The place `x`, `y` of a game frame of size `frame` on a picture of size `picture`, held
/// within it.
pub fn on_picture((x, y): (f32, f32), frame: (u32, u32), picture: (u32, u32)) -> (f32, f32) {
    let place = |at: f32, of: u32, to: u32| {
        let last = to.saturating_sub(1) as f32;
        (at * to as f32 / of.max(1) as f32).clamp(0.0, last)
    };
    (place(x, frame.0, picture.0), place(y, frame.1, picture.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_never_larger_than_1080p_and_keeps_the_frame_s_shape() {
        for (frame, picture) in [
            ((1920, 1080), (1920, 1080)),
            ((1280, 720), (1280, 720)),
            ((2560, 1440), (1920, 1080)),
            ((3840, 2160), (1920, 1080)),
            // Wider and taller than 16 by 9.
            ((3440, 1440), (1920, 804)),
            ((1920, 1200), (1728, 1080)),
            ((0, 0), (MIN_WIDTH, MIN_HEIGHT)),
        ] {
            assert_eq!(fit(frame.0, frame.1), picture, "{frame:?}");
        }
    }

    #[test]
    fn the_compact_overlay_hangs_from_the_middle_of_the_top_edge() {
        for (frame, picture) in [
            ((1920, 1080), (880, 640)),
            ((1280, 720), (880, 562)),
            ((1024, 640), (799, 499)),
            ((3840, 2160), (880, 640)),
        ] {
            assert_eq!(size(true, frame), picture, "{frame:?}");
        }
        assert_eq!(size(false, (3840, 2160)), (1920, 1080));
        let place = place(true, (3840, 2160));
        assert_eq!((place.x, place.y), (1040, 0));
        assert_eq!((place.width, place.height), (1760, 1280));
        assert!(place.holds(1040.0, 0.0) && place.holds(2799.0, 1279.0));
        for (x, y) in [(1039.0, 5.0), (2800.0, 5.0), (1500.0, 1280.0), (-1.0, -1.0)] {
            assert!(!place.holds(x, y), "{x}, {y}");
        }
    }

    #[test]
    fn the_full_one_covers_the_frame() {
        let place = place(false, (2560, 1440));
        assert_eq!((place.x, place.y), (0, 0));
        assert_eq!((place.width, place.height), (2560, 1440));
    }

    #[test]
    fn the_pointer_is_over_the_same_thing_on_a_smaller_picture() {
        let (frame, picture) = ((3840, 2160), (1920, 1080));
        assert_eq!(on_picture((0.0, 0.0), frame, picture), (0.0, 0.0));
        assert_eq!(on_picture((1920.0, 1080.0), frame, picture), (960.0, 540.0));
        // At and past the edge: the last pixel, never outside.
        assert_eq!(
            on_picture((3840.0, 9000.0), frame, picture),
            (1919.0, 1079.0)
        );
        assert_eq!(on_picture((-5.0, 10.0), frame, picture), (0.0, 5.0));
        assert_eq!(on_picture((5.0, 5.0), (0, 0), picture), (1919.0, 1079.0));
    }
}
