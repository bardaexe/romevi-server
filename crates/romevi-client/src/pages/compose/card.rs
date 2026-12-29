// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The framework's own card (`crate::pages::card`), drawn over what servers show and under the player's
//! own overlay. Its words are painted and uploaded when they change.

use std::ffi::c_void;
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::Present;
use super::device::{Compose, Texture};
use super::upload::{Fill, Uploads, copy_rows, upload};
use crate::pages::card::{self, View, Words, lay_out, room};
use crate::pages::opening::Shape;

/// What of the card is kept from frame to frame.
#[derive(Default)]
pub(super) struct Card {
    /// Its words as a picture, and what they are.
    words: Option<(Texture, Words)>,
    uploads: Uploads,
    /// The list that wrote the picture may not have run: it is written again.
    unsure: bool,
    /// The shapes of a frame: the same memory each time.
    shapes: Vec<Shape>,
}

impl Compose {
    /// Record the draw of `view` at `now` into `list`. True when it was drawn.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn draw_card(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        view: &View,
        now: Instant,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let size = (present.width, present.height);
        // SAFETY: the caller's contract.
        unsafe { self.card.write(device, list, view, size, keep) }?;
        let Some((texture, words)) = self.card.words.as_ref() else {
            return Ok(false);
        };
        let resource = texture.resource.clone();
        let room = room(view, words, size);
        let mut shapes = std::mem::take(&mut self.card.shapes);
        lay_out(view, (&room, words), size, &mut shapes);
        // SAFETY: the caller's contract; the words' texture rests readable by pixel shaders.
        let drawn = unsafe {
            self.draw_shapes(
                device,
                list,
                target,
                present,
                Some(&resource),
                &shapes,
                keep,
            )
        };
        self.card.shapes = shapes;
        if drawn {
            card::drawn(room.buttons(), now);
        }
        Ok(drawn)
    }
}

impl Card {
    /// A frame's list may not have run: what the picture holds is not known.
    pub(super) fn forget(&mut self) {
        self.unsure = true;
    }

    /// Have the words of `view` in the picture.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    unsafe fn write(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        view: &View,
        size: (u32, u32),
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<()> {
        let written = self.words.as_ref();
        if !self.unsure && written.is_some_and(|(_, words)| words.fit(&view.card, size)) {
            return Ok(());
        }
        let mut texture = self.words.take().map(|(texture, _)| texture);
        let Some(words) = Words::paint(&view.card, size) else {
            if let Some(old) = texture {
                keep(old.resource.as_raw());
            }
            return Err(windows::core::Error::empty());
        };
        let sheet = &words.sheet;
        // SAFETY: the caller's contract; the words are uploaded at most once a frame.
        let uploaded = unsafe {
            upload(
                device,
                list,
                &mut texture,
                &mut self.uploads,
                &mut |memory, pitch| copy_rows(&sheet.pixels, sheet.width, memory, pitch),
                Fill::whole(sheet.width, sheet.height),
                keep,
            )
        };
        if let (Err(_), Some(old)) = (&uploaded, &texture) {
            // A list still running may read it.
            keep(old.resource.as_raw());
        }
        uploaded?;
        self.unsure = false;
        self.words = texture.map(|texture| (texture, words));
        Ok(())
    }
}
