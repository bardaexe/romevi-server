// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The two tiles of the game's own switch on this frame: which characters are on them, and whether the
//! game's HUD shows them or our drawing of the same has to.
//!
//! The story's hand on the tiles is held back on every server, with characters or without: nobody of
//! the story's is ever on them there.

use std::time::{Duration, Instant};

use romevi_game::ui::switch_tiles::{self, fields::Tile, moods, story};
use serde_json::json;

use crate::game::{Game, native};

/// How many characters the game's switch shows at once: its page has two tiles.
pub(super) const TILES: usize = 2;
/// How often the story's hand on the tiles is looked at.
const CHECK_EVERY: Duration = Duration::from_secs(1);
/// The screen effect the story puts over the world while its switch is up.
const EFFECT: u32 = 0x9BF2_2E99;
/// The audio flag it sets meanwhile, which holds the world's sound down.
const QUIET_WORLD: i32 = 38;

/// The first of the characters on the tiles: the one before stays, unless the highlighted one would not
/// be seen.
pub(super) fn first_shown(before: usize, highlight: usize, count: usize) -> usize {
    let last = count.saturating_sub(TILES);
    let nearest = highlight.saturating_sub(TILES - 1);
    before.clamp(nearest.min(last), highlight.min(last))
}

/// What the tiles are to us.
#[derive(Default)]
pub(super) struct Tiles {
    checked: Option<Instant>,
    held: Option<story::Held>,
    /// The game's own switch is up with ours on it.
    shown: bool,
    /// The game's own could not be used: ours is drawn for the rest of the session.
    unusable: bool,
    /// The effect and the sound of an open switch are on.
    around: bool,
    /// The log heard that the story's faces under the tiles could not be hidden.
    faces: bool,
}

impl Tiles {
    /// Once a frame on a server: the story's hand held back, whenever its script is there.
    pub(super) fn hold(&mut self, game: &Game, now: Instant) {
        let rests = |at: Instant| now.saturating_duration_since(at) < CHECK_EVERY;
        if self.checked.is_some_and(rests) {
            return;
        }
        self.checked = Some(now);
        // SAFETY: inside the framework's script scope, on the game's main thread, on a server.
        let held = unsafe { story::hold(game.image()) };
        let same = self
            .held
            .is_some_and(|before| before == held || before.is_held() && held.is_held());
        if !same {
            match held {
                story::Held::Unexpected(..) | story::Held::ReadOnly => {
                    tracing::warn!(
                        "switcher: the story's own hand on the tiles is NOT held: {held:?}"
                    );
                }
                _ => tracing::info!("switcher: the story's own hand on the tiles: {held:?}"),
            }
        }
        self.held = Some(held);
    }

    /// This frame's tiles on the game's own switch. False when it cannot, and ours is to be drawn.
    pub(super) fn show(&mut self, game: &Game, tiles: &[Tile]) -> bool {
        self.around(game, true);
        let hud =
            crate::platform::features::current().is_none_or(|features| features.system("game_hud"));
        if self.unusable || !hud || !self.held.is_some_and(story::Held::is_held) {
            self.take_down(game);
            return false;
        }
        // SAFETY: inside the framework's script scope, on the game's main thread.
        if let Err(why) = unsafe { moods::hide(game.image()) }
            && !std::mem::replace(&mut self.faces, true)
        {
            tracing::warn!("switcher: the story's mood stays under each tile: {why}");
        }
        // SAFETY: inside the framework's script scope, with the story's script held back.
        match unsafe { switch_tiles::show(game.image(), tiles) } {
            Ok(()) => {
                if !std::mem::replace(&mut self.shown, true) {
                    tracing::info!("switcher: on the game's own tiles");
                }
                true
            }
            Err(why) => {
                tracing::warn!("switcher: drawn by us, not on the game's own tiles: {why}");
                self.unusable = true;
                self.take_down(game);
                false
            }
        }
    }

    /// The switcher is down.
    pub(super) fn hide(&mut self, game: &Game) {
        self.around(game, false);
        self.take_down(game);
    }

    /// The session is over: the next one looks anew.
    pub(super) fn clear(&mut self, game: &Game) {
        self.hide(game);
        *self = Self::default();
    }

    fn take_down(&mut self, game: &Game) {
        if !std::mem::take(&mut self.shown) {
            return;
        }
        // SAFETY: as in `show`.
        if let Err(why) = unsafe { switch_tiles::hide(game.image()) } {
            tracing::warn!("switcher: the game's own tiles may still be up: {why}");
        }
    }

    /// The effect over the world and its lower sound, as the story's switch has them. Its slowed time is
    /// left out: the world is everybody's.
    fn around(&mut self, game: &Game, on: bool) {
        if std::mem::replace(&mut self.around, on) == on {
            return;
        }
        let effect = if on {
            native!("_ANIMPOSTFX_PLAY_TAG")
        } else {
            // The native the story ends it with, whatever its name says.
            native!("FORCE_EXPOSURE_READBACK")
        };
        game.run(effect, &[json!(EFFECT)]);
        game.run(native!("SET_AUDIO_FLAG"), &[json!(QUIET_WORLD), json!(on)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_highlighted_one_is_always_on_a_tile_and_the_tiles_are_full() {
        for count in 1..=8 {
            let mut first = 0;
            // To the end, around it, and back again.
            let there = (0..count).chain([0]);
            for highlight in there.chain((0..count).rev()) {
                first = first_shown(first, highlight, count);
                assert!(
                    (first..first + TILES).contains(&highlight),
                    "{highlight} of {count}"
                );
                assert!(first + TILES <= count.max(TILES));
            }
        }
    }

    #[test]
    fn the_tiles_stay_while_the_highlight_moves_on_them() {
        assert_eq!(first_shown(1, 1, 5), 1);
        assert_eq!(first_shown(1, 2, 5), 1);
        assert_eq!(first_shown(1, 3, 5), 2);
        assert_eq!(first_shown(4, 0, 5), 0);
    }
}
