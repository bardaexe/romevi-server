// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The opening's words and marks as one small picture ([`Sheet`]), premultiplied BGRA, painted for
//! the frame's size: words in white (a frame gives them their colour), a pixel of the sheet for each
//! of the frame's. It is painted again only when a word or the size changes ([`SheetKey`]).

use std::sync::Arc;

use windows::Win32::Graphics::Gdi::{FW_NORMAL, FW_SEMIBOLD};

use super::layout::{BUTTON_WORDS, HEADING_HEIGHT, MARK_HEIGHT, Scale, note_width};
use super::marks::{MARK, NAME, mark};
use super::text::Text;
use super::words::{CANCEL_KEY, Words, words};
use crate::pages::social::{Opening, State};

/// Heights in the page's pixels: the mark in the bar, and the name beside it.
const LOGO_HEIGHT: f32 = 36.0;
const NAME_HEIGHT: f32 = 28.0;
/// The size of the letters.
pub(in crate::pages) const HEADING_LETTERS: f32 = 20.0;
pub(in crate::pages) const NOTE_LETTERS: f32 = 14.0;
pub(in crate::pages) const BUTTON_LETTERS: f32 = 14.0;
const CANCEL_LETTERS: f32 = 13.0;
const KEY_LETTERS: f32 = 12.0;

/// Room between the sheet's parts, in pixels.
const GAP: usize = 2;
/// A pixel of the sheet: BGRA.
pub(super) const PIXEL_BYTES: usize = 4;

/// The parts of the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    /// The mark and the name on the bar.
    Logo,
    Name,
    /// The mark in the middle, the large line and the small ones under it.
    Mark,
    Heading,
    Note,
    /// How to cancel: the words before the key, the key, the words after it.
    Before,
    Key,
    After,
    /// The words of the two buttons.
    Again,
    Close,
}

const PARTS: usize = 10;

/// A picture of one part: premultiplied BGRA.
#[derive(Default)]
pub(in crate::pages) struct Picture {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) pixels: Vec<u8>,
}

/// Some pictures in one, one under the other.
pub(in crate::pages) struct Stack {
    pub(in crate::pages) width: u32,
    pub(in crate::pages) height: u32,
    pub(in crate::pages) pixels: Vec<u8>,
    /// Each one's top, width and height.
    places: Vec<Place>,
}

/// A part's top, width and height in its picture.
type Place = (u32, u32, u32);

/// Where a part at `place` is on a picture `width` x `height`, from 0 to 1: left, top, right and bottom.
fn share((top, wide, tall): Place, (width, height): (u32, u32)) -> [f32; 4] {
    let (across, down) = (width as f32, height as f32);
    [
        0.0,
        top as f32 / down,
        wide as f32 / across,
        (top + tall) as f32 / down,
    ]
}

impl Stack {
    pub(in crate::pages) fn of(parts: &[Picture]) -> Self {
        let width = parts.iter().map(|part| part.width).fold(1, usize::max);
        let height = parts.iter().map(|part| part.height + GAP).sum::<usize>();
        let height = height.max(1);
        let mut pixels = vec![0; width * height * PIXEL_BYTES];
        let mut places = Vec::with_capacity(parts.len());
        let mut top = 0;
        for part in parts {
            places.push((top as u32, part.width as u32, part.height as u32));
            let rows = pixels.chunks_exact_mut(width * PIXEL_BYTES).skip(top);
            let from = part.pixels.chunks_exact((part.width * PIXEL_BYTES).max(1));
            for (row, from) in rows.zip(from) {
                row[..from.len()].copy_from_slice(from);
            }
            top += part.height + GAP;
        }
        Self {
            width: width as u32,
            height: height as u32,
            pixels,
            places,
        }
    }

    /// The width and height of part `index`, in the frame's pixels; 0 when there is none.
    pub(in crate::pages) fn size(&self, index: usize) -> (f32, f32) {
        let (_, width, height) = self.places.get(index).copied().unwrap_or_default();
        (width as f32, height as f32)
    }

    /// Where part `index` is on the picture, from 0 to 1.
    pub(in crate::pages) fn place(&self, index: usize) -> [f32; 4] {
        let place = self.places.get(index).copied().unwrap_or_default();
        share(place, (self.width, self.height))
    }
}

/// All parts in one picture, one under the other.
pub(crate) struct Sheet {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// The pixels; not needed any more once they are on the graphics card.
    pub(crate) pixels: Vec<u8>,
    /// Its words read from right to left.
    pub(super) rtl: bool,
    /// Each part's top, width and height.
    places: [Place; PARTS],
}

/// What a sheet is painted for.
pub(crate) struct SheetKey {
    size: (u32, u32),
    compact: bool,
    state: State,
    words: Arc<Words>,
}

impl SheetKey {
    pub(crate) fn of(opening: &Opening, size: (u32, u32)) -> Self {
        Self {
            size,
            compact: opening.compact,
            state: opening.state.clone(),
            words: words(),
        }
    }

