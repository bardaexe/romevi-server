// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the switcher is on the screen: the highlighted character's words beside the tiles, and, where the
//! game's own tiles cannot be used, tiles of ours in their place. Measured as the game's HUD page is, in
//! pixels of a screen 2160 high; its width is what the screen's shape makes it.

use romevi_game::ui::screen_text::{Align, Text};
use romevi_game::ui::switch_tiles::fields::Tile;
use romevi_session::gameui::switcher::Entry;

use super::tiles::TILES;

/// The screen's height in the pixels of this file.
const HEIGHT: f32 = 2160.0;
/// The texts' own sizes are of a screen 1080 high and are laid out for its usual width.
const TEXT_HEIGHT: f32 = 1080.0;
const TEXT_WIDTH: f32 = 1920.0;
/// A tile's side, and the line around its picture.
const SIDE: f32 = 180.0;
const LINE: f32 = 4.0;
/// The room to the right of the tiles, and from their top to the screen's bottom.
const RIGHT: f32 = 64.0;
const FROM_BOTTOM: f32 = 236.0;
/// The room between the words and the tiles.
const WORDS_GAP: f32 = 16.0;
/// The words' tops under the tiles' top.
const NAME_TOP: f32 = 52.0;
const LINE_TOP: f32 = 104.0;
const NAME_SIZE: f32 = 20.0;
const LINE_SIZE: f32 = 16.0;
/// The colours: red, green, blue, alpha. A tile's line and ground are light when it is marked.
const WHOLE: [u8; 4] = [255, 255, 255, 255];
const DARK_LINE: [u8; 4] = [20, 20, 22, 255];
const LIGHT_GROUND: [u8; 4] = [255, 255, 255, 51];
const DARK_GROUND: [u8; 4] = [16, 16, 18, 51];
/// Over the picture of a locked one.
const SHUT: [u8; 4] = [16, 16, 18, 204];
const SOFTER: [u8; 4] = [214, 214, 214, 255];

/// The switcher on this frame: every character, the highlighted one's place, and who is on the tiles.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shown<'a> {
    pub(super) entries: &'a [Entry],
    pub(super) highlight: usize,
    pub(super) tiles: &'a [Tile],
}

/// What a box shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shows {
    White,
    /// The picture of the tile at this place.
    Portrait(usize),
}

/// A box on the screen: its middle and its size, 0 to 1 of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Block {
    pub(super) shows: Shows,
    pub(super) middle: [f32; 2],
    pub(super) size: [f32; 2],
    pub(super) colour: [u8; 4],
}

/// The left edge of the tiles on a screen `width` wide.
fn tiles_left(tiles: usize, width: f32) -> f32 {
    width - RIGHT - SIDE * tiles as f32
}

/// Tiles of ours, from the back to the front, on a screen `aspect` times as wide as high.
pub(super) fn blocks(shown: &Shown, aspect: f32) -> Vec<Block> {
    let width = HEIGHT * aspect;
    let top = HEIGHT - FROM_BOTTOM;
    let mut blocks = Vec::new();
    let mut put = |shows, [left, top, wide, high]: [f32; 4], colour| {
        blocks.push(Block {
            shows,
            middle: [(left + wide / 2.0) / width, (top + high / 2.0) / HEIGHT],
            size: [wide / width, high / HEIGHT],
            colour,
        });
    };
    let first = tiles_left(shown.tiles.len(), width);
    for (place, tile) in shown.tiles.iter().enumerate() {
        let left = first + SIDE * place as f32;
        let (line, ground) = match tile.marked {
            true => (WHOLE, LIGHT_GROUND),
            false => (DARK_LINE, DARK_GROUND),
        };
        let far = SIDE - LINE;
        for edge in [
            [left, top, SIDE, LINE],
            [left, top + far, SIDE, LINE],
            [left, top + LINE, LINE, far - LINE],
            [left + far, top + LINE, LINE, far - LINE],
        ] {
            put(Shows::White, edge, line);
        }
        let inside = [left + LINE, top + LINE, far - LINE, far - LINE];
        put(Shows::White, inside, ground);
        put(Shows::Portrait(place), inside, WHOLE);
        if tile.locked {
            put(Shows::White, inside, SHUT);
        }
    }
    blocks
}

