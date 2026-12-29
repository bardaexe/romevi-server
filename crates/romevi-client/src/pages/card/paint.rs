// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A card's words as one small picture, painted for the frame's size and again only when a word or that
//! size changes.

use windows::Win32::Graphics::Gdi::{FW_NORMAL, FW_SEMIBOLD};

use super::{Card, Place};
use crate::pages::opening::{
    BUTTON_LETTERS, BUTTON_WORDS, HEADING_LETTERS, NOTE_LETTERS, Scale, Stack, Text,
};

/// The widest the words of a panel are, in the page's pixels, and the least room beside them.
const WORDS_WIDTH: f32 = 440.0;
const BESIDE: f32 = 64.0;

/// The parts of the picture; the buttons' words follow.
pub(super) const HEADING: usize = 0;
pub(super) const NOTE: usize = 1;
pub(super) const BUTTONS: usize = 2;

/// The painted words of a card.
pub(in crate::pages) struct Words {
    pub(in crate::pages) sheet: Stack,
    card: Card,
    size: (u32, u32),
}

impl Words {
    /// Whether these are the words of `card` for a frame of size `size`.
    pub(in crate::pages) fn fit(&self, card: &Card, size: (u32, u32)) -> bool {
        self.size == size && self.card == *card
    }

    /// The words of `card` for a frame of size `size`; none when the system cannot draw text.
    pub(in crate::pages) fn paint(card: &Card, size: (u32, u32)) -> Option<Self> {
        let scale = Scale::of(size);
        let room = size.0 as f32 - 2.0 * scale.px(BESIDE);
        let small = |text, letters, weight| Text {
            text,
            letters: letters * scale.0,
            width: scale.px(WORDS_WIDTH).min(room).max(1.0) as u32,
            weight,
            lines: false,
            rtl: false,
        };
        let letters = match card.place {
            Place::Strip => NOTE_LETTERS,
            Place::Middle => HEADING_LETTERS,
        };
        let note = Text {
            lines: card.place == Place::Middle,
            ..small(&card.note, NOTE_LETTERS, FW_NORMAL)
        };
        let mut parts = vec![
            small(&card.heading, letters, FW_SEMIBOLD).paint()?,
            note.paint()?,
        ];
        for answer in &card.answers {
            let words = Text {
                width: scale.px(BUTTON_WORDS) as u32,
                ..small(answer.words(), BUTTON_LETTERS, FW_SEMIBOLD)
            };
            parts.push(words.paint()?);
        }
        Some(Self {
            sheet: Stack::of(&parts),
            card: card.clone(),
            size,
        })
    }
}