    /// Whether the same sheet does for `opening` on a frame of size `size`.
    pub(crate) fn fits(&self, opening: &Opening, size: (u32, u32)) -> bool {
        self.says(&opening.state)
            && self.size == size
            && self.compact == opening.compact
            && Arc::ptr_eq(&self.words, &words())
    }

    /// Whether the sheet has the words of `state`.
    pub(crate) fn says(&self, state: &State) -> bool {
        match (&self.state, state) {
            (State::Host | State::Page, State::Host | State::Page) => true,
            (before, now) => before == now,
        }
    }

    pub(crate) fn state(&self) -> &State {
        &self.state
    }
}

impl Sheet {
    /// One without any words or marks.
    pub(crate) const EMPTY: Self = Self {
        width: 1,
        height: 1,
        pixels: Vec::new(),
        rtl: false,
        places: [(0, 0, 0); PARTS],
    };

    /// The sheet for `key`; none when the system cannot draw text.
    pub(crate) fn paint(key: &SheetKey) -> Option<Self> {
        let scale = Scale::of(key.size);
        let said = &key.words;
        let small = |text, letters, weight| Text {
            text,
            letters: letters * scale.0,
            width: note_width(key.compact, key.size),
            weight,
            lines: false,
            rtl: said.rtl,
        };
        let note = said.note(&key.state);
        let note = Text {
            lines: true,
            ..small(&note, NOTE_LETTERS, FW_NORMAL)
        };
        let failed = matches!(key.state, State::Failed(_));
        let button = |text| Text {
            // Only a failure has buttons.
            text: if failed { text } else { "" },
            width: scale.px(BUTTON_WORDS) as u32,
            ..small("", BUTTON_LETTERS, FW_SEMIBOLD)
        };
        let heading = small(said.heading(&key.state), HEADING_LETTERS, FW_SEMIBOLD);
        let (before, after) = said.cancel_parts();
        let parts = [
            mark(MARK, scale.px(LOGO_HEIGHT))?,
            mark(NAME, scale.px(NAME_HEIGHT))?,
            mark(MARK, scale.px(MARK_HEIGHT))?,
            heading.paint()?.held(scale.px(HEADING_HEIGHT) as usize),
            note.paint()?,
            small(before, CANCEL_LETTERS, FW_NORMAL).paint()?,
            small(CANCEL_KEY, KEY_LETTERS, FW_SEMIBOLD).paint()?,
            small(after, CANCEL_LETTERS, FW_NORMAL).paint()?,
            button(&said.again).paint()?,
            button(&said.close).paint()?,
        ];
        Some(Self::of(&parts, said.rtl))
    }

    fn of(parts: &[Picture; PARTS], rtl: bool) -> Self {
        let stack = Stack::of(parts);
        let mut places = [(0, 0, 0); PARTS];
        places.copy_from_slice(&stack.places);
        Self {
            width: stack.width,
            height: stack.height,
            pixels: stack.pixels,
            rtl,
            places,
        }
    }

    /// The width and height of `part`, in the frame's pixels; 0 when there is none.
    pub(super) fn size(&self, part: Part) -> (f32, f32) {
        let (_, width, height) = self.places[part as usize];
        (width as f32, height as f32)
    }

    /// Where `part` is on the sheet, from 0 to 1: left, top, right and bottom.
    pub(super) fn place(&self, part: Part) -> [f32; 4] {
        share(self.places[part as usize], (self.width, self.height))
    }
}

impl Picture {
    /// Not taller than `height`: what is below is left out.
    fn held(mut self, height: usize) -> Self {
        self.height = self.height.min(height);
        self.pixels.truncate(self.width * self.height * PIXEL_BYTES);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::super::layout::tests::opening;
    use super::*;
    use crate::pages::social::Why;

    #[test]
    fn a_sheet_is_painted_again_only_for_other_words_or_another_size() {
        let size = (1920, 1080);
        let waiting = opening(State::Host, false);
        let key = SheetKey::of(&waiting, size);
        assert!(key.fits(&waiting, size));
        // The host runs now: the player reads the same.
        assert!(key.fits(&opening(State::Page, false), size));
        assert!(!key.fits(&waiting, (2560, 1440)));
        assert!(!key.fits(&opening(State::Host, true), size));
        assert!(!key.fits(&opening(State::Failed(Why::Late), false), size));
    }

    #[test]
    fn words_are_white_ink_and_a_failure_alone_has_buttons() {
        let paint = |state| Sheet::paint(&SheetKey::of(&opening(state, false), (1920, 1080)));
        let waiting = paint(State::Page).expect("text");
        assert_eq!(waiting.size(Part::Again), (0.0, 0.0));
        assert!(waiting.size(Part::Heading).0 > 100.0);
        assert!(waiting.size(Part::Mark).1 == MARK_HEIGHT);
        let failed = paint(State::Failed(Why::Ended)).expect("text");
        assert!(failed.size(Part::Again).0 > 20.0 && failed.size(Part::Close).0 > 20.0);
        // Premultiplied: no colour above its opacity.
        let pixels = failed.pixels.as_chunks::<PIXEL_BYTES>().0;
        assert!(pixels.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])));
        assert!(pixels.contains(&[255; 4]));
    }
}
