// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own phone screen into ours. Its target holds the picture only within the frame: at
//! the present it is empty. So it is copied right behind the barrier with which the game ends its
//! drawing on it, in the same list ([`super::depth`] follows the barriers), before the phone is
//! drawn with it.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::depth;
use super::device::transition;
use crate::platform::phone_screen as state;

/// The most targets of the phone's screen kept at once: a phone has one, and another may come before
/// the last is let go.
const KEPT_MOST: usize = 4;

/// The game's targets whose view is made on our texture, and ours.
struct Targets {
    /// The game's textures, each with a reference of ours; the newest last.
    kept: Vec<ID3D12Resource>,
    /// The phone was in the hand since the first of them.
    was_out: bool,
    /// What the phone shows, and the game's screen as last drawn.
    ours: Option<[ID3D12Resource; 2]>,
    /// A page is on the phone: the game's screen is only kept.
    page: bool,
    /// A copy was made of the newest target.
    copied: bool,
}

// SAFETY: D3D12 objects are free-threaded; the rest is plain data.
unsafe impl Send for Targets {}

static TARGETS: Mutex<Targets> = Mutex::new(Targets {
    kept: Vec::new(),
    was_out: false,
    ours: None,
    page: false,
    copied: false,
});
/// Whether any target is kept: the quick answer for every barrier and present.
static ANY_KEPT: AtomicBool = AtomicBool::new(false);

fn targets() -> std::sync::MutexGuard<'static, Targets> {
    TARGETS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn any_kept() -> bool {
    ANY_KEPT.load(Ordering::Acquire)
}

/// Whether the barriers are looked at: a phone's screen goes through ours.
pub(super) fn follows() -> bool {
    any_kept()
}

/// Our textures: what the phone shows, and the one that keeps the game's screen.
pub(super) fn into(shown: &ID3D12Resource, games: &ID3D12Resource) {
    targets().ours = Some([shown.clone(), games.clone()]);
}

/// Whether the texture at this address is one of ours.
pub(super) fn is_ours(address: usize) -> bool {
    let targets = targets();
    let mut ours = targets.ours.iter().flatten();
    ours.any(|texture| texture.as_raw() as usize == address)
}

pub(super) fn page_shows(shows: bool) {
    targets().page = shows;
}

/// The target the game makes a view of its phone's screen of, kept until the phone is put away.
pub(super) fn keep_target(game: &ID3D12Resource, made: &D3D12_RESOURCE_DESC) {
    let mut targets = targets();
    if targets.kept.contains(game) {
        return;
    }
    if targets.kept.len() >= KEPT_MOST {
        // A list that still reads it has a reference of its own.
        targets.kept.remove(0);
    }
    targets.kept.push(game.clone());
    targets.copied = false;
    ANY_KEPT.store(true, Ordering::Release);
    tracing::info!(
        "phone screen: the game's, {} x {} in format {}, goes through ours",
        made.Width,
        made.Height,
        made.Format.0
    );
}

/// Whether a phone whose screen goes through ours is in the hand, or comes out. The targets of one
/// that was put away are let go.
pub(super) fn is_out() -> bool {
    let mut targets = targets();
    let out = state::out();
    if std::mem::replace(&mut targets.was_out, out) && !out {
        // A list that still reads one has a reference of its own.
        targets.kept.clear();
        ANY_KEPT.store(false, Ordering::Release);
    }
    !targets.kept.is_empty()
}

/// As before any phone came out.
#[cfg(test)]
pub(super) fn forget() {
    ANY_KEPT.store(false, Ordering::Release);
    let mut targets = targets();
    targets.kept.clear();
    targets.ours = None;
}

/// Whether `barrier` is of the phone's screen; where it ends the game's drawing on it, the screen
/// is copied.
///
/// # Safety
/// `list` is a live, open `ID3D12GraphicsCommandList7` that has just taken `barrier`, and the
/// barriers are followed ([`depth::install`]).
pub(super) unsafe fn ended(list: *mut c_void, barrier: &D3D12_TEXTURE_BARRIER) -> bool {
    let Some(resource) = barrier.pResource.as_ref() else {
        return false;
    };
    let mut targets = targets();
    if !targets.kept.contains(resource) {
        return false;
    }
    let (before, after) = (barrier.LayoutBefore, barrier.LayoutAfter);
    let done = before == D3D12_BARRIER_LAYOUT_RENDER_TARGET
        && after != D3D12_BARRIER_LAYOUT_RENDER_TARGET
        && after != D3D12_BARRIER_LAYOUT_UNDEFINED;
    // SAFETY: the caller's list.
    let list = unsafe { ID3D12GraphicsCommandList7::from_raw_borrowed(&list) };
    let (Some(list), Some([shown, games]), true) = (list, &targets.ours, done) else {
        return true;
    };
    // SAFETY: the caller's contract; the target is in the layout the barrier left it in, and ours
    // rest in the pixel-shader-resource state. All three have one size and family of formats.
    unsafe {
        if list.GetType() != D3D12_COMMAND_LIST_TYPE_DIRECT {
            return true;
        }
        depth::turn(list, barrier, true);
        copy_from(list, resource, games);
        if !targets.page {
            copy_from(list, resource, shown);
        }
        depth::turn(list, barrier, false);
    }
    if !std::mem::replace(&mut targets.copied, true) {
        tracing::info!(
            "phone screen: the game's is copied as it is drawn (layout {} to {})",
            before.0,
            after.0
        );
    }
    true
}

/// `from` into `to`, both ours.
///
/// # Safety
/// `list` is open; both are alike and rest in the pixel-shader-resource state.
pub(super) unsafe fn copy(
    list: &ID3D12GraphicsCommandList,
    from: &ID3D12Resource,
    to: &ID3D12Resource,
) {
    let (rest, source) = (
        D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        D3D12_RESOURCE_STATE_COPY_SOURCE,
    );
    // SAFETY: the caller's contract.
    unsafe {
        list.ResourceBarrier(&[transition(from, rest, source)]);
        copy_from(list, from, to);
        list.ResourceBarrier(&[transition(from, source, rest)]);
    }
}

/// `from`, which a copy may read now, into `to`, ours.
///
/// # Safety
/// As [`copy`].
unsafe fn copy_from(list: &ID3D12GraphicsCommandList, from: &ID3D12Resource, to: &ID3D12Resource) {
    let (rest, written) = (
        D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    );
    // SAFETY: the caller's contract.
    unsafe {
        list.ResourceBarrier(&[transition(to, rest, written)]);
        list.CopyResource(to, from);
        list.ResourceBarrier(&[transition(to, written, rest)]);
    }
}
