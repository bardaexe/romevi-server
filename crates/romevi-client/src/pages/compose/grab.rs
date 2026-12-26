// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Frames of the game's picture for a screen recording (`crate::pages::screen_grab`): at a
//! present, before anything is drawn into the back buffer, a frame due is copied into a
//! read-back buffer on the list the runtime lends, as a photo is ([`super::photo`]). Each copy
//! is handed over once the runtime let go of the buffer; nothing is read here, on the present.
//!
//! Needs an in-game check: that three buffers are enough for the frames to keep their rate,
//! and what a copy every few frames costs the frame time at large back buffers.

use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use super::Present;
use super::photo::{Copied, Lent, copy_frame, copy_size, only_ours};
use crate::pages::screen_grab::{self, Grabbed};

/// The presents a copy may take before it is given up.
const MOST_PRESENTS: u32 = 600;

/// A copy made, waiting for its list to run.
struct InFlight {
    copied: Copied,
    at: Instant,
    /// Presents since the copy.
    waited: u32,
}

// SAFETY: D3D12 resources are free-threaded; the copies are only touched under their lock.
unsafe impl Send for InFlight {}

static COPIES: Mutex<Vec<InFlight>> = Mutex::new(Vec::new());

/// At a present, before anything is drawn: a photo for the server, and a recording's frame.
///
/// # Safety
/// As [`frame`].
pub(super) unsafe fn for_the_server(present: &Present, keep: &dyn Fn(*mut c_void)) {
    // SAFETY: the caller's contract.
    unsafe {
        super::photo::frame(present, keep);
        frame(present, keep);
    }
}

/// At a present, before anything is drawn: the copies whose list has run are handed over, and
/// a frame due is copied. `present` is the runtime's, checked usable.
///
/// # Safety
/// As `super::draw::present`, before anything is drawn into the back buffer; `keep` hands
/// objects to the runtime.
unsafe fn frame(present: &Present, keep: &dyn Fn(*mut c_void)) {
    let mut copies = COPIES.lock().unwrap_or_else(PoisonError::into_inner);
    hand_over(&mut copies);
    let now = Instant::now();
    let (_, bytes) = copy_size(present);
    let shown = screen_grab::Shown {
        width: present.width,
        height: present.height,
        hdr: present.color != 0,
    };
    let Some(into) = screen_grab::wanted(shown, bytes, now) else {
        return;
    };
    // SAFETY: the caller's contract.
    let Some((device, list, target)) = (unsafe { super::draw::lent(present) }) else {
        return screen_grab::lost();
    };
    let lent = Lent {
        device,
        list,
        target,
        present,
        keep,
    };
    // SAFETY: an open list on `device` and the back buffer in the render-target state.
    match unsafe { copy_frame(&lent, into) } {
        Ok(copied) => copies.push(InFlight {
            copied,
            at: now,
            waited: 0,
        }),
        Err(why) => screen_grab::copied(Err(why)),
    }
}

/// The copies the runtime let go of go to the recording; one that waited too long is given up.
fn hand_over(copies: &mut Vec<InFlight>) {
    let mut at = 0;
    while at < copies.len() {
        copies[at].waited += 1;
        // SAFETY: our own buffer.
        if unsafe { only_ours(&copies[at].copied.buffer) } {
            let InFlight {
                copied, at: taken, ..
            } = copies.swap_remove(at);
            screen_grab::copied(Ok(Grabbed {
                buffer: copied.buffer,
                width: copied.width,
                height: copied.height,
                pitch: copied.pitch,
                layout: copied.layout,
                at: taken,
            }));
        } else if copies[at].waited > MOST_PRESENTS {
            copies.swap_remove(at);
            screen_grab::lost();
        } else {
            at += 1;
        }
    }
}
