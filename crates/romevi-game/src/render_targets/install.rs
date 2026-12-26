// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The three handlers checked and detoured, once, while the runtime attaches the framework.

use std::sync::OnceLock;
use std::sync::atomic::AtomicUsize;

use super::handlers::{
    ALLOCATE_NEXT, DEALLOCATE_NEXT, PUT_NEXT, on_allocate, on_deallocate, on_put,
};
use super::{HANDLERS, HASH_WITHIN, Handler, prologue};
use crate::callhook::{self, ENTRY_BYTES, Entry};
use crate::image::Image;

/// What came of the three: in (and how the entry was), or why not, by handler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hooked {
    In(Entry),
    /// The handler does not name the native's id: another game build.
    NotThisBuild,
    /// The handler's first bytes are not instructions known to move, nor a runtime's jump.
    Unknown([u8; ENTRY_BYTES]),
    /// Another handler was refused, so this one was left alone.
    LeftAlone,
    /// The detour could not be placed.
    Refused(String),
}

/// The outcome of [`install`], kept for [`supported`].
static OUTCOME: OnceLock<bool> = OnceLock::new();

/// Whether all three are detoured: the framework can tell which target is on which entity.
pub fn supported() -> bool {
    OUTCOME.get().copied().unwrap_or(false)
}

/// A handler's first bytes, for the log (none when they cannot be read).
pub fn entry(image: &Image, handler: &Handler) -> Option<[u8; ENTRY_BYTES]> {
    image.read::<ENTRY_BYTES>(image.at(handler.offset))
}

/// How `handler`'s entry may be detoured: the bytes that move (empty for a runtime's jump), or
/// why it may not.
fn checked(image: &Image, handler: &Handler) -> Result<Vec<u8>, Hooked> {
    let mut code = [0u8; HASH_WITHIN];
    if !image.read_into(image.at(handler.offset), &mut code)
        || !crate::natives::identifies(&code, handler.id)
    {
        return Err(Hooked::NotThisBuild);
    }
    let mut first = [0u8; ENTRY_BYTES];
    first.copy_from_slice(&code[..ENTRY_BYTES]);
    if let Some(length) = prologue::movable(&first) {
        return Ok(first[..length].to_vec());
    }
    let at = image.at(handler.offset) as usize;
    match callhook::classify(at, &first, &[]) {
        Some(_) => Ok(Vec::new()),
        None => Err(Hooked::Unknown(first)),
    }
}

/// The detour of each handler and where it goes on, in [`HANDLERS`]' order.
fn detours() -> [(usize, &'static AtomicUsize); 3] {
    [
        (on_allocate as *const () as usize, &ALLOCATE_NEXT),
        (on_put as *const () as usize, &PUT_NEXT),
        (on_deallocate as *const () as usize, &DEALLOCATE_NEXT),
    ]
}

/// Check the three handlers and, when all three are as expected, detour them. Only while the
/// runtime attaches the framework, before any game thread runs; once. What came of each.
pub fn install(image: &Image) -> [(Handler, Hooked); 3] {
    let checks = HANDLERS.map(|handler| checked(image, &handler));
    let all = checks.iter().all(Result::is_ok);
    let mut outcome = [0, 1, 2].map(|index| (HANDLERS[index], Hooked::LeftAlone));
    for (index, (check, (replacement, next))) in checks.into_iter().zip(detours()).enumerate() {
        let handler = HANDLERS[index];
        outcome[index].1 = match check {
            Err(why) => why,
            Ok(_) if !all => Hooked::LeftAlone,
            Ok(title) => {
                let entry = image.at(handler.offset) as usize;
                // SAFETY: at attach, before any game thread runs; the entry's bytes were just
                // read and checked; the detour takes the handler's one argument and calls it.
                match unsafe { callhook::chain_detour(entry, &title, replacement, next) } {
                    Ok(kind) => Hooked::In(kind),
                    Err(error) => Hooked::Refused(error.to_string()),
                }
            }
        };
    }
    let placed = outcome
        .iter()
        .all(|(_, hooked)| matches!(hooked, Hooked::In(_)));
    let _ = OUTCOME.set(placed);
    outcome
}
