// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pipes between the game and the host.

use std::os::windows::io::OwnedHandle;
use windows::Win32::{
    Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation},
    System::Pipes::CreatePipe,
};

use super::*;

/// The room in a pipe's buffer, in bytes: 1 MiB.
const PIPE_BUFFER: u32 = 1 << 20;

/// A pipe whose one end the host inherits: (the game's end, the host's end). The game's end is
/// never inheritable, not even for a moment (another start in the game, one that hands down
/// every inheritable handle, could take it); the host's is, until the host is started and it
/// is closed here.
pub(super) fn pipe(host_reads: bool) -> Result<(OwnedHandle, OwnedHandle), String> {
    let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
    // SAFETY: out pointers to two handles, owned below; neither is inheritable.
    unsafe { CreatePipe(&mut read, &mut write, None, PIPE_BUFFER) }
        .map_err(|e| error("a pipe", e))?;
    let (read, write) = (owned(read), owned(write));
    let (game, host) = if host_reads {
        (write, read)
    } else {
        (read, write)
    };
    // SAFETY: the host's end is ours; the host inherits it (and only it, the handle list).
    unsafe { SetHandleInformation(handle(&host), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
        .map_err(|e| error("a pipe", e))?;
    Ok((game, host))
}