/// The highlighted one's name, with its number when there are more than the tiles show, and its line or
/// why it is locked: they end left of the tiles, where the game's own words for its switch stand.
pub(super) fn words(shown: &Shown, aspect: f32) -> Vec<Text> {
    let Some(entry) = shown.entries.get(shown.highlight) else {
        return Vec::new();
    };
    let width = HEIGHT * aspect;
    // The game stretches a text with its screen: smaller on a wider one, it is not too wide.
    let shape = (TEXT_WIDTH / TEXT_HEIGHT / aspect).min(1.0);
    let text = |text: &str, face, under: f32, size: f32, colour| Text {
        text: text.to_owned(),
        x: (tiles_left(shown.tiles.len(), width) - WORDS_GAP) / width,
        y: (HEIGHT - FROM_BOTTOM + under) / HEIGHT,
        size: size * shape,
        face,
        colour,
        align: Align::Right,
        shadow: true,
        ..Text::default()
    };
    let count = shown.entries.len();
    let name = if count > TILES {
        format!("{}  {}/{count}", entry.name, shown.highlight + 1)
    } else {
        entry.name.clone()
    };
    let line = entry.locked.as_deref().filter(|why| !why.is_empty());
    let line = line.unwrap_or(&entry.line);
    let mut words = vec![text(&name, "bold", NAME_TOP, NAME_SIZE, WHOLE)];
    if !line.is_empty() {
        words.push(text(line, "regular", LINE_TOP, LINE_SIZE, SOFTER));
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 16:9 screen, and one of the widest.
    const WIDE: f32 = 16.0 / 9.0;
    const WIDEST: f32 = 32.0 / 9.0;

    fn entries(count: u32) -> Vec<Entry> {
        (1..=count)
            .map(|key| Entry {
                key,
                name: format!("Character {key}"),
                line: "A line".to_owned(),
                look: None,
                picture: None,
                locked: None,
                current: key == 1,
            })
            .collect()
    }

    fn tile(marked: bool, locked: bool) -> Tile {
        Tile {
            picture: (1, 2),
            marked,
            locked,
        }
    }

    fn shown<'a>(entries: &'a [Entry], highlight: usize, tiles: &'a [Tile]) -> Shown<'a> {
        Shown {
            entries,
            highlight,
            tiles,
        }
    }

    #[test]
    fn the_tiles_are_square_side_by_side_in_the_corner() {
        let (all, tiles) = (entries(2), [tile(true, false), tile(false, false)]);
        for aspect in [4.0 / 3.0, WIDE, WIDEST] {
            let blocks = blocks(&shown(&all, 0, &tiles), aspect);
            let portrait = |place| {
                let shows = Shows::Portrait(place);
                let found = blocks.iter().find(|block| block.shows == shows);
                *found.expect("a portrait")
            };
            let (left, right) = (portrait(0), portrait(1));
            let [wide, high] = left.size;
            assert!((wide * aspect - high).abs() < 1e-4, "square");
            let apart = (right.middle[0] - left.middle[0]) * aspect * HEIGHT;
            assert!((apart - SIDE).abs() < 0.1, "{apart}");
            assert!(right.middle[0] + wide / 2.0 < 1.0);
            assert!(left.middle[1] > 0.5 && left.middle[1] + high / 2.0 < 1.0);
        }
    }

    #[test]
    fn a_marked_tile_has_the_light_line_and_a_locked_one_is_darkened_in_front() {
        let all = entries(1);
        let one = |tile| blocks(&shown(&all, 0, &[tile]), WIDE);
        assert_eq!(one(tile(true, false))[0].colour, WHOLE);
        assert_eq!(one(tile(false, false))[0].colour, DARK_LINE);
        let last = one(tile(true, true)).pop().expect("blocks");
        assert_eq!((last.shows, last.colour), (Shows::White, SHUT));
    }

    #[test]
    fn the_words_are_the_highlighted_ones_and_end_left_of_the_tiles() {
        let mut all = entries(2);
        all[1].locked = Some("In prison".to_owned());
        let tiles = [tile(false, false), tile(true, true)];
        let texts = words(&shown(&all, 1, &tiles), WIDE);
        assert_eq!(texts[0].text, "Character 2");
        assert_eq!(texts[1].text, "In prison");
        let first = blocks(&shown(&all, 1, &tiles), WIDE)[0];
        assert!(texts[0].x < first.middle[0] - first.size[0] / 2.0);
        // Locked without a word, it keeps its line.
        all[1].locked = Some(String::new());
        assert_eq!(words(&shown(&all, 1, &tiles), WIDE)[1].text, "A line");
    }

    #[test]
    fn with_more_than_the_tiles_show_the_name_says_which_it_is() {
        let tiles = [tile(true, false), tile(false, false)];
        let texts = words(&shown(&entries(5), 3, &tiles), WIDE);
        assert_eq!(texts[0].text, "Character 4  4/5");
        assert!(words(&shown(&[], 0, &[]), WIDE).is_empty());
    }
}
