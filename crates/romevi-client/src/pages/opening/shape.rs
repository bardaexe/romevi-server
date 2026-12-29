// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the opening is drawn with: rectangles with round corners, plain or filled with a part of a
//! picture. `crate::pages::compose` gives each to its shader as it is.

/// A colour as the shader takes it: red, green, blue (sRGB, not premultiplied) and how opaque.
pub(crate) type Colour = [f32; 4];

pub(crate) const WHITE: Colour = [1.0, 1.0, 1.0, 1.0];

/// One rectangle of a frame. The shader's constants begin with it (`compose/shapes.rs`): its
/// fields and their order are the shader's.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shape {
    /// Left, top, right and bottom, in the frame's pixels.
    pub(crate) rect: [f32; 4],
    /// The part of the picture that fills it: left, top, right and bottom, from 0 to 1.
    pub(crate) part: [f32; 4],
    /// Its colour; what a picture's colours are multiplied with.
    pub(crate) colour: Colour,
    /// The radius of its two upper corners, and of its two lower ones, in pixels.
    pub(crate) radii: [f32; 2],
    /// 1 when a picture fills it, else 0.
    pub(crate) picture: u32,
}

/// A plain rectangle with these corners.
pub(crate) fn rounded(rect: [f32; 4], radii: [f32; 2], colour: Colour) -> Shape {
    Shape {
        rect,
        part: [0.0; 4],
        colour,
        radii,
        picture: 0,
    }
}

/// `over` on `base`, `share` of it there: an opaque colour. Blended here and not by the graphics
/// card, it is the same colour in SDR and in HDR.
pub(in crate::pages) fn blend(base: Colour, over: Colour, share: f32) -> Colour {
    let share = over[3] * share.clamp(0.0, 1.0);
    let mixed = |channel: usize| base[channel] + (over[channel] - base[channel]) * share;
    [mixed(0), mixed(1), mixed(2), 1.0]
}

/// The colour `0xRRGGBB`, this opaque.
pub(super) const fn hex(rgb: u32, opacity: f32) -> Colour {
    const LARGEST: f32 = 255.0;
    [
        ((rgb >> 16) & 0xff) as f32 / LARGEST,
        ((rgb >> 8) & 0xff) as f32 / LARGEST,
        (rgb & 0xff) as f32 / LARGEST,
        opacity,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_see_through_colour_becomes_an_opaque_one() {
        let half = blend(hex(0x00_00_00, 1.0), hex(0xff_ff_ff, 0.5), 1.0);
        assert_eq!(half, [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(blend(half, WHITE, 0.0), half);
    }
}
