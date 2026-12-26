// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The three detours: each reads the call's cells with guarded reads, lets the game's handler
//! run, and records what it saw. Nothing of the game's is called but the handler itself.

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::cells::{self, CELLS};
use super::queue::{listening, record};
use crate::image::Image;

/// Where each detoured handler goes on (its trampoline, or where a runtime's jump went); 0
/// before [`super::install`].
pub(super) static ALLOCATE_NEXT: AtomicUsize = AtomicUsize::new(0);
pub(super) static PUT_NEXT: AtomicUsize = AtomicUsize::new(0);
pub(super) static DEALLOCATE_NEXT: AtomicUsize = AtomicUsize::new(0);

/// A native's handler: it takes the call's context.
type Handler = unsafe extern "C" fn(*mut c_void);

/// The call context's first two fields, as the game's script VM lays them out
/// (`crate::natives`): the argument cells, then the result cells.
const ARGS_FIELD: u64 = 0;
const RESULTS_FIELD: u64 = 8;
/// A cell's bytes.
const CELL_BYTES: u64 = 8;

/// Runs the handler the detour stands in front of.
///
/// # Safety
/// `next` was set by [`super::install`] before the entry was changed; `context` is the game's.
unsafe fn go_on(next: &AtomicUsize, context: *mut c_void) {
    // SAFETY: the caller's promise: the game's own handler (or what a runtime put in front of
    // it), which takes the context the game gave.
    unsafe {
        let handler: Handler = std::mem::transmute(next.load(Ordering::Acquire));
        handler(context);
    }
}

/// The first [`CELLS`] argument cells of `context`, read with guarded reads.
fn arguments(image: &Image, context: *mut c_void) -> Option<[u64; CELLS]> {
    let args = image.read_u64(context as u64 + ARGS_FIELD)?;
    let mut cells = [0u64; CELLS];
    for (index, cell) in cells.iter_mut().enumerate() {
        *cell = image.read_u64(args + index as u64 * CELL_BYTES)?;
    }
    Some(cells)
}

/// The first result cell of `context`, after the handler ran.
fn answer(image: &Image, context: *mut c_void) -> Option<u64> {
    let results = image.read_u64(context as u64 + RESULTS_FIELD)?;
    image.read_u64(results)
}

/// The cells of this call, when the framework listens; a panic reads as none.
fn cells_now(context: *mut c_void) -> Option<(&'static Image, [u64; CELLS])> {
    if !listening() {
        return None;
    }
    let image = Image::get()?;
    std::panic::catch_unwind(|| arguments(image, context))
        .ok()
        .flatten()
        .map(|cells| (image, cells))
}

/// `_ALLOCATE_RENDER_TARGET`'s detour.
pub(super) unsafe extern "C" fn on_allocate(context: *mut c_void) {
    let before = cells_now(context);
    // SAFETY: the game's call, passed on.
    unsafe { go_on(&ALLOCATE_NEXT, context) };
    if let Some((image, cells)) = before {
        let _ = std::panic::catch_unwind(|| {
            if let Some(event) = answer(image, context).and_then(|id| cells::asked(cells, id)) {
                record(event);
            }
        });
    }
}

/// `_UPDATE_RENDER_TARGET_ON_ENTITY`'s detour.
pub(super) unsafe extern "C" fn on_put(context: *mut c_void) {
    if let Some((_, cells)) = cells_now(context) {
        let _ = std::panic::catch_unwind(|| cells::put(cells).map(record));
    }
    // SAFETY: the game's call, passed on.
    unsafe { go_on(&PUT_NEXT, context) };
}

/// `_DEALLOCATE_RENDER_TARGET`'s detour.
pub(super) unsafe extern "C" fn on_deallocate(context: *mut c_void) {
    if let Some((_, cells)) = cells_now(context) {
        let _ = std::panic::catch_unwind(|| record(cells::freed(cells)));
    }
    // SAFETY: the game's call, passed on.
    unsafe { go_on(&DEALLOCATE_NEXT, context) };
}
