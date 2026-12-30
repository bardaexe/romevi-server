// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where everything of a card goes, and its shapes in a frame. Lengths are the page's pixels, as the
//! overlay's own.

use super::paint::{BUTTONS, HEADING, NOTE, Words};
use super::table::View;
use super::{Answer, Place};
use crate::pages::notice::Panel;
use crate::pages::opening::{
    ACCENT, BUTTON, BUTTON_GAP, Colour, FILL_2, LINE_2, PAGE, PANEL_RADIUS, Scale, Shape, TEXT,
    TEXT_2, blend, button, rounded,
};

/// A panel's room around its words, the least it is wide, and the gaps under its heading and its note.
const SIDE: f32 = 32.0;
const EDGE: f32 = 28.0;
const NARROWEST: f32 = 360.0;
const UNDER_HEADING: f32 = 8.0;
const UNDER_NOTE: f32 = 24.0;
/// The strip's room around its words, the gap between them, and how far it hangs from the top.
const STRIP_SIDE: f32 = 16.0;
const STRIP_EDGE: f32 = 10.0;
const STRIP_GAP: f32 = 8.0;
const STRIP_TOP: f32 = 24.0;
/// How far it moves to its place as it comes.
const MOVES: f32 = 8.0;
/// How opaque it is over the game.
const OPAQUE: f32 = 0.94;

/// Where the parts of a card are on a frame: left, top, right and bottom.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::pages) struct Room {
    panel: [f32; 4],
    heading: (f32, f32),
    note: (f32, f32),
    buttons: Vec<[f32; 4]>,
}

/// The place of `view` with its `words` on a frame of size `size`.
pub(in crate::pages) fn room(view: &View, words: &Words, size: (u32, u32)) -> Room {
    let scale = Scale::of(size);
    let (heading, note) = (words.sheet.size(HEADING), words.sheet.size(NOTE));
    match view.card.place {
        Place::Strip => strip(scale, heading, note, size),
        Place::Middle => middle(scale, (heading, note), view.card.answers.len(), size),
    }
}

fn strip(scale: Scale, heading: (f32, f32), note: (f32, f32), size: (u32, u32)) -> Room {
    let (side, edge) = (scale.px(STRIP_SIDE), scale.px(STRIP_EDGE));
    let gap = if note.0 > 0.0 {
        scale.px(STRIP_GAP)
    } else {
        0.0
    };
    let tall = heading.1.max(note.1);
    let wide = heading.0 + gap + note.0 + 2.0 * side;
    let left = ((size.0 as f32 - wide) / 2.0).round();
    let top = scale.px(STRIP_TOP);
    Room {
        panel: [left, top, left + wide, top + tall + 2.0 * edge],
        heading: (left + side, top + edge),
        note: (left + side + heading.0 + gap, top + edge),
        buttons: Vec::new(),
    }
}

fn middle(
    scale: Scale,
    (heading, note): ((f32, f32), (f32, f32)),
    buttons: usize,
    size: (u32, u32),
) -> Room {
    let (width, height) = (scale.px(BUTTON.0), scale.px(BUTTON.1));
    let gap = scale.px(BUTTON_GAP);
    let row = buttons as f32 * (width + gap) - if buttons > 0 { gap } else { 0.0 };
    let words = heading
        .0
        .max(note.0)
        .max(row)
        .max(scale.px(NARROWEST) - 2.0 * scale.px(SIDE));
    let wide = words + 2.0 * scale.px(SIDE);
    let under_heading = if note.1 > 0.0 {
        scale.px(UNDER_HEADING)
    } else {
        0.0
    };
    let under_note = if buttons > 0 {
        scale.px(UNDER_NOTE) + height
    } else {
        0.0
    };
    let tall = 2.0 * scale.px(EDGE) + heading.1 + under_heading + note.1 + under_note;
    let left = ((size.0 as f32 - wide) / 2.0).round();
    let top = ((size.1 as f32 - tall) / 2.0).round();
    let centre = |wide: f32| ((size.0 as f32 - wide) / 2.0).round();
    let heading_top = top + scale.px(EDGE);
    let note_top = heading_top + heading.1 + under_heading;
    let buttons_top = top + tall - scale.px(EDGE) - height;
    let place = |index: usize| {
        let left = centre(row) + index as f32 * (width + gap);
        [left, buttons_top, left + width, buttons_top + height]
    };
    Room {
        panel: [left, top, left + wide, top + tall],
        heading: (centre(heading.0), heading_top),
        note: (centre(note.0), note_top),
        buttons: (0..buttons).map(place).collect(),
    }
}

impl Room {
    /// The buttons as places a pointer is on.
    pub(in crate::pages) fn buttons(&self) -> Vec<Panel> {
        let panel = |[left, top, right, bottom]: &[f32; 4]| Panel {
            x: left.max(0.0) as u32,
            y: top.max(0.0) as u32,
            width: (right - left) as u32,
            height: (bottom - top) as u32,
        };
        self.buttons.iter().map(panel).collect()
    }
}

