// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's view kept while a photo is taken from a place (`crate::pages::photo_hold`): at a
//! present, before anything is drawn, the back buffer is copied into a texture of ours in its own
//! format ([`keep`]), and while the camera shows, that texture is copied back over each frame the
//! game drew from it ([`cover`]), so the player keeps seeing their own view and the pages and the
//! overlay drawn after it stay live. Both copies are on the list the runtime lends; nothing waits
//! on the graphics card.
//!
//! Needs an in-game check: that the player sees no flicker and no jump of view, with frame
//! generation too, and that a window resized mid-photo lets the screen go.

use std::sync::{Mutex, PoisonError};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::device::transition;
use super::photo::Lent;

/// The player's view kept: our texture and what it was copied from.
struct Kept {
    texture: ID3D12Resource,
    width: u64,
    height: u32,
    format: DXGI_FORMAT,
}

// SAFETY: D3D12 resources are free-threaded; the kept view is only touched under its lock.
unsafe impl Send for Kept {}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

/// The back buffer copied into a new texture of ours, kept until [`let_go`].
///
/// # Safety
/// An open list on the lent device, before anything is drawn into the back buffer, which is in
/// the render-target state.
pub(super) unsafe fn keep(lent: &Lent<'_>) -> Result<(), String> {
    // SAFETY: a live resource.
    let desc = unsafe { lent.target.GetDesc() };
    // SAFETY: plain creation of a texture.
    let texture = unsafe { texture_like(lent.device, &desc) }.map_err(|e| e.to_string())?;
    // SAFETY: an open list; the back buffer goes back to the render-target state it came in, and
    // our texture is left ready to be copied from.
    unsafe {
        lent.list.ResourceBarrier(&[transition(
            lent.target,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        lent.list.CopyResource(&texture, lent.target);
        lent.list.ResourceBarrier(&[
            transition(
                lent.target,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            ),
            transition(
                &texture,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            ),
        ]);
    }
    (lent.keep)(texture.as_raw());
    *KEPT.lock().unwrap_or_else(PoisonError::into_inner) = Some(Kept {
        texture,
        width: desc.Width,
        height: desc.Height,
        format: desc.Format,
    });
    Ok(())
}

/// The kept view copied over the back buffer; refused when none is kept or the back buffer is
/// no longer of its size and format.
///
/// # Safety
/// As [`keep`].
pub(super) unsafe fn cover(lent: &Lent<'_>) -> Result<(), String> {
    let kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(kept) = kept.as_ref() else {
        return Err("the player's view was not kept".to_owned());
    };
    // SAFETY: a live resource.
    let desc = unsafe { lent.target.GetDesc() };
    if (desc.Width, desc.Height, desc.Format) != (kept.width, kept.height, kept.format) {
        return Err("the game's frame changed its size while the photo was taken".to_owned());
    }
    // SAFETY: an open list; the back buffer goes back to the render-target state it came in.
    unsafe {
        lent.list.ResourceBarrier(&[transition(
            lent.target,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )]);
        lent.list.CopyResource(lent.target, &kept.texture);
        lent.list.ResourceBarrier(&[transition(
            lent.target,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        )]);
    }
    (lent.keep)(kept.texture.as_raw());
    Ok(())
}

/// The kept view let go: the runtime holds its own reference until the lists that read it ran.
pub(super) fn let_go() {
    *KEPT.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// A texture of ours like the back buffer `desc` describes: its size and format, nothing drawn
/// into it, waiting to be copied into.
///
/// # Safety
/// `device` is live.
unsafe fn texture_like(
    device: &ID3D12Device,
    desc: &D3D12_RESOURCE_DESC,
) -> windows::core::Result<ID3D12Resource> {
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain creation of a texture.
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                ..Default::default()
            },
            D3D12_HEAP_FLAG_NONE,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: desc.Width,
                Height: desc.Height,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: desc.Format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                ..Default::default()
            },
            D3D12_RESOURCE_STATE_COPY_DEST,
            None,
            &mut made,
        )?;
    }
    made.ok_or_else(windows::core::Error::empty)
}
