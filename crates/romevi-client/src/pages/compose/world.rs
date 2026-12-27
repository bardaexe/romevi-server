// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages in the world in a frame: what they are seen from, what hides them, and the frame's
//! part in which they are drawn.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use romevi_game::viewport::Eye;
use windows::Win32::Graphics::Direct3D12::*;

use super::device::{BROKEN, COMPOSE, Compose};
use super::draw::{lent, made_for, unusable};
use super::quads::Quads;
use super::{Present, depth, scene};
use crate::pages::dui::space::View;
use crate::pages::notice::Place;

/// The pages in the world, as one frame sees them.
#[derive(Default)]
pub(super) struct World {
    pub(super) duis: Vec<crate::pages::dui::Drawn>,
    /// The game's depth of the frame they are seen in; without it they are drawn over the picture.
    pub(super) depth: Option<depth::WorldDepth>,
}

/// The last frame the pages in the world were gathered for, and what they are seen from in it.
static SEEN: Mutex<Option<(u64, Option<View>)>> = Mutex::new(None);

/// What the pages in the world are seen from in the frames now: none when none was gathered in
/// the last few, `Some(None)` when no camera reads yet.
pub(crate) fn world_seen() -> Option<Option<View>> {
    let (frame, view) = (*SEEN.lock().unwrap_or_else(|e| e.into_inner()))?;
    super::draw::lately(frame).then_some(view)
}

/// The pages in the world for a frame `width` by `height`. Behind what stands nearer they are
/// seen from the camera that depth was drawn from, else from the newest one.
pub(super) fn world(width: u32, height: u32) -> World {
    if !crate::pages::dui::any() {
        return World::default();
    }
    let now = crate::pages::dui::seen_from(width, height);
    let place = scene::place(depth::refused());
    if place == scene::Where::Scene {
        return World::default();
    }
    if place == scene::Where::Waiting {
        return gathered(None, None);
    }
    let (view, depth) = match depth::state(now.as_ref()) {
        depth::State::Behind(held) => (Some((&held.eye).into()), Some(held)),
        depth::State::Wait => (None, None),
        depth::State::Over => (now, None),
    };
    gathered(view, depth)
}

/// The pages of a test in a frame seen from the eye given.
#[cfg(test)]
type InTest = Box<dyn Fn(&Eye) -> World>;

#[cfg(test)]
thread_local! {
    /// What a test puts into the game's picture instead of the pages of its resources.
    pub(super) static IN_TEST: std::cell::RefCell<Option<InTest>> =
        const { std::cell::RefCell::new(None) };
}

/// The pages in the world for a frame of the game's, seen from `eye`, drawn into the game's own
/// picture ([`scene`]).
pub(super) fn in_scene(eye: &Eye) -> World {
    #[cfg(test)]
    if let Some(world) = IN_TEST.with_borrow(|world| world.as_ref().map(|world| world(eye))) {
        return world;
    }
    let covered = crate::pages::notice::shown(Instant::now())
        .is_some_and(|notice| notice.place == Place::Whole);
    if covered || crate::platform::join::hides_ui() {
        return World::default();
    }
    match depth::state_of(eye) {
        depth::State::Behind(held) => gathered(Some((&held.eye).into()), Some(held)),
        depth::State::Wait => gathered(None, None),
        depth::State::Over => gathered(Some(eye.into()), None),
    }
}

/// The pages seen from `view`, which is what they are seen from now.
fn gathered(view: Option<View>, depth: Option<depth::WorldDepth>) -> World {
    *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = Some((super::draw::frames(), view));
    World {
        duis: crate::pages::dui::drawn(view.as_ref()),
        depth,
    }
}

/// Whether a frame's pages in the world were drawn by [`present_world`] already.
static WORLD_DRAWN: AtomicBool = AtomicBool::new(false);

/// Whether this frame's were, asked once a frame.
pub(super) fn take_drawn() -> bool {
    WORLD_DRAWN.swap(false, Ordering::AcqRel)
}

/// A frame whose picture of the world is in the back buffer, but not yet the game's own HUD and
/// menus: the pages in the world are drawn now, so that those lie over them. [`super::present`] follows
/// for the same frame and draws the rest. A runtime that does not call this, or a game that draws
/// its HUD into the picture itself, has them under the pages.
///
/// # Safety
/// As [`super::present`].
pub unsafe fn present_world(present: *const Present) {
    if present.is_null()
        || !crate::platform::settings::drawing_layer()
        || BROKEN.load(Ordering::Acquire)
    {
        return;
    }
    // SAFETY: the caller's contract.
    let present = unsafe { &*present };
    let (Some(hand_over), false) = (present.keep, unusable(present)) else {
        return;
    };
    WORLD_DRAWN.store(true, Ordering::Release);
    let covered = crate::pages::notice::shown(Instant::now())
        .is_some_and(|notice| notice.place == Place::Whole);
    if covered || crate::platform::join::hides_ui() {
        return;
    }
    let world = world(present.width, present.height);
    // SAFETY: the caller's contract.
    let Some((device, list, target)) = (unsafe { lent(present) }) else {
        return;
    };
    let mut all = COMPOSE.lock().unwrap_or_else(|e| e.into_inner());
    // Nothing is made for a game with no page in the world.
    if world.duis.is_empty() && !all.iter().any(|compose| compose.quads.is_some()) {
        return;
    }
    let keep = |object: *mut c_void| {
        // SAFETY: the runtime takes its own reference to a live object of ours.
        unsafe { hand_over(present.keep_context, object) };
    };
    if let Some(compose) = made_for(&mut all, device) {
        // SAFETY: live objects, the back buffer in the state the contract promises.
        unsafe { compose.draw_quads(device, list, target, present, &world, &keep) };
    }
}

impl Compose {
    /// Record the pages in the world into `list`, their drawing objects made the first time
    /// one has a picture to show. True when a surface was drawn.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    pub(super) unsafe fn draw_quads(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        world: &World,
        keep: &dyn Fn(*mut c_void),
    ) -> bool {
        let duis = &world.duis;
        if duis.is_empty() && self.quads.is_none() {
            return false;
        }
        let quads = self.quads.get_or_insert_with(|| {
            Quads::new(device).map_err(|error| {
                tracing::warn!("pages in the world cannot be drawn: {error}");
                error.to_string()
            })
        });
        let Ok(quads) = quads else {
            return false;
        };
        if !duis.is_empty() {
            // SAFETY: the device the game's lists are made on.
            unsafe { depth::install(device) };
        }
        let depth = world.depth.as_ref();
        // SAFETY: the caller's contract.
        unsafe { quads.draw(device, list, target, present, duis, depth, keep) }.unwrap_or_else(
            |error| {
                tracing::warn!("pages in the world: a frame was not drawn: {error}");
                false
            },
        )
    }
}
