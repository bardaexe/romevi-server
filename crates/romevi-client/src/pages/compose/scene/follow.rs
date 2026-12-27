// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's picture of the world followed from frame to frame, and what the pages do while it is
//! not known.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use romevi_game::viewport::Eye;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::core::Interface;

use super::choose::{self, Pictures};
use super::steps::{Side, may_be, step};

/// Presents in which the world is drawn and its picture is not found, after which the pages are
/// drawn over the finished one.
pub(super) const PATIENCE: u32 = 120;

/// The game's picture of the world at its place in a frame.
pub(super) struct Taken {
    pub(super) picture: ID3D12Resource,
    pub(super) size: [u32; 2],
    pub(super) format: DXGI_FORMAT,
    pub(super) eye: Eye,
    /// How the list before leaves it.
    pub(super) left: Side,
}

/// What is known of the game's pictures, and since when its place was missed.
struct Follow {
    pictures: Pictures<Taken>,
    presents: u64,
    /// Presents with the world drawn since the last place.
    missed: u32,
    /// Whether a place was there since a page came into the world.
    found: bool,
    /// What the log was told last: into the game's picture, or over the finished one.
    told: Option<bool>,
}

// SAFETY: Direct3D 12 objects are free-threaded; the rest is plain data.
unsafe impl Send for Follow {}

static FOLLOW: Mutex<Follow> = Mutex::new(Follow {
    pictures: Pictures::new(),
    presents: 0,
    missed: 0,
    found: false,
    told: None,
});
/// Whether a list on its way has a place: the quick answer.
static WAITS: AtomicBool = AtomicBool::new(false);

fn follow() -> MutexGuard<'static, Follow> {
    FOLLOW.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where the pages in the world are drawn now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::pages::compose) enum Where {
    /// Into the game's picture, by this module.
    Scene,
    /// Not known yet: nowhere.
    Waiting,
    /// Over the finished picture.
    Over,
}

/// See [`Where`]; `refused`: the graphics device cannot be followed.
pub(in crate::pages::compose) fn place(refused: bool) -> Where {
    let mut follow = follow();
    if refused || follow.missed > PATIENCE {
        if follow.told != Some(false) {
            follow.told = Some(false);
            tracing::warn!(
                "pages in the world: they are drawn over the finished picture, also over the \
                 game's HUD and menus: {}",
                if refused {
                    "the graphics device could not be followed"
                } else {
                    "the game's picture of the world was not found before its HUD"
                }
            );
        }
        return Where::Over;
    }
    if follow.found {
        Where::Scene
    } else {
        Where::Waiting
    }
}

/// A page came into the world, or the last one left it.
pub(in crate::pages::compose) fn begin() {
    let mut follow = follow();
    follow.pictures.begin();
    (follow.presents, follow.missed, follow.found) = (0, 0, false);
    WAITS.store(false, Ordering::Release);
}

/// A frame is presented, in which the game drew the world or not.
pub(in crate::pages::compose) fn presented(world_drawn: bool) {
    let mut follow = follow();
    follow.presents += 1;
    follow.missed = follow.missed.saturating_add(u32::from(world_drawn));
    if follow.presents.is_multiple_of(choose::WINDOW) {
        follow.pictures.look();
    }
}

/// `list` has just taken `barrier`, which [`concerns`] this, in a frame seen from `eye`.
pub(in crate::pages::compose) fn seen(list: usize, barrier: &D3D12_TEXTURE_BARRIER, eye: Eye) {
    let Some(picture) = barrier.pResource.as_ref() else {
        return;
    };
    // SAFETY: a live resource's description.
    let desc = unsafe { picture.GetDesc() };
    let size = [desc.Width as u32, desc.Height];
    let address = picture.as_raw() as usize;
    if !may_be(&desc) || !choose::fits(size, eye.size) {
        return;
    }
    let taken = Taken {
        picture: picture.clone(),
        size,
        format: desc.Format,
        eye,
        left: (barrier.SyncAfter, barrier.AccessAfter, barrier.LayoutAfter),
    };
    if follow()
        .pictures
        .takes(list, (address, size), step(barrier), taken)
    {
        WAITS.store(true, Ordering::Release);
    }
}

/// Whether a list about to be submitted may have a place.
pub(in crate::pages::compose) fn waits() -> bool {
    WAITS.load(Ordering::Acquire)
}

/// The first of `lists`, about to be submitted, that leaves the world's picture done, and the
/// picture there.
pub(in crate::pages::compose) fn done_after(lists: &[usize]) -> Option<(usize, Drawable)> {
    let mut follow = follow();
    let found = follow.pictures.take(lists);
    WAITS.store(follow.pictures.waits(), Ordering::Release);
    let (index, taken) = found?;
    (follow.missed, follow.found) = (0, true);
    if follow.told != Some(true) {
        follow.told = Some(true);
        tracing::info!(
            "pages in the world: they are drawn into the game's own picture of the world, under \
             its HUD ({}x{}, format {})",
            taken.size[0],
            taken.size[1],
            taken.format.0
        );
    }
    Some((index, Drawable(taken)))
}

/// A place taken by [`done_after`].
pub(in crate::pages::compose) struct Drawable(pub(super) Taken);
