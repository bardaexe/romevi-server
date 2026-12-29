// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The opening as the shapes of one frame, in the order they are drawn. Every colour is made opaque on the
//! page's here, also while something appears: only the words' and the corners' edges are blended by the
//! graphics card.

use std::f32::consts::PI;
use std::sync::atomic::Ordering;

use super::layout::{
    BAR, CONTROL_RADIUS, Look, NOTE_HEIGHT, PAGE, PANEL_RADIUS, Room, Scale, UNDER_FAILED,
};
use super::paint::{Part, Sheet};
use super::shape::{Colour, Shape, WHITE, blend, hex, rounded};
use crate::pages::social::{Opening, State};

/// The page's other colours (romevi-client `src/styles.css`).
const LINE: Colour = hex(0xff_ff_ff, 0.08);
pub(in crate::pages) const LINE_2: Colour = hex(0xff_ff_ff, 0.13);
pub(in crate::pages) const TEXT: Colour = hex(0xf4_f3_f6, 1.0);
pub(in crate::pages) const TEXT_2: Colour = hex(0xf4_f3_f6, 0.7);
const TEXT_3: Colour = hex(0xf4_f3_f6, 0.56);
const FILL_1: Colour = hex(0xff_ff_ff, 0.04);
pub(in crate::pages) const FILL_2: Colour = hex(0xff_ff_ff, 0.07);
const FILL_3: Colour = hex(0xff_ff_ff, 0.11);
pub(in crate::pages) const ACCENT: Colour = hex(0xe0_33_8a, 1.0);
const FOCUS: Colour = hex(0xff_78_b9, 0.75);

/// The mark on the bar, and the gap between it and the name.
const BAR_START: f32 = 20.0;
const BAR_GAP: f32 = 12.0;

/// The progress: a thin track, the part of it that runs along, and the gaps over and under it.
const TRACK: (f32, f32) = (200.0, 3.0);
const THINNEST_TRACK: f32 = 2.0;
const RUNNER: f32 = 0.36;
const OVER_TRACK: f32 = 22.0;
const UNDER_TRACK: f32 = 22.0;

/// The ring of the chosen button, and the gap inside it.
const RING: f32 = 2.0;
const RING_GAP: f32 = 2.0;

/// The line on how to cancel: its height, how far above the bottom it ends, and its key's sign.
const CANCEL_HEIGHT: f32 = 24.0;
const CANCEL_ABOVE: f32 = 32.0;
const CANCEL_GAP: f32 = 6.0;
const KEY_SIDES: f32 = 8.0;
const KEY_RADIUS: f32 = 6.0;

/// Everything of the opening on a frame of size `size` into `shapes`, with its words from `sheet`.
pub(crate) fn lay_out(
    opening: &Opening,
    size: (u32, u32),
    sheet: &Sheet,
    look: &Look,
    shapes: &mut Vec<Shape>,
) {
    shapes.clear();
    let mut draw = Draw {
        room: Room::of(opening, size, sheet.rtl),
        sheet,
        shapes,
    };
    let failed = matches!(opening.state, State::Failed(_));
    let there = if failed { look.failed } else { 1.0 };
    draw.panel(opening.compact);
    draw.bar();
    draw.friends(if failed { 1.0 - there } else { 1.0 });
    let (middle, mark, heading) = (draw.room.middle(), draw.room.mark(), draw.room.heading());
    draw.centred(Part::Mark, middle, mark, WHITE);
    draw.centred(Part::Heading, middle, heading, blend(PAGE, TEXT, there));
    if failed {
        draw.failure(opening.chosen, there);
    } else {
        draw.progress(look);
        // Without its words yet: no key's sign that says nothing.
        if sheet.size(Part::Key).0 > 0.0 {
            draw.cancel();
        }
    }
}

/// A button filled with `fill` at `rect`, with a ring around it while it is `chosen`, as far as it is
/// `there` (from 0 to 1). The colour its words are on.
pub(in crate::pages) fn button(
    scale: Scale,
    (rect, fill): ([f32; 4], Colour),
    chosen: bool,
    there: f32,
    shapes: &mut Vec<Shape>,
) -> Colour {
    let radius = scale.px(CONTROL_RADIUS);
    if chosen {
        let gap = scale.px(RING_GAP);
        let ring = gap + scale.px(RING);
        let grown = |by: f32| [rect[0] - by, rect[1] - by, rect[2] + by, rect[3] + by];
        let outer = blend(PAGE, FOCUS, there);
        shapes.push(rounded(grown(ring), [radius + ring; 2], outer));
        shapes.push(rounded(grown(gap), [radius + gap; 2], PAGE));
    }
    let fill = blend(PAGE, fill, there);
    shapes.push(rounded(rect, [radius; 2], fill));
    fill
}

