// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The framework's own signs over the pages: the notice (`crate::pages::notice`) and the voice's
//! sign (`crate::pages::voice_badge`).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::Present;
use super::device::Compose;
use super::upload::{Fill, copy_rows, upload};
use crate::pages::voice_badge::{self, Badge};

impl Compose {
    /// Record the notice's and the voice sign's draws into `list`, those there are. True when
    /// one was drawn.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    pub(super) unsafe fn draw_signs(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        (notice, badge): (Option<crate::pages::notice::Shown>, Option<Badge>),
        keep: &dyn Fn(*mut c_void),
    ) -> bool {
        let mut drawn = false;
        if let Some(shown) = notice {
            // SAFETY: the caller's contract.
            drawn |= unsafe { self.draw_notice(device, list, target, present, shown, keep) }
                .unwrap_or_else(|error| {
                    tracing::warn!("the framework's notice was not drawn: {error}");
                    false
                });
        }
        if let Some(badge) = badge {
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
        drawn
    }

    /// Record the voice sign's draw into `list`: its picture painted again if the sign or the
    /// frame's size changed, then blended over its corner of `target`.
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
        if panel.width == 0 || panel.height == 0 {
            return Ok(false);
        }
        let current = self
            .badge
            .as_ref()
            .is_some_and(|(_, sign, made)| *sign == badge && *made == panel);
        if !current {
            let Some(pixels) = voice_badge::paint(badge, panel.width, panel.height) else {
                static TOLD: AtomicBool = AtomicBool::new(false);
                if !TOLD.swap(true, Ordering::AcqRel) {
                    tracing::warn!("the voice's sign cannot be drawn: no text from GDI");
                }
                return Ok(false);
            };
            let mut texture = self.badge.take().map(|(texture, _, _)| texture);
            // SAFETY: the caller's contract.
            let uploaded = unsafe {
                upload(
                    device,
                    list,
                    &mut texture,
                    &mut self.badge_uploads,
                    &mut |memory, pitch| copy_rows(&pixels, panel.width, memory, pitch),
                    Fill::whole(panel.width, panel.height),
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
                return Ok(false);
            };
            self.badge = Some((texture, badge, panel));
        }
        let Some(resource) = self.badge.as_ref().map(|(t, _, _)| t.resource.clone()) else {
            return Ok(false);
        };
        // SAFETY: the caller's contract.
        unsafe { self.blit(device, list, target, present, &resource, panel, keep) }
    }
}
