// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's own overlay (`crate::pages::social`), drawn over everything else in the frame: its
//! host's picture stretched over the screen, moved up by what of it is not down yet. The page
//! itself does not move: a quad costs nothing, a page that slides is drawn again each time.

use std::ffi::c_void;

use romevi_nui::shm::Picture;
use romevi_nui::social::PICTURE_CLOSED;
use windows::Win32::Graphics::Direct3D12::*;

use super::Present;
use super::device::{Compose, Texture};
use super::draw::{scissor, viewport};
use super::upload::{Uploads, upload};
use crate::pages::notice::Panel;
use crate::pages::social::Shown;

/// The overlay's picture on the graphics card.
#[derive(Default)]
pub(super) struct Overlay {
    texture: Option<Texture>,
    uploads: Uploads,
    /// Which of its host's pictures the texture holds (`romevi_nui::social::PICTURE_OPEN` or
    /// `PICTURE_CLOSED`), so that one is never shown as the other.
    of: u32,
}

/// The part of a frame `height` tall that `share` of the overlay covers, from the top, and how far
/// up its picture lies.
fn slid(height: u32, share: f32) -> (u32, f32) {
    let down = (height as f32 * share.clamp(0.0, 1.0)).round();
    (down as u32, down - height as f32)
}

impl Compose {
    /// Record the overlay's draw into `list`: its newest picture taken if `shown` lets it, then
    /// blended over the frame, slid as far as it has come. True when it was drawn.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    pub(super) unsafe fn draw_overlay(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        shown: &Shown,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        if shown.fresh {
            // SAFETY: the caller's contract.
            unsafe { self.overlay.take(device, list, shown, keep) }?;
        }
        let (down, up_by) = slid(present.height, shown.share);
        let Some(texture) = self
            .overlay
            .texture
            .as_ref()
            .filter(|_| self.overlay.of == shown.of && down > 0)
        else {
            return Ok(false);
        };
        let resource = texture.resource.clone();
        let whole = Panel {
            x: 0,
            y: 0,
            width: present.width,
            height: present.height,
        };
        let mut view = viewport(whole);
        view.TopLeftY = up_by;
        let through = (
            view,
            scissor(Panel {
                height: down,
                ..whole
            }),
        );
        // SAFETY: the caller's contract; the scissor is the frame's upper part.
        unsafe { self.blit_through(device, list, target, present, &resource, through, keep) }
    }
}

impl Overlay {
    /// Upload the host's newest picture if it is of the state shown and not the one held.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    unsafe fn take(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        shown: &Shown,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<()> {
        let picture = &shown.picture.0;
        // An open overlay whose picture has nothing to see is a page between two of them: what it
        // showed before stays.
        let good =
            |peek: &Picture| peek.state == shown.of && (peek.visible || shown.of == PICTURE_CLOSED);
        let Some(peek) = picture.peek().filter(good) else {
            return Ok(());
        };
        let held = self
            .texture
            .as_ref()
            .is_some_and(|texture| texture.sequence == peek.sequence);
        if held && self.of == shown.of {
            return Ok(());
        }
        let mut taken = false;
        // SAFETY: the caller's contract; the overlay is uploaded at most once a frame.
        unsafe {
            upload(
                device,
                list,
                &mut self.texture,
                &mut self.uploads,
                &mut |memory, pitch| {
                    // Nothing when the host wrote meanwhile: the next frame tries again.
                    taken = picture.read_rows(peek, memory, pitch).is_some();
                    taken
                },
                (peek.width, peek.height, peek.sequence),
                keep,
            )?;
        }
        if taken {
            self.of = shown.of;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::slid;

    #[test]
    fn the_overlay_comes_down_from_the_top_edge() {
        assert_eq!(slid(1080, 0.0), (0, -1080.0));
        assert_eq!(slid(1080, 0.25), (270, -810.0));
        assert_eq!(slid(1080, 1.0), (1080, 0.0));
        assert_eq!(slid(1080, 7.0), (1080, 0.0));
    }
}
