// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The place of the player's own overlay until its page is there (`crate::pages::opening`), drawn
//! under the page that fades in over it. A frame of it is a few shapes. Its words are painted on a
//! thread of their own and uploaded once, so that no frame waits for them: the first ones, in which
//! only the overlay's lower edge has come down, go without.

use std::ffi::c_void;
use std::thread::JoinHandle;
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::Present;
use super::device::{Compose, Texture};
use super::upload::{Fill, Uploads, copy_rows, upload};
use crate::pages::opening::{Look, Shape, Sheet, SheetKey, lay_out};
use crate::pages::social::{self, State};

/// Words painted on their thread; none when the system cannot draw text.
type Painted = Option<(Sheet, SheetKey)>;

/// What of the opening is kept from frame to frame, and from one opening to the next.
#[derive(Default)]
pub(super) struct Opening {
    /// Its words as a picture, where each is in it, and what it was painted for.
    words: Option<(Texture, Sheet, SheetKey)>,
    uploads: Uploads,
    painter: Option<JoinHandle<Painted>>,
    /// The system cannot draw text: not tried again.
    wordless: bool,
    /// When the failure shown was first drawn.
    failed: Option<Instant>,
    /// The shapes of a frame: the same memory each time.
    shapes: Vec<Shape>,
}

impl Compose {
    /// Record the draw of `opening` at `now` into `list`. True when it was drawn.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn draw_opening(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        opening: &social::Opening,
        now: Instant,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let size = (present.width, present.height);
        // SAFETY: the caller's contract.
        unsafe { self.opening.write(device, list, opening, size, keep) }?;
        if opening.share <= 0.0 {
            return Ok(false);
        }
        let mut shapes = std::mem::take(&mut self.opening.shapes);
        self.opening.lay_out(opening, size, now, &mut shapes);
        let words = self.opening.words.as_ref();
        let words = words.map(|(texture, ..)| texture.resource.clone());
        // SAFETY: the caller's contract; the words' texture rests readable by pixel shaders.
        let drawn = unsafe {
            self.draw_shapes(device, list, target, present, words.as_ref(), &shapes, keep)
        };
        self.opening.shapes = shapes;
        Ok(drawn)
    }
}

impl Opening {
    /// The shapes of `opening` at `now`. While the words of its new state are being painted, it is shown
    /// as it was.
    fn lay_out(
        &mut self,
        opening: &social::Opening,
        size: (u32, u32),
        now: Instant,
        shapes: &mut Vec<Shape>,
    ) {
        let written = self.words.as_ref();
        let before = written
            .filter(|(.., key)| !key.says(&opening.state))
            .map(|(.., key)| social::Opening {
                state: key.state().clone(),
                ..opening.clone()
            });
        let opening = before.as_ref().unwrap_or(opening);
        self.failed = matches!(opening.state, State::Failed(_)).then(|| self.failed.unwrap_or(now));
        let look = Look::at(opening, self.failed, now);
        let sheet = written.map(|(_, sheet, _)| sheet);
        lay_out(opening, size, sheet.unwrap_or(&Sheet::EMPTY), &look, shapes);
    }

    /// Have the words painted again if they, or the frame's size, are not those of the last time, and
    /// upload them once they are.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    unsafe fn write(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        opening: &social::Opening,
        size: (u32, u32),
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<()> {
        if let Some(painter) = self.painter.take_if(|painter| painter.is_finished()) {
            match painter.join() {
                // SAFETY: the caller's contract.
                Ok(Some(painted)) => unsafe { self.upload(device, list, painted, keep) }?,
                _ => {
                    tracing::warn!("overlay: its opening has no words: the system draws no text");
                    self.wordless = true;
                }
            }
        }
        let current = self.words.as_ref();
        if self.wordless
            || self.painter.is_some()
            || current.is_some_and(|(.., key)| key.fits(opening, size))
        {
            return Ok(());
        }
        let key = SheetKey::of(opening, size);
        let painter = std::thread::Builder::new()
            .name("romevi-words".to_owned())
            .spawn(move || Sheet::paint(&key).map(|sheet| (sheet, key)));
        // Without a thread now, the next frame tries again.
        self.painter = painter.ok();
        Ok(())
    }

    /// # Safety
    /// As [`Compose::draw`].
    unsafe fn upload(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        (mut sheet, key): (Sheet, SheetKey),
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<()> {
        let pixels = std::mem::take(&mut sheet.pixels);
        let mut texture = self.words.take().map(|(texture, ..)| texture);
        // SAFETY: the caller's contract; the words are uploaded at most once a frame.
        let uploaded = unsafe {
            upload(
                device,
                list,
                &mut texture,
                &mut self.uploads,
                &mut |memory, pitch| copy_rows(&pixels, sheet.width, memory, pitch),
                Fill::whole(sheet.width, sheet.height),
                keep,
            )
        };
        if let (Err(_), Some(old)) = (&uploaded, &texture) {
            // A list still running may read it.
            keep(old.resource.as_raw());
        }
        uploaded?;
        self.words = texture.map(|texture| (texture, sheet, key));
        Ok(())
    }

    /// Whether the words of `opening` are there.
    #[cfg(test)]
    pub(super) fn written(&self, opening: &social::Opening, size: (u32, u32)) -> bool {
        let current = self.words.as_ref();
        current.is_some_and(|(.., key)| key.fits(opening, size))
    }
}
