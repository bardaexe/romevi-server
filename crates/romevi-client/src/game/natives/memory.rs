// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The one arena natives are called with, whichever thread ticks.

use std::sync::{Mutex, TryLockError};

use romevi_session::natives::{self, SCRATCH_BYTES, Scratch};

use super::execute::{Failed, ending};

/// The memory natives are called with: the arena, and the scratch laid over it. The scratch
/// goes first, so it is dropped before the memory under it.
pub(super) struct Memory {
    pub(super) scratch: Scratch,
    pub(super) _arena: romevi_game::memory::Arena,
}

// SAFETY: the arena's pages and the scratch over them belong to this value alone (nothing else
// keeps a pointer into them between calls: a call's pointers live for that call only), and the
// value is only reached under `MEMORY`'s lock. Which OS thread holds the lock does not matter.
unsafe impl Send for Memory {}

/// Made on the first call: one arena for the game, whichever thread ticks.
pub(super) static MEMORY: Mutex<Option<Memory>> = Mutex::new(None);

/// Run `body` with the game's call memory, made on the first call. A call made inside another
/// (on the thread that holds it) is refused rather than waited for.
pub(super) fn with_memory<T>(
    memory: &Mutex<Option<Memory>>,
    native: &natives::Native,
    resource: &str,
    body: impl FnOnce(&mut Memory) -> Result<T, Failed>,
) -> Result<T, Failed> {
    let mut memory = match memory.try_lock() {
        Ok(memory) => memory,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => {
            return Err(Failed::Refused(format!(
                "{}: a native cannot run inside another",
                native.name
            )));
        }
    };
    if memory.is_none() {
        let arena = romevi_game::memory::Arena::new(SCRATCH_BYTES)
            .map_err(|error| ending(resource, native, error))?;
        // SAFETY: the arena is page-aligned, readable and writable for its size, and used by
        // nothing else; the scratch is dropped before it (`Memory`).
        let scratch = unsafe { Scratch::over(arena.base(), arena.size()) };
        tracing::info!(
            "native calls are laid out in {} bytes at {:p}, before a guard page",
            arena.size(),
            arena.base()
        );
        *memory = Some(Memory {
            scratch,
            _arena: arena,
        });
    }
    match memory.as_mut() {
        Some(memory) => body(memory),
        None => Err(Failed::Refused("no memory for natives".into())),
    }
}
