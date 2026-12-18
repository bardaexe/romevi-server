// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The name plates (`crate::platform::plates`) drawn into the game's frame: each name painted
//! once into a small picture of its own (with the notice's text, on a lighter background), kept
//! while it is drawn, and blended over the frame above the player's head.

use std::ffi::c_void;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Gdi::FW_SEMIBOLD;
use windows::core::Interface;

use super::Present;
use super::device::{Compose, Texture};
use super::upload::{Uploads, copy_rows, upload};
use crate::pages::notice::{Line, Panel, paint_lines};
use crate::platform::plates::Plate;

/// A plate is this share of the frame's height tall, at least [`MIN_HEIGHT`] pixels, and
/// [`ASPECT`] times as wide as tall.
const HEIGHT_SHARE: f32 = 0.028;
const MIN_HEIGHT: u32 = 18;
const ASPECT: u32 = 9;
/// The plate's background: black, this opaque.
const DIM: f32 = 0.35;
/// The name fills the plate's height but for a margin; its letters are this share of it.
const LETTERS: f32 = 0.72;
/// The most names kept painted: more than are drawn at once, so a name that comes and goes is
/// not painted again each time.
const KEPT: usize = 8;
/// The most names painted a frame (each upload needs a frame's buffer of its own).
const PAINTS_PER_FRAME: usize = 1;

/// A name painted, for a plate's size.
pub(super) struct Painted {
    texture: Texture,
    name: String,
    size: (u32, u32),
}

/// What the plates keep between frames.
#[derive(Default)]
pub(super) struct Plates {
    painted: Vec<Painted>,
    uploads: Uploads,
}

/// A plate's size on a frame `height` pixels tall.
fn size(height: u32) -> (u32, u32) {
    let tall = ((height as f32 * HEIGHT_SHARE).round() as u32).max(MIN_HEIGHT);
    (tall * ASPECT, tall)
}

/// Where a plate of `size` goes on a `width` x `height` frame, its bottom centre at `at`
/// (shares of the frame); none when it does not fit whole.
pub(super) fn place(
    at: [f32; 2],
    (wide, tall): (u32, u32),
    width: u32,
    height: u32,
) -> Option<Panel> {
    let centre = (at[0] * width as f32).round() as i64;
    let bottom = (at[1] * height as f32).round() as i64;
    let (x, y) = (centre - i64::from(wide / 2), bottom - i64::from(tall));
    let fits = x >= 0
        && y >= 0
        && x + i64::from(wide) <= i64::from(width)
        && y + i64::from(tall) <= i64::from(height);
    fits.then_some(Panel {
        x: x as u32,
        y: y as u32,
        width: wide,
        height: tall,
    })
}

impl Compose {
    /// Record the plates' draws into `list`: names not painted yet are painted (a few a frame),
    /// then each is blended over its place. True when one was drawn.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    pub(super) unsafe fn draw_plates(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        plates: &[Plate],
        keep: &dyn Fn(*mut c_void),
    ) -> bool {
        if plates.is_empty() {
            return false;
        }
        // SAFETY: the caller's contract.
        unsafe { self.each_plate(device, list, target, present, plates, keep) }.unwrap_or_else(
            |error| {
                tracing::warn!("name plates were not drawn: {error}");
                false
            },
        )
    }

    /// [`Compose::draw_plates`], its errors passed on.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    unsafe fn each_plate(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        plates: &[Plate],
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let wanted = size(present.height);
        let mut painted = 0;
        let mut drawn = false;
        for plate in plates {
            let Some(rect) = place(plate.at, wanted, present.width, present.height) else {
                continue;
            };
            let have = self
                .plates
                .painted
                .iter()
                .position(|p| p.name == plate.name && p.size == wanted);
            let index = match have {
                Some(index) => index,
                None if painted < PAINTS_PER_FRAME => {
                    painted += 1;
                    // SAFETY: the caller's contract.
                    match unsafe { self.paint_plate(device, list, &plate.name, wanted, keep) }? {
                        Some(index) => index,
                        None => continue,
                    }
                }
                None => continue,
            };
            let resource = self.plates.painted[index].texture.resource.clone();
            // SAFETY: the caller's contract; `rect` lies within the frame.
            drawn |= unsafe { self.blit(device, list, target, present, &resource, rect, keep) }?;
        }
        Ok(drawn)
    }

    /// Paint `name` at `size` into a picture of its own; its index among the painted, none when
    /// the system cannot draw text.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    unsafe fn paint_plate(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        name: &str,
        (wide, tall): (u32, u32),
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<Option<usize>> {
        let margin = (1.0 - LETTERS) / 2.0;
        let line = Line {
            text: name,
            top: margin / 2.0,
            bottom: 1.0 - margin / 2.0,
            size: LETTERS,
            weight: FW_SEMIBOLD,
        };
        let Some(pixels) = paint_lines(&[line], wide, tall, DIM) else {
            return Ok(None);
        };
        // The oldest painted name makes room; a list still running may read its picture.
        if self.plates.painted.len() >= KEPT {
            let old = self.plates.painted.remove(0);
            keep(old.texture.resource.as_raw());
        }
        let mut texture = None;
        // SAFETY: the caller's contract; one upload a frame through the plates' buffers.
        unsafe {
            upload(
                device,
                list,
                &mut texture,
                &mut self.plates.uploads,
                &mut |memory, pitch| copy_rows(&pixels, wide, memory, pitch),
                (wide, tall, 0),
                keep,
            )
        }?;
        let Some(texture) = texture else {
            return Ok(None);
        };
        tracing::info!(
            "name plates: a name painted at {wide}x{tall} ({} kept)",
            self.plates.painted.len() + 1
        );
        self.plates.painted.push(Painted {
            texture,
            name: name.to_owned(),
            size: (wide, tall),
        });
        Ok(Some(self.plates.painted.len() - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plate_sits_on_its_point_and_only_whole_within_the_frame() {
        let (wide, tall) = size(1080);
        assert_eq!((wide, tall), (30 * ASPECT, 30));
        let middle = place([0.5, 0.5], (wide, tall), 1920, 1080).unwrap();
        assert_eq!((middle.x, middle.y), (960 - wide / 2, 540 - tall));
        assert!(place([0.0, 0.5], (wide, tall), 1920, 1080).is_none());
        assert!(place([0.5, 0.01], (wide, tall), 1920, 1080).is_none());
        assert_eq!(size(300).1, MIN_HEIGHT);
    }
}