struct Draw<'a> {
    room: Room,
    sheet: &'a Sheet,
    shapes: &'a mut Vec<Shape>,
}

impl Draw<'_> {
    fn px(&self, length: f32) -> f32 {
        self.room.scale.px(length)
    }

    fn plain(&mut self, rect: [f32; 4], radius: f32, colour: Colour) {
        self.shapes.push(rounded(rect, [radius; 2], colour));
    }

    /// `part` of the sheet with its upper left corner at `left`, `top`: a pixel of it on each of the
    /// frame's.
    fn part(&mut self, part: Part, (left, top): (f32, f32), colour: Colour) {
        let (width, height) = self.sheet.size(part);
        if width > 0.0 {
            self.shapes.push(Shape {
                part: self.sheet.place(part),
                picture: 1,
                ..rounded([left, top, left + width, top + height], [0.0; 2], colour)
            });
        }
    }

    fn centred(&mut self, part: Part, middle: f32, top: f32, colour: Colour) {
        let left = middle - (self.sheet.size(part).0 / 2.0).round();
        self.part(part, (left, top), colour);
    }

    /// `part` in the middle of `rect`.
    fn within(&mut self, part: Part, rect: [f32; 4], colour: Colour) {
        let (width, height) = self.sheet.size(part);
        // Rounded from the rectangle's own corner, so that it moves with it by whole pixels.
        let left = rect[0] + ((rect[2] - rect[0] - width) / 2.0).round();
        let top = rect[1] + ((rect[3] - rect[1] - height) / 2.0).round();
        self.part(part, (left, top), colour);
    }

    /// The overlay itself; the compact one with a thin line where it hangs over the game.
    fn panel(&mut self, compact: bool) {
        let (left, top) = (self.room.left, self.room.top);
        let (right, bottom) = (left + self.room.width, self.room.bottom());
        if !compact {
            self.plain([left, top, right, bottom], 0.0, PAGE);
            return;
        }
        let (radius, line) = (self.px(PANEL_RADIUS), self.room.scale.line());
        let edge = blend(PAGE, LINE, 1.0);
        let inner = [left + line, top, right - line, bottom - line];
        self.shapes.extend([
            rounded([left, top, right, bottom], [0.0, radius], edge),
            rounded(inner, [0.0, radius - line], PAGE),
        ]);
    }

    /// The line under the bar, and on it the mark and the name.
    fn bar(&mut self) {
        let (left, top) = (self.room.left, self.room.top);
        let right = left + self.room.width;
        let bottom = top + self.px(BAR) - self.room.scale.line();
        let line = [left, bottom, right, top + self.px(BAR)];
        self.plain(line, 0.0, blend(PAGE, LINE, 1.0));
        let (logo, name) = (self.sheet.size(Part::Logo), self.sheet.size(Part::Name));
        let (start, gap) = (self.px(BAR_START), self.px(BAR_GAP));
        let (logo_left, name_left) = if self.room.rtl {
            let logo_left = right - start - logo.0;
            (logo_left, logo_left - gap - name.0)
        } else {
            (left + start, left + start + logo.0 + gap)
        };
        let centred = |tall: f32| top + ((bottom - top - tall) / 2.0).round();
        self.part(Part::Logo, (logo_left, centred(logo.1)), WHITE);
        self.part(Part::Name, (name_left, centred(name.1)), TEXT);
    }

    /// The friends column: its line, and while the page is on its way (`there`, from 0 to 1) the shape
    /// of the list in it, fainter from friend to friend.
    fn friends(&mut self, there: f32) {
        /// The list as the page has it, from the column's line and the bar's (x, y, width, height):
        /// its title, the search, a group's title, and a friend's picture, name and place.
        const TITLE: [f32; 4] = [22.0, 30.0, 56.0, 8.0];
        const SEARCH_SIDE: f32 = 14.0;
        const SEARCH: (f32, f32) = (62.0, 32.0);
        const GROUP: [f32; 4] = [22.0, 123.0, 64.0, 8.0];
        const PICTURE: [f32; 4] = [18.0, 151.0, 32.0, 32.0];
        const NAME: [f32; 3] = [62.0, 155.0, 8.0];
        const PLACE: [f32; 3] = [62.0, 173.0, 7.0];
        /// From friend to friend.
        const STEP: f32 = 52.0;
        const FAINTER: f32 = 0.19;
        /// How wide each friend's name is, and the line under it.
        const NAMES: [(f32, f32); 5] = [
            (84.0, 128.0),
            (108.0, 92.0),
            (68.0, 140.0),
            (96.0, 112.0),
            (76.0, 98.0),
        ];

        let (left, right) = self.room.friends;
        let (bar, line) = (self.room.top + self.px(BAR), self.room.scale.line());
        let edge = if self.room.rtl { right - line } else { left };
        let rule = [edge, bar, edge + line, self.room.bottom()];
        self.plain(rule, 0.0, blend(PAGE, LINE, 1.0));
        if there <= 0.0 {
            return;
        }
        let width = (right - left - line) / self.room.scale.0;
        let search = [SEARCH_SIDE, SEARCH.0, width - 2.0 * SEARCH_SIDE, SEARCH.1];
        self.block(TITLE, 4.0, blend(PAGE, FILL_2, there));
        self.block(search, 8.0, blend(PAGE, FILL_1, there));
        self.block(GROUP, 4.0, blend(PAGE, FILL_2, there));
        for (friend, (name, place)) in NAMES.into_iter().enumerate() {
            let down = STEP * friend as f32;
            let share = there * (1.0 - FAINTER * friend as f32);
            let [x, y, side, _] = PICTURE;
            self.block([x, y + down, side, side], 8.0, blend(PAGE, FILL_2, share));
            let [x, y, tall] = NAME;
            self.block([x, y + down, name, tall], 4.0, blend(PAGE, FILL_3, share));
            let [x, y, tall] = PLACE;
            self.block([x, y + down, place, tall], 3.5, blend(PAGE, FILL_1, share));
        }
    }

    /// A block of the friends column, `x`, `y`, `width` and `height` from its line and the bar; not one
    /// that does not fit.
    fn block(&mut self, [x, y, width, height]: [f32; 4], radius: f32, colour: Colour) {
        let (left, right) = self.room.friends;
        let line = self.room.scale.line();
        let (from, to) = (line + self.px(x), line + self.px(x + width));
        let (from, to) = if self.room.rtl {
            (right - to, right - from)
        } else {
            (left + from, left + to)
        };
        let top = self.room.top + self.px(BAR) + self.px(y);
        let bottom = top + self.px(height);
        if bottom < self.room.bottom() - self.px(PANEL_RADIUS) {
            self.plain([from, top, to, bottom], self.px(radius), colour);
        }
    }

    /// The progress, and after a while what takes so long.
    fn progress(&mut self, look: &Look) {
        let width = self.px(TRACK.0);
        let height = self.px(TRACK.1).max(THINNEST_TRACK);
        let left = self.room.middle() - (width / 2.0).round();
        let top = self.room.under_heading() + self.px(OVER_TRACK);
        let (right, bottom) = (left + width, top + height);
        let radius = height / 2.0;
        self.plain([left, top, right, bottom], radius, blend(PAGE, FILL_3, 1.0));
        let runner = width * RUNNER;
        let from = match look.sweep {
            // Slow at both ends, where it is out of sight.
            Some(turn) => left - runner + (width + runner) * (1.0 - (PI * turn).cos()) / 2.0,
            None => left + (width - runner) / 2.0,
        };
        let (from, to) = (from.max(left), (from + runner).min(right));
        if to - from >= height {
            self.plain([from, top, to, bottom], radius, ACCENT);
        }
        if look.slow > 0.0 {
            let top = bottom + self.px(UNDER_TRACK);
            let colour = blend(PAGE, TEXT_3, look.slow);
            self.centred(Part::Note, self.room.middle(), top, colour);
        }
    }

    /// Why it did not open, and the two buttons.
    fn failure(&mut self, chosen: usize, there: f32) {
        let note = self.sheet.size(Part::Note).1;
        // Where a click finds the buttons.
        NOTE_HEIGHT.store(note as u32, Ordering::Relaxed);
        let top = self.room.under_heading() + self.px(UNDER_FAILED);
        let colour = blend(PAGE, TEXT_2, there);
        self.centred(Part::Note, self.room.middle(), top, colour);
        let buttons = [(Part::Again, ACCENT), (Part::Close, FILL_2)];
        let places = self.room.buttons(note);
        for (index, (rect, (words, fill))) in places.into_iter().zip(buttons).enumerate() {
            let chosen = index == chosen;
            let fill = button(self.room.scale, (rect, fill), chosen, there, self.shapes);
            self.within(words, rect, blend(fill, TEXT, there));
        }
    }

    /// The key that cancels, as a key's sign, with the words before and after it.
    fn cancel(&mut self) {
        let bottom = self.room.bottom() - self.px(CANCEL_ABOVE);
        let top = bottom - self.px(CANCEL_HEIGHT);
        let (first, last) = if self.room.rtl {
            (Part::After, Part::Before)
        } else {
            (Part::Before, Part::After)
        };
        let (before, after) = (self.sheet.size(first).0, self.sheet.size(last).0);
        let gap = |words: f32| {
            if words > 0.0 {
                self.px(CANCEL_GAP)
            } else {
                0.0
            }
        };
        let (gap_before, gap_after) = (gap(before), gap(after));
        let key = self.sheet.size(Part::Key).0 + 2.0 * self.px(KEY_SIDES);
        let whole = before + gap_before + key + gap_after + after;
        let left = self.room.middle() - (whole / 2.0).round();
        let from = left + before + gap_before;
        let sign = [from, top, from + key, bottom];
        let (line, radius) = (self.room.scale.line(), self.px(KEY_RADIUS));
        let inner = [sign[0] + line, top + line, sign[2] - line, bottom - line];
        self.plain(sign, radius, blend(PAGE, LINE_2, 1.0));
        self.plain(inner, radius - line, blend(PAGE, FILL_1, 1.0));
        self.within(Part::Key, sign, blend(PAGE, TEXT_2, 1.0));
        let colour = blend(PAGE, TEXT_3, 1.0);
        self.within(first, [left, top, left + before, bottom], colour);
        let from = sign[2] + gap_after;
        self.within(last, [from, top, from + after, bottom], colour);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::super::layout::tests::{FRAMES, opening};
    use super::super::paint::SheetKey;
    use super::*;
    use crate::pages::social::Why;

    /// Everything is on the overlay, on whole pixels where an edge would blur, and opaque.
    #[test]
    fn every_shape_lies_on_the_overlay_and_is_sharp() {
        let states = [
            State::Launcher,
            State::Page,
            State::Failed(Why::Late),
            State::Failed(Why::Said("w ".repeat(100))),
        ];
        let mut shapes = Vec::new();
        for (size, compact) in FRAMES.into_iter().flat_map(|f| [(f, false), (f, true)]) {
            for state in &states {
                let opening = opening(state.clone(), compact);
                let sheet = Sheet::paint(&SheetKey::of(&opening, size)).expect("text");
                let late = opening.since + Duration::from_secs(60);
                let look = Look::at(&opening, None, late);
                lay_out(&opening, size, &sheet, &look, &mut shapes);
                let whole = shapes[0].rect;
                for shape in &shapes {
                    let [left, top, right, bottom] = shape.rect;
                    assert!(left < right && top < bottom, "{size:?} {shape:?}");
                    assert!(left >= whole[0] && right <= whole[2], "{size:?} {shape:?}");
                    assert!(top >= whole[1] && bottom <= whole[3], "{size:?} {shape:?}");
                    assert_eq!((top.fract(), bottom.fract()), (0.0, 0.0), "{shape:?}");
                    assert_eq!(shape.colour[3], 1.0);
                }
            }
        }
    }

    #[test]
    fn it_comes_down_as_one_piece() {
        let mut down = opening(State::Page, true);
        let size = (1920, 1080);
        let sheet = Sheet::paint(&SheetKey::of(&down, size)).expect("text");
        let look = Look::at(&down, None, Instant::now());
        let (mut there, mut half) = (Vec::new(), Vec::new());
        lay_out(&down, size, &sheet, &look, &mut there);
        down.share = 0.5;
        lay_out(&down, size, &sheet, &look, &mut half);
        assert_eq!(there.len(), half.len());
        // Half of the compact overlay's own height, not of the frame's.
        assert!(
            there
                .iter()
                .zip(&half)
                .all(|(a, b)| a.rect[1] - b.rect[1] == 320.0)
        );
    }
}
