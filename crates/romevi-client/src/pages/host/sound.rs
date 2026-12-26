// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages' sound for a recording of the game (`crate::capture`): the host copies what they play
//! into memory the recording made, for as long as it runs. A host started meanwhile is given it too.

use std::sync::{Arc, Mutex, PoisonError};

use romevi_nui::ipc::ToHost;
use romevi_nui::launch::Host;
use romevi_nui::sound::Memory;

use super::process::{Out, nui};

/// Where the pages' sound goes, while the game is recorded with it.
static MEMORY: Mutex<Option<Arc<Memory>>> = Mutex::new(None);

/// The pages' sound goes into `memory` from now on; none ends it.
pub(crate) fn record_sound(memory: Option<Arc<Memory>>) {
    *MEMORY.lock().unwrap_or_else(PoisonError::into_inner) = memory;
    if let Some(nui) = nui() {
        nui.out(Out::Sound);
    }
}

/// What `host` is told of it now: the memory, handed to it, or that there is none.
pub(super) fn sound_for(host: &Host) -> ToHost {
    let memory = MEMORY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let memory = memory.and_then(|memory| match host.hand(memory.handle()) {
        Ok(handle) => Some(handle),
        Err(error) => {
            tracing::warn!("pages (NUI): their sound will not be recorded: {error}");
            None
        }
    });
    ToHost::Sound { memory }
}

/// Whether a host just started is to be told.
pub(super) fn wanted() -> bool {
    MEMORY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some()
}
