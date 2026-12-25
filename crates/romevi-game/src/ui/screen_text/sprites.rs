// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837): `mods/sixm/src/screen_text.rs` (`MOST_SPRITES`, and from `draw` the outline's and
// the shadow's copies and the frame's budget). Changed by the ROME VI contributors, 2026: what a
// frame draws is worked out here as values and drawn by the framework; the offsets and the
// shadow's alpha named, names written out, a file of its own.

//! What one frame draws of every text: one sprite a letter, four dark copies under it for an
//! outline or one for a shadow, within a budget of sprites for all texts together. A text that
//! does not fit in what is left is left out whole, never cut off mid-word.

use super::atlas::Atlas;
use super::layout::{self, Quad, Text};

/// The most sprites text draws in a frame, all resources together: the game draws some 400 script
/// sprites a frame for every script together.
pub const MOST_SPRITES: usize = 300;
/// An outline's and a shadow's offset in pixels: a text's size over this, at least one.
const OFFSET_PER_SIZE: f32 = 24.0;
/// A shadow's alpha is the text's times three quarters.
const SHADOW_ALPHA_TIMES: u16 = 3;
const SHADOW_ALPHA_OVER: u16 = 4;
/// The four corners an outline's copies are moved to.
const CORNERS: [(f32, f32); 4] = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];

/// One letter to draw, in a colour (red, green, blue, alpha).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    pub quad: Quad,
    pub colour: [u8; 4],
}

/// One frame's sprites, and how many were left out over the budget.
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub sprites: Vec<Sprite>,
    pub left_out: usize,
}

/// The sprites of `texts` within `most`, in order: a text that does not fit is left out whole.
pub fn plan<'a>(atlas: &Atlas, texts: impl Iterator<Item = &'a Text>, most: usize) -> Plan {
    let mut plan = Plan::default();
    for text in texts {
        let Some(face) = atlas.face(text.face) else {
            continue;
        };
        let sprites: Vec<Sprite> = passes(text)
            .into_iter()
            .flat_map(|(dx, dy, colour)| {
                layout::layout(face, text, dx, dy)
                    .into_iter()
                    .map(move |quad| Sprite { quad, colour })
            })
            .collect();
        if plan.sprites.len() + sprites.len() > most {
            plan.left_out += sprites.len();
            continue;
        }
        plan.sprites.extend(sprites);
    }
    plan
}

/// Each copy of a text drawn: its offset in pixels and colour, the text's own last (on top).
fn passes(text: &Text) -> Vec<(f32, f32, [u8; 4])> {
    let offset = (text.size / OFFSET_PER_SIZE).max(1.0);
    let alpha = text.colour[3];
    let mut passes = Vec::new();
    if text.outline {
        let dark = [0, 0, 0, alpha];
        passes.extend(CORNERS.map(|(x, y)| (x * offset, y * offset, dark)));
    } else if text.shadow {
        let shadow = (u16::from(alpha) * SHADOW_ALPHA_TIMES / SHADOW_ALPHA_OVER) as u8;
        passes.push((offset, offset, [0, 0, 0, shadow]));
    }
    passes.push((0.0, 0.0, text.colour));
    passes
}