/// `view` in its `room` on a frame of size `size` into `shapes`, with its `words`.
pub(in crate::pages) fn lay_out(
    view: &View,
    (room, words): (&Room, &Words),
    size: (u32, u32),
    shapes: &mut Vec<Shape>,
) {
    shapes.clear();
    let scale = Scale::of(size);
    let line = scale.line();
    let radius = scale
        .px(PANEL_RADIUS)
        .min((room.panel[3] - room.panel[1]) / 2.0);
    let [left, top, right, bottom] = room.panel;
    let inner = [left + line, top + line, right - line, bottom - line];
    shapes.push(rounded(room.panel, [radius; 2], blend(PAGE, LINE_2, 1.0)));
    shapes.push(rounded(inner, [radius - line; 2], PAGE));
    // The panel lets a little of the game through; what is on it does not.
    shapes.iter_mut().for_each(|shape| shape.colour[3] = OPAQUE);
    let part = |index: usize, (left, top): (f32, f32), colour: Colour| {
        let (width, height) = words.sheet.size(index);
        Shape {
            part: words.sheet.place(index),
            picture: 1,
            ..rounded([left, top, left + width, top + height], [0.0; 2], colour)
        }
    };
    shapes.push(part(HEADING, room.heading, TEXT));
    if !view.card.note.is_empty() {
        shapes.push(part(NOTE, room.note, blend(PAGE, TEXT_2, 1.0)));
    }
    for (index, (rect, answer)) in room.buttons.iter().zip(&view.card.answers).enumerate() {
        let fill = match answer {
            Answer::TryAgain => ACCENT,
            Answer::Leave | Answer::Cancel => FILL_2,
        };
        button(
            scale,
            (*rect, fill),
            view.chosen == Some(index),
            1.0,
            shapes,
        );
        let (width, height) = words.sheet.size(BUTTONS + index);
        let at = (
            rect[0] + ((rect[2] - rect[0] - width) / 2.0).round(),
            rect[1] + ((rect[3] - rect[1] - height) / 2.0).round(),
        );
        shapes.push(part(BUTTONS + index, at, TEXT));
    }
    // From above to the top, from below to the middle.
    let way = match view.card.place {
        Place::Strip => -scale.px(MOVES),
        Place::Middle => scale.px(MOVES),
    };
    let moved = (way * view.away).round();
    for shape in shapes {
        shape.colour[3] *= view.there;
        shape.rect[1] += moved;
        shape.rect[3] += moved;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::card::Card;

    /// Frames from a small one to 4K and an ultrawide one.
    const FRAMES: [(u32, u32); 5] = [
        (1024, 640),
        (1280, 720),
        (1920, 1080),
        (3840, 2160),
        (5120, 1440),
    ];

    fn view(place: Place, answers: &[Answer]) -> View {
        View {
            card: Card {
                place,
                heading: "You are not on the server any more".to_owned(),
                note: "You were removed from this server: ".repeat(6),
                answers: answers.to_vec(),
                ready: true,
            },
            chosen: Some(0),
            there: 1.0,
            away: 0.0,
        }
    }

    #[test]
    fn everything_of_a_panel_is_on_it_and_the_panel_on_the_frame() {
        let view = view(Place::Middle, &[Answer::TryAgain, Answer::Leave]);
        for size in FRAMES {
            let words = Words::paint(&view.card, size).expect("text");
            let room = room(&view, &words, size);
            let [left, top, right, bottom] = room.panel;
            assert!(left >= 0.0 && top >= 0.0, "{size:?}");
            assert!(right <= size.0 as f32 && bottom <= size.1 as f32);
            let mut shapes = Vec::new();
            lay_out(&view, (&room, &words), size, &mut shapes);
            for shape in &shapes {
                let [x, y, x_end, y_end] = shape.rect;
                assert!(x >= left && y >= top && x_end <= right && y_end <= bottom);
            }
            let [again, leave] = &room.buttons()[..] else {
                panic!("two buttons");
            };
            assert!(again.x + again.width < leave.x && again.y == leave.y);
            assert!(room.buttons[0][1] >= room.note.1 + words.sheet.size(NOTE).1);
        }
    }

    #[test]
    fn a_strip_is_small_and_leaves_the_game_to_be_seen() {
        let mut view = view(Place::Strip, &[]);
        view.card.heading = "Connection lost".to_owned();
        view.card.note = "Reconnecting\u{2026}".to_owned();
        for size in FRAMES {
            let words = Words::paint(&view.card, size).expect("text");
            let room = room(&view, &words, size);
            let [left, top, right, bottom] = room.panel;
            assert!((bottom - top) < size.1 as f32 / 12.0, "{size:?}");
            assert!((right - left) < size.0 as f32 / 3.0 && bottom < size.1 as f32 / 6.0);
            assert!(room.buttons().is_empty());
        }
    }

    #[test]
    fn while_it_comes_all_of_it_is_faint_and_a_little_away() {
        let size = (1920, 1080);
        let mut view = view(Place::Middle, &[Answer::Leave]);
        let words = Words::paint(&view.card, size).expect("text");
        let room = room(&view, &words, size);
        (view.there, view.away) = (0.5, 1.0);
        let mut shapes = Vec::new();
        lay_out(&view, (&room, &words), size, &mut shapes);
        assert!(shapes.iter().all(|shape| shape.colour[3] <= 0.5));
        assert_eq!(shapes[0].rect[1], room.panel[1] + MOVES);
    }
}
