// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages drawn into the game's picture at its place, in a list of ours.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::super::quads::Quads;
use super::super::{Present, VERSION, world};
use super::follow::Drawable;
use super::lists::Lists;
use super::steps::{DRAWN_INTO, turn};

/// How the game's finished picture is shown ([`Present::color`] and [`Present::paper_white`], as
/// bits), which the game's own picture is made for as well.
static COLOR: AtomicU32 = AtomicU32::new(0);
static PAPER_WHITE: AtomicU32 = AtomicU32::new(0);

/// What draws the pages there.
struct Drawing {
    lists: Lists,
    quads: Quads,
}

// SAFETY: Direct3D 12 objects are free-threaded; the rest is plain data.
unsafe impl Send for Drawing {}

/// Made at the first place; its error when it could not be (not tried again).
static DRAWING: Mutex<Option<Result<Drawing, String>>> = Mutex::new(None);

/// The runtime shows a frame with this [`Present::color`] and [`Present::paper_white`].
pub(in crate::pages::compose) fn shown_as(color: u32, paper_white: f32) {
    COLOR.store(color, Ordering::Relaxed);
    PAPER_WHITE.store(paper_white.to_bits(), Ordering::Relaxed);
}

/// No page is in the world: what drew them lets go of their pictures once the graphics card is
/// done with them.
pub(in crate::pages::compose) fn rest() {
    // A list being submitted now has it: the next present asks again.
    let Ok(mut drawing) = DRAWING.try_lock() else {
        return;
    };
    if let Some(Ok(drawing)) = drawing.as_mut()
        && drawing.lists.rest()
    {
        drawing.quads.forget_gone(&[], &|_| {});
    }
}

/// The list that draws the pages into the picture at `place`, to be submitted to `queue` (which
/// takes lists that draw) right after the list the place is at; none when there is nothing to
/// draw. [`submitted`] follows.
pub(in crate::pages::compose) fn record(Drawable(taken): &Drawable) -> Option<ID3D12CommandList> {
    let seen = world::in_scene(&taken.eye);
    let mut slot = DRAWING.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.duis.iter().any(|dui| !dui.quads.is_empty()) {
        return None;
    }
    // Made anew for another device: the game made its own anew.
    let device = device_of(&taken.picture)?;
    slot.take_if(|drawing| {
        matches!(drawing, Ok(drawing) if drawing.lists.device().as_raw() != device.as_raw())
    });
    let drawing = slot
        .get_or_insert_with(|| {
            Drawing::new(&device).map_err(|error| {
                tracing::warn!("pages in the world cannot be drawn: {error}");
                error.to_string()
            })
        })
        .as_mut()
        .ok()?;
    let Drawing { lists, quads } = drawing;
    let frame = Present {
        size: size_of::<Present>() as u32,
        version: VERSION,
        device: std::ptr::null_mut(),
        list: std::ptr::null_mut(),
        target: std::ptr::null_mut(),
        format: taken.format.0 as u32,
        width: taken.size[0],
        height: taken.size[1],
        color: COLOR.load(Ordering::Relaxed),
        paper_white: f32::from_bits(PAPER_WHITE.load(Ordering::Relaxed)),
        keep: None,
        keep_context: std::ptr::null_mut(),
    };
    let recorded = lists.record(|list, keep| {
        // SAFETY: an open list of ours on the picture's device; the lists before it leave the
        // picture as the game's barrier says, and so does ours.
        let drawn = unsafe {
            turn(list, &taken.picture, taken.left, DRAWN_INTO);
            let drawn = quads.draw(
                &device,
                list,
                &taken.picture,
                &frame,
                &seen.duis,
                seen.depth.as_ref(),
                keep,
            );
            turn(list, &taken.picture, DRAWN_INTO, taken.left);
            drawn
        };
        drawn.unwrap_or_else(|error| {
            tracing::warn!("pages in the world: a frame was not drawn: {error}");
            // What was recorded before the error still has to run: an upload may be in it.
            true
        })
    });
    recorded.unwrap_or_else(|error| {
        tracing::warn!("pages in the world: a list was not recorded: {error}");
        None
    })
}

/// The list [`record`] gave was submitted to `queue`.
pub(in crate::pages::compose) fn submitted(queue: &ID3D12CommandQueue) {
    let drawing = DRAWING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(Ok(drawing)) = drawing.as_ref()
        && let Err(error) = drawing.lists.submitted(queue)
    {
        tracing::warn!("pages in the world: a list cannot be waited for: {error}");
    }
}

/// The device `picture` is of.
fn device_of(picture: &ID3D12Resource) -> Option<ID3D12Device> {
    let mut device: Option<ID3D12Device> = None;
    // SAFETY: a live resource's device.
    unsafe { picture.GetDevice(&mut device) }.ok()?;
    device
}

impl Drawing {
    fn new(device: &ID3D12Device) -> windows::core::Result<Self> {
        Ok(Self {
            quads: Quads::new(device)?,
            lists: Lists::new(device.clone())?,
        })
    }
}
