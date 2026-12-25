// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The framework's own signs over the pages: the notice (`crate::pages::notice`), the voice's
//! sign (`crate::pages::voice_badge`) and the captures' sign (`crate::pages::capture::sign`).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::Present;
use super::device::{Compose, Texture};
use super::upload::{Uploads, copy_rows, upload};
use crate::pages::capture::sign::{self as capture_sign, Sign};
use crate::pages::notice::Panel;
use crate::pages::voice_badge::{self, Badge};

/// The signs one frame draws, those there are.
pub(super) struct Signs {
    pub notice: Option<crate::pages::notice::Shown>,
    pub badge: Option<Badge>,
    pub capture: Option<Sign>,
}

/// A sign's picture kept on the graphics card: its texture, what it shows and where.
pub(super) type Kept<K> = Option<(Texture, K, Panel)>;

impl Compose {
    /// Record the notice's and the signs' draws into `list`, those there are. True when one was
    /// drawn.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    pub(super) unsafe fn draw_signs(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        signs: Signs,
        keep: &dyn Fn(*mut c_void),
    ) -> bool {
        let mut drawn = false;
        if let Some(shown) = signs.notice {
            // SAFETY: the caller's contract.
            drawn |= unsafe { self.draw_notice(device, list, target, present, shown, keep) }
                .unwrap_or_else(|error| {
                    tracing::warn!("the framework's notice was not drawn: {error}");
                    false
                });
        }
        if let Some(badge) = signs.badge {
            // SAFETY: the caller's contract.
            let shown = unsafe { self.draw_badge(device, list, target, present, badge, keep) }
                .unwrap_or_else(|error| {
                    tracing::debug!("the voice's sign was not drawn: {error}");
                    false
                });
            if shown {
                voice_badge::drawn(std::time::Instant::now());
            }
            drawn |= shown;
        }
        if let Some(sign) = signs.capture {
            // SAFETY: the caller's contract.
            let shown = unsafe { self.draw_capture(device, list, target, present, sign, keep) }
                .unwrap_or_else(|error| {
                    tracing::warn!("the captures' sign was not drawn: {error}");
                    false
                });
            if shown {
                capture_sign::drawn(std::time::Instant::now());
            }
            drawn |= shown;
        }
        drawn
    }

    /// Record the voice sign's draw into `list`.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    unsafe fn draw_badge(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        badge: Badge,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let panel = voice_badge::panel(present.width, present.height);
        let paint = || voice_badge::paint(badge, panel.width, panel.height);
        let (slot, uploads) = (&mut self.badge, &mut self.badge_uploads);
        // SAFETY: the caller's contract.
        let made = unsafe { current(device, list, (slot, uploads), &badge, panel, &paint, keep) };
        let Some(resource) = made? else {
            return Ok(false);
        };
        // SAFETY: the caller's contract.
        unsafe { self.blit(device, list, target, present, &resource, panel, keep) }
    }

    /// Record the captures' sign's draw into `list`.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    unsafe fn draw_capture(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        sign: Sign,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let panel = capture_sign::panel(present.width, present.height);
        let paint = || capture_sign::paint(&sign, panel.width, panel.height);
        let (slot, uploads) = (&mut self.capture, &mut self.capture_uploads);
        // SAFETY: the caller's contract.
        let made = unsafe { current(device, list, (slot, uploads), &sign, panel, &paint, keep) };
        let Some(resource) = made? else {
            return Ok(false);
        };
        // SAFETY: the caller's contract.
        unsafe { self.blit(device, list, target, present, &resource, panel, keep) }
    }
}

/// The texture of a sign showing `shows` in `panel`: kept in `slot` and painted again (`paint`)
/// only when what it shows or the frame's size changed. None when nothing can be drawn.
///
/// # Safety
/// As [`Compose::draw`].
unsafe fn current<K: Clone + PartialEq>(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    (slot, uploads): (&mut Kept<K>, &mut Uploads),
    shows: &K,
    panel: Panel,
    paint: &dyn Fn() -> Option<Vec<u8>>,
    keep: &dyn Fn(*mut c_void),
) -> windows::core::Result<Option<ID3D12Resource>> {
    if panel.width == 0 || panel.height == 0 {
        return Ok(None);
    }
    let fresh = slot
        .as_ref()
        .is_some_and(|(_, kept, made)| kept == shows && *made == panel);
    if !fresh {
        let Some(pixels) = paint() else {
            static TOLD: AtomicBool = AtomicBool::new(false);
            if !TOLD.swap(true, Ordering::AcqRel) {
                tracing::warn!("the framework's signs cannot be drawn: no text from GDI");
            }
            return Ok(None);
        };
        let mut texture = slot.take().map(|(texture, _, _)| texture);
        // SAFETY: the caller's contract.
        let uploaded = unsafe {
            upload(
                device,
                list,
                &mut texture,
                uploads,
                &mut |memory, pitch| copy_rows(&pixels, panel.width, memory, pitch),
                (panel.width, panel.height, 0),
                keep,
            )
        };
        if let Err(error) = uploaded {
            // A list still running may read it.
            if let Some(old) = texture {
                keep(old.resource.as_raw());
            }
            return Err(error);
        }
        let Some(texture) = texture else {
            return Ok(None);
        };
        *slot = Some((texture, shows.clone(), panel));
    }
    Ok(slot
        .as_ref()
        .map(|(texture, _, _)| texture.resource.clone()))
}
