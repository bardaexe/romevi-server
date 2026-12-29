// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the switcher is on the screen: how many tiles there is room for, tiles of ours for a row longer
//! than the game's own two and where those cannot be used, and the words a script asked for beside them.
//! Places and colours are the ones of the game's own tiles, measured on its picture on 2026-12-29, in pixels of a
//! screen 2160 high; its width is what the screen's shape makes it.

use romevi_game::ui::screen_text::{Align, Text};
use romevi_game::ui::switch_tiles::fields::Tile;
use romevi_session::gameui::switcher::{Entry, Options};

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
const FROM_BOTTOM: f32 = 210.0;
/// What a row leaves free at the screen's left, where the game's map is, and for the words beside it.
const LEFT_FREE: f32 = 760.0;
const WORDS_FREE: f32 = 900.0;
/// The room between the words and the tiles.
const WORDS_GAP: f32 = 16.0;
/// The words' tops under the tiles' top.
const NAME_TOP: f32 = 52.0;
const LINE_TOP: f32 = 104.0;
const NAME_SIZE: f32 = 20.0;
const LINE_SIZE: f32 = 16.0;
/// The colours: red, green, blue, alpha. A tile's line and ground are light when it is marked.
const WHOLE: [u8; 4] = [255, 255, 255, 255];
const LIGHT_LINE: [u8; 4] = [249, 249, 249, 255];
const DARK_LINE: [u8; 4] = [32, 32, 44, 255];
const LIGHT_GROUND: [u8; 4] = [249, 249, 249, 51];
const DARK_GROUND: [u8; 4] = [32, 32, 44, 51];
/// Over the picture of a locked one.
const SHUT: [u8; 4] = [32, 32, 44, 204];
const SOFTER: [u8; 4] = [214, 214, 214, 255];

/// The switcher on this frame: every character, the highlighted one's place, and who is on the tiles.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shown<'a> {
    pub(super) entries: &'a [Entry],
    pub(super) highlight: usize,
    pub(super) tiles: &'a [Tile],
    /// What is shown beside the tiles.
    pub(super) options: Options,
    /// How far it came up or is still there, 0 to 1.
    pub(super) shade: f32,
}

impl Shown<'_> {
    fn shaded(&self, [red, green, blue, whole]: [u8; 4]) -> [u8; 4] {
        let whole = f32::from(whole) * self.shade.clamp(0.0, 1.0);
        [red, green, blue, whole.round() as u8]
    }
}

/// How many of `count` tiles are shown at once: as many as a script says, and as there is room for.
pub(super) fn visible(count: usize, options: &Options, aspect: f32) -> usize {
    let words = options.name || options.line || options.counter;
    let free = LEFT_FREE + if words { WORDS_FREE } else { 0.0 };
    let room = ((HEIGHT * aspect - RIGHT - free) / SIDE).max(1.0) as usize;
    let slots = options
        .slots
        .map_or(usize::MAX, |slots| usize::from(slots.get()));
    count.min(room).min(slots)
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
            colour: shown.shaded(colour),
        });
    };
    let first = tiles_left(shown.tiles.len(), width);
    for (place, tile) in shown.tiles.iter().enumerate() {
        let left = first + SIDE * place as f32;
        let (line, ground) = match tile.marked {
            true => (LIGHT_LINE, LIGHT_GROUND),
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

/// What a script asked for beside the tiles: the highlighted one's name, which of how many it is, and its
/// line or why it is locked. They end left of the tiles, where the game's own words for its switch stand.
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
        colour: shown.shaded(colour),
        align: Align::Right,
        shadow: true,
        ..Text::default()
    };
    let count = shown.entries.len();
    let options = shown.options;
    let counter = format!("{}/{count}", shown.highlight + 1);
    let name = [
        options.name.then_some(entry.name.as_str()),
        options.counter.then_some(counter.as_str()),
    ];
    let name: Vec<&str> = name
        .into_iter()
        .flatten()
        .filter(|word| !word.is_empty())
        .collect();
    let line = entry.locked.as_deref().filter(|why| !why.is_empty());
    let line = line.unwrap_or(&entry.line);
    let mut words = Vec::new();
    if !name.is_empty() {
        words.push(text(&name.join("  "), "bold", NAME_TOP, NAME_SIZE, WHOLE));
    }
    if options.line && !line.is_empty() {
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
            options: Options {
                name: true,
                line: true,
                ..Options::default()
            },
            shade: 1.0,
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
        assert_eq!(one(tile(true, false))[0].colour, LIGHT_LINE);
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
    fn only_what_a_script_asked_for_stands_beside_the_tiles() {
        let (all, tiles) = (entries(5), [tile(true, false), tile(false, false)]);
        let said = |name, line, counter| -> Vec<String> {
            let options = Options {
                name,
                line,
                counter,
                slots: None,
            };
            let shown = Shown {
                options,
                ..shown(&all, 3, &tiles)
            };
            let words = words(&shown, WIDE).into_iter();
            words.map(|text| text.text).collect()
        };
        assert!(said(false, false, false).is_empty());
        assert_eq!(said(true, false, false), ["Character 4"]);
        assert_eq!(said(false, false, true), ["4/5"]);
        assert_eq!(said(true, true, true), ["Character 4  4/5", "A line"]);
        assert!(words(&shown(&[], 0, &[]), WIDE).is_empty());
    }

    #[test]
    fn every_character_is_shown_that_there_is_room_for_and_a_script_may_say_fewer() {
        let none = Options::default();
        assert_eq!(visible(12, &none, WIDE), 12);
        let most = visible(1000, &none, WIDE);
        assert!((12..40).contains(&most), "{most}");
        assert!(visible(1000, &none, WIDEST) > most);
        let words = Options { name: true, ..none };
        assert!(visible(1000, &words, WIDE) < most);
        let slots = |slots| Options {
            slots: std::num::NonZeroU16::new(slots),
            ..none
        };
        assert_eq!(visible(12, &slots(3), WIDE), 3);
        // More slots than characters: there are no empty ones, as the game's own switch has none.
        assert_eq!(visible(2, &slots(9), WIDE), 2);
        assert_eq!(visible(1000, &slots(999), WIDE), most);
        // A narrow screen still shows one.
        assert_eq!(visible(5, &words, 0.5), 1);
    }

    #[test]
    fn it_comes_up_and_goes_by_its_shade() {
        let (all, tiles) = (entries(1), [tile(true, false)]);
        let half = Shown {
            shade: 0.5,
            ..shown(&all, 0, &tiles)
        };
        assert_eq!(blocks(&half, WIDE)[0].colour, [249, 249, 249, 128]);
        assert_eq!(words(&half, WIDE)[0].colour[3], 128);
    }
}
