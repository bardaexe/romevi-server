// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The texts drawn every frame: the letters `romevi_game::ui::screen_text::sprites` works out
//! within the frame's budget, one sprite each with the game's sprite native, from the fonts'
//! pages in the game's picture store. Letters left out over the budget are told in the log now
//! and then.

use romevi_game::natives::float;
use romevi_game::ui::screen_text::{self, MOST_SPRITES, Sprite, store};

use crate::game::{Game, native};

/// Frames between two lines in the log about letters left out.
const TELL_EVERY: u32 = 600;
/// A sprite's heading: text is drawn upright.
const UPRIGHT: f32 = 0.0;

/// What the log was told of letters left out over the frame's budget.
pub(super) struct Told {
    left_out: usize,
    frames: u32,
}

impl Told {
    pub(super) const fn new() -> Self {
        Self {
            left_out: 0,
            frames: TELL_EVERY,
        }
    }

    /// This frame left out `left_out` letters: one line when that changed, at most every
    /// [`TELL_EVERY`] frames.
    fn frame(&mut self, left_out: usize) {
        self.frames = self.frames.saturating_add(1);
        if left_out == self.left_out || self.frames < TELL_EVERY {
            return;
        }
        if left_out > 0 {
            tracing::warn!(
                "screen text: {left_out} letters went over the limit of {MOST_SPRITES} a frame and were left out ({})",
                screen_text::status()
            );
        } else {
            tracing::info!("screen text: every text fits in a frame again");
        }
        (self.left_out, self.frames) = (left_out, 0);
    }
}

/// Every resource's texts, drawn this frame when `shown` (the player is in the world, and no
/// loading screen and none of the game's menus is up). Inside the framework's script scope, in its tick.
pub(crate) fn tick(game: &Game, shown: bool) {
    let mut screen = super::screen();
    if !shown || screen.texts.is_empty() {
        screen.told.frame(0);
        return;
    }
    let Some(atlas) = screen_text::fonts() else {
        return;
    };
    let Some(pages) = store::pages(game.image()) else {
        return;
    };
    let plan = screen_text::sprites::plan(atlas, screen.texts.each(), MOST_SPRITES);
    for sprite in &plan.sprites {
        if let Some(&(key, hash)) = pages.get(sprite.quad.page) {
            draw_sprite(game, (key, hash), sprite);
        }
    }
    screen.told.frame(plan.left_out);
}

/// The framework's own texts, over everything drawn before them: this frame only.
pub(crate) fn draw_now(game: &Game, texts: &[screen_text::Text]) {
    let Some(atlas) = screen_text::fonts() else {
        return;
    };
    let Some(pages) = store::pages(game.image()) else {
        return;
    };
    for sprite in &screen_text::sprites::plan(atlas, texts.iter(), MOST_SPRITES).sprites {
        if let Some(&page) = pages.get(sprite.quad.page) {
            draw_sprite(game, page, sprite);
        }
    }
}

/// One letter or picture: `_DRAW_SCRIPT_SPRITE_WITH_UV` with the page's key and texture hash, its middle and
/// size (0 to 1 of the screen), upright, in its colour, and its part of the page.
pub(crate) fn draw_sprite(game: &Game, (key, hash): (u64, u32), sprite: &Sprite) {
    let quad = &sprite.quad;
    let [red, green, blue, alpha] = sprite.colour;
    let cells = [
        key,
        u64::from(hash),
        float(quad.x),
        float(quad.y),
        float(quad.width),
        float(quad.height),
        float(UPRIGHT),
        u64::from(red),
        u64::from(green),
        u64::from(blue),
        u64::from(alpha),
        float(quad.uv[0]),
        float(quad.uv[1]),
        float(quad.uv[2]),
        float(quad.uv[3]),
    ];
    // SAFETY: no cell is an address: the first is the picture's 64-bit key in the store and the
    // second its texture's hash, as the native takes them for a picture of the store; the rest
    // are numbers.
    unsafe { game.raw(native!("_DRAW_SCRIPT_SPRITE_WITH_UV"), &cells) };
}
