// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of laying text out and of a frame's sprites, with a face made here.

use std::collections::HashMap;

use super::atlas::{Atlas, Face, Glyph};
use super::layout::{self, Align, SCREEN_HEIGHT, SCREEN_WIDTH, Text};
use super::sprites;

/// A face at an em of 40 px: 'A' 20 wide (18 drawn), a space of 10, '?' for what it lacks, and
/// A-A kerned by -4.
fn face() -> Face {
    let glyph = |advance: f32, width: f32| Glyph {
        page: 0,
        uv: [0.0, 0.0, 0.1, 0.1],
        width,
        height: 20.0,
        left: 0.0,
        top: -20.0,
        advance,
    };
    let glyphs: HashMap<char, Glyph> = [
        ('A', glyph(20.0, 18.0)),
        (' ', glyph(10.0, 0.0)),
        ('?', glyph(16.0, 14.0)),
    ]
    .into();
    Face {
        name: "regular",
        em: 40.0,
        ascent: 30.0,
        descent: 10.0,
        glyphs,
        kerning: [(('A', 'A'), -4.0)].into(),
    }
}

/// `words` at the top left, at the face's own em.
fn text(words: &str) -> Text {
    Text {
        text: words.into(),
        x: 0.0,
        y: 0.0,
        size: 40.0,
        ..Text::default()
    }
}

fn pixels_across(value: f32) -> f32 {
    value * SCREEN_WIDTH
}

#[test]
fn letters_follow_the_advance_and_the_kerning() {
    let quads = layout::layout(&face(), &text("AA"), 0.0, 0.0);
    assert_eq!(quads.len(), 2);
    // The second A starts at 20 less 4; its middle is 9 further.
    assert!((pixels_across(quads[1].x) - 25.0).abs() < 1e-3, "{quads:?}");
    // On the baseline 30 down, 20 high: its middle 20 down.
    assert!((quads[0].y * SCREEN_HEIGHT - 20.0).abs() < 1e-3);
    assert!((pixels_across(layout::width(&face(), &text("AA"))) - 36.0).abs() < 1e-3);
    // A character the face lacks is its '?'; a space draws nothing.
    assert_eq!(
        layout::layout(&face(), &text("A \u{1E9E}"), 0.0, 0.0).len(),
        2
    );
}

#[test]
fn lines_break_wrap_and_align() {
    let mut wrapped = text("A A A");
    wrapped.wrap = 50.0 / SCREEN_WIDTH;
    wrapped.align = Align::Right;
    wrapped.x = 0.5;
    let quads = layout::layout(&face(), &wrapped, 0.0, 0.0);
    // "A A" is 50 wide: two lines, each ending at the middle of the screen.
    assert_eq!(quads.len(), 3);
    assert!(quads[2].y > quads[0].y);
    let end = pixels_across(quads[1].x + quads[1].width / 2.0);
    assert!((end - (960.0 - 20.0 + 18.0)).abs() < 1e-2, "{quads:?}");
    let mut centred = text("AA\nA");
    centred.align = Align::Centre;
    centred.x = 0.5;
    let quads = layout::layout(&face(), &centred, 0.0, 0.0);
    assert_eq!(quads.len(), 3, "a line break makes a second line");
    assert!((pixels_across(quads[2].x) - (960.0 - 10.0 + 9.0)).abs() < 1e-2);
    wrapped.size = 80.0;
    assert!(
        (pixels_across(layout::width(&face(), &wrapped)) - 40.0).abs() < 1e-3,
        "at twice the size one A a line"
    );
}

fn atlas() -> Atlas {
    Atlas {
        side: 512,
        pages: vec![],
        faces: vec![face()],
    }
}

#[test]
fn an_outline_draws_four_dark_copies_and_a_shadow_one() {
    let plain = sprites::plan(&atlas(), [text("AA")].iter(), 300);
    assert_eq!(plain.sprites.len(), 2);
    let mut outlined = text("AA");
    outlined.outline = true;
    outlined.colour = [255, 0, 0, 200];
    let plan = sprites::plan(&atlas(), [outlined].iter(), 300);
    assert_eq!(plan.sprites.len(), 10);
    assert!(
        plan.sprites[..8]
            .iter()
            .all(|sprite| sprite.colour == [0, 0, 0, 200])
    );
    assert_eq!(
        plan.sprites[9].colour,
        [255, 0, 0, 200],
        "the text's own is on top"
    );
    let mut shadowed = text("AA");
    shadowed.shadow = true;
    let plan = sprites::plan(&atlas(), [shadowed].iter(), 300);
    assert_eq!(plan.sprites.len(), 4);
    assert_eq!(plan.sprites[0].colour, [0, 0, 0, 191]);
    let offset = (plan.sprites[0].quad.x - plan.sprites[2].quad.x) * SCREEN_WIDTH;
    assert!((offset - 40.0 / 24.0).abs() < 1e-3, "{offset}");
}

#[test]
fn a_text_that_does_not_fit_the_budget_is_left_out_whole() {
    let texts = [text("AAA"), text("AAAA"), text("A")];
    let plan = sprites::plan(&atlas(), texts.iter(), 5);
    // Three fit; four would make seven; the last one fits after it.
    assert_eq!(plan.sprites.len(), 4);
    assert_eq!(plan.left_out, 4);
    assert_eq!(sprites::plan(&atlas(), texts.iter(), 300).left_out, 0);
}
