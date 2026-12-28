// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where everything of the switcher is on the screen: a row of portraits at the bottom, the
//! highlighted one larger and framed, its name and line under it, a mark under who the player is.
//! Measured in pixels of a screen 1080 high; its width is what the screen's shape makes it.

use romevi_game::ui::screen_text::{Align, Text};
use romevi_session::gameui::switcher::Entry;

/// The screen's height in the pixels of this file, and the shape texts are laid out for.
const HEIGHT: f32 = 1080.0;
const TEXT_WIDTH: f32 = 1920.0;
/// A portrait's side, the highlighted one's, and the room between two.
const SIDE: f32 = 132.0;
const LARGE: f32 = 172.0;
const GAP: f32 = 18.0;
/// The most of the screen's width a row takes before it is drawn smaller.
const MOST_WIDTH: f32 = 0.86;
/// Where the portraits stand, and what is under them.
const FLOOR: f32 = 940.0;
const FRAME: f32 = 4.0;
const MARK: f32 = 5.0;
const MARK_GAP: f32 = 7.0;
const NAME_TOP: f32 = 958.0;
const LINE_TOP: f32 = 998.0;
const NAME_SIZE: f32 = 34.0;
const LINE_SIZE: f32 = 22.0;
/// How much of the screen's bottom the shade covers.
const SHADE: f32 = 460.0;
/// The colours: red, green, blue, alpha.
const WHOLE: [u8; 4] = [255, 255, 255, 255];
const ASIDE: [u8; 4] = [188, 188, 188, 255];
const LOCKED: [u8; 4] = [84, 84, 88, 255];
const BLACK: [u8; 4] = [0, 0, 0, 215];
const GROUND: [u8; 4] = [38, 40, 46, 235];
const SOFTER: [u8; 4] = [214, 214, 214, 255];

/// What a box shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shows {
    White,
    Shade,
    /// What is behind a portrait: the game's have nothing behind the person.
    Ground,
    /// The portrait of the entry at this place.
    Entry(usize),
}

/// A box on the screen: its middle and its size, 0 to 1 of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Block {
    pub(super) shows: Shows,
    pub(super) middle: [f32; 2],
    pub(super) size: [f32; 2],
    pub(super) colour: [u8; 4],
}

/// The boxes from the back to the front, and the texts over them.
#[derive(Debug, Default)]
pub(super) struct Scene {
    pub(super) blocks: Vec<Block>,
    pub(super) texts: Vec<Text>,
}

/// The switcher on a screen `aspect` times as wide as high, `highlight` a place in `entries`.
pub(super) fn scene(entries: &[Entry], highlight: usize, aspect: f32) -> Scene {
    let width = HEIGHT * aspect;
    let mut scene = Scene::default();
    let mut put = |shows, [left, top, wide, high]: [f32; 4], colour| {
        scene.blocks.push(Block {
            shows,
            middle: [(left + wide / 2.0) / width, (top + high / 2.0) / HEIGHT],
            size: [wide / width, high / HEIGHT],
            colour,
        });
    };
    put(Shows::Shade, [0.0, HEIGHT - SHADE, width, SHADE], BLACK);
    let count = entries.len() as f32;
    let row = count * SIDE + (LARGE - SIDE) + (count - 1.0) * GAP;
    let scale = (width * MOST_WIDTH / row).min(1.0);
    let mut left = (width - row * scale) / 2.0;
    let mut under = width / 2.0;
    for (place, entry) in entries.iter().enumerate() {
        let on = place == highlight;
        let side = scale * if on { LARGE } else { SIDE };
        let top = FLOOR - side;
        if on {
            under = left + side / 2.0;
            let around = side + 2.0 * FRAME;
            let frame = [left - FRAME, top - FRAME, around, around];
            put(Shows::White, frame, WHOLE);
        }
        let colour = match (&entry.locked, on) {
            (Some(_), _) => LOCKED,
            (None, true) => WHOLE,
            (None, false) => ASIDE,
        };
        put(Shows::Ground, [left, top, side, side], GROUND);
        put(Shows::Entry(place), [left, top, side, side], colour);
        if entry.current {
            let mark = [left, FLOOR + MARK_GAP, side, MARK];
            put(Shows::White, mark, WHOLE);
        }
        left += side + GAP * scale;
    }
    if let Some(entry) = entries.get(highlight) {
        scene.texts = words(entry, under / width, aspect);
    }
    scene
}

/// The highlighted entry's name, and its line or why it is locked, around `x` (0 to 1).
fn words(entry: &Entry, x: f32, aspect: f32) -> Vec<Text> {
    let text = |text: &str, face, top: f32, size, colour| Text {
        text: text.to_owned(),
        x,
        y: top / HEIGHT,
        size,
        face,
        colour,
        align: Align::Centre,
        shadow: true,
        ..Text::default()
    };
    let line = entry.locked.as_deref().filter(|why| !why.is_empty());
    let line = line.unwrap_or(&entry.line);
    // The game stretches a text with its screen: smaller on a wider one, it is not too wide.
    let shape = (TEXT_WIDTH / HEIGHT / aspect).min(1.0);
    let mut words = vec![text(
        &entry.name,
        "bold",
        NAME_TOP,
        NAME_SIZE * shape,
        WHOLE,
    )];
    if !line.is_empty() {
        words.push(text(line, "regular", LINE_TOP, LINE_SIZE * shape, SOFTER));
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

    fn portraits(scene: &Scene) -> Vec<Block> {
        let portrait = |block: &&Block| matches!(block.shows, Shows::Entry(_));
        scene.blocks.iter().filter(portrait).copied().collect()
    }

    #[test]
    fn the_row_is_in_the_middle_square_and_on_the_screen() {
        for aspect in [4.0 / 3.0, WIDE, WIDEST] {
            for count in 1..=8 {
                let shown = portraits(&scene(&entries(count), 0, aspect));
                assert_eq!(shown.len() as u32, count);
                let (first, last) = (shown[0], shown[shown.len() - 1]);
                let left = first.middle[0] - first.size[0] / 2.0;
                let right = last.middle[0] + last.size[0] / 2.0;
                assert!((left + right - 1.0).abs() < 1e-3, "{count} at {aspect}");
                assert!(left > 0.05, "{count} at {aspect}: {left}");
                let [wide, high] = first.size;
                assert!((wide * aspect - high).abs() < 1e-4, "square");
                assert!(first.middle[1] + high / 2.0 < 1.0);
            }
        }
    }

    #[test]
    fn the_highlighted_one_is_larger_and_its_words_are_under_it() {
        let scene = scene(&entries(3), 2, WIDE);
        let shown = portraits(&scene);
        assert!(shown[2].size[0] > shown[1].size[0]);
        assert_eq!(scene.texts[0].text, "Character 3");
        assert!((scene.texts[0].x - shown[2].middle[0]).abs() < 1e-5);
    }

    #[test]
    fn a_locked_one_is_dark_and_says_why_in_place_of_its_line() {
        let mut all = entries(2);
        all[1].locked = Some("In prison".to_owned());
        let shown = scene(&all, 1, WIDE);
        assert_eq!(shown.texts[1].text, "In prison");
        assert_eq!(portraits(&shown)[1].colour, LOCKED);
        // Locked without a word, it keeps its line.
        all[1].locked = Some(String::new());
        assert_eq!(scene(&all, 1, WIDE).texts[1].text, "A line");
    }
}
