// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How far away what the game drew is, for the pages in the world ([`super::quads`]): a copy of
//! the game's own depth picture, with the camera it was drawn from, so that whatever stands nearer
//! than a page hides it.
//!
//! - **Which picture.** The game draws into several depth pictures of the size it draws the
//!   world at. The world's own is the one it takes in and out of drawing by far the most: they are
//!   counted (`Follow::count`) and the most used is followed (`choose`).
//! - **When.** Every time the game is done drawing into it, right where its own list says so
//!   ([`hook`]): there the picture's state is known and nothing can have been drawn over it. The
//!   last copy of a frame is the whole frame's. It counts from the moment its list is submitted.
//! - **With what.** The camera of that same frame (`romevi_game::viewport`), so a page and
//!   what it is compared with are always of one frame, whatever is presented in between.
//!
//! All of it is on the graphics device every runtime runs the game on, so it needs none of
//! ROME VI's own. Nothing is counted or copied while no page is in the world. Where there is no
//! depth (another way to draw, a graphics setting not known here), the pages are drawn over the
//! picture, and the log says so once.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use romevi_game::viewport::Eye;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::pages::dui::space::View;

mod follow;
mod hook;
mod shape;
mod tables;
#[cfg(test)]
mod tests;

use follow::Follow;
pub(super) use hook::{install, plain_barrier, turn};

/// Whether a page is in the world: only then is anything followed.
static WANTED: AtomicBool = AtomicBool::new(false);
static FOLLOW: Mutex<Follow> = Mutex::new(Follow::new());

fn follow() -> MutexGuard<'static, Follow> {
    FOLLOW.lock().unwrap_or_else(|e| e.into_inner())
}

/// A page is in the world, or none is any more (the game's thread, every tick).
pub(crate) fn want(wanted: bool) {
    if WANTED.swap(wanted, Ordering::AcqRel) != wanted {
        follow().begin();
        super::scene::begin();
    }
}

/// A frame is presented.
pub(super) fn presented() {
    let drawn = {
        let mut follow = follow();
        follow.presented();
        // While its depth is not known, the world counts as drawn: the pages wait no longer then.
        std::mem::take(&mut follow.used) || follow.main.is_none()
    };
    if WANTED.load(Ordering::Acquire) {
        super::scene::presented(drawn);
    } else {
        super::scene::rest();
    }
}

/// How the pages in the world are drawn now.
pub(super) enum State {
    /// Behind what stands nearer.
    Behind(WorldDepth),
    /// Not yet: the first depth is a moment away, and a page over the player until then would
    /// flash.
    Wait,
    /// Over the picture.
    Over,
}

/// The depth a frame's pages are compared with.
#[derive(Clone)]
pub(super) struct WorldDepth {
    /// At rest in the common state.
    pub(super) texture: ID3D12Resource,
    pub(super) format: DXGI_FORMAT,
    pub(super) eye: Eye,
}

/// Whether the graphics device cannot be followed in this game run.
pub(super) fn refused() -> bool {
    follow().refused
}

/// As [`state`], for a frame of the game's seen from `eye`: its own depth where that is there.
pub(super) fn state_of(eye: &Eye) -> State {
    let mut follow = follow();
    match follow.of(eye) {
        Some(held) => State::Behind(held),
        None => follow.state(Some(&eye.into())),
    }
}

/// How the pages are drawn in a frame seen from `now` (none when no camera reads).
pub(super) fn state(now: Option<&View>) -> State {
    if !WANTED.load(Ordering::Acquire) {
        return State::Over;
    }
    follow().state(now)
}
