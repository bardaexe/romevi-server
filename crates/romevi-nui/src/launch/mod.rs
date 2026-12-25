// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Starting the host locked down. What a page runs was written by a server, and servers are not
//! trusted: the host is a process that can reach almost nothing of the player's PC.
//!
//! - An **AppContainer** (`ROMEVI.Pages`): no file of the player's, no device (camera,
//!   microphone), no other program's windows or named objects, and no network unless a page
//!   lists sites ([`Options::network`]: then the `internetClient` capability, the internet
//!   and nothing on this PC or its network). It reads the folder it runs from, which this
//!   grants it, and writes only its own folder (`%LOCALAPPDATA%\Packages\romevi.pages`).
//! - A **restricted token** under it: no privileges, and the Administrators group only to deny.
//! - A **job**: one process (no child), memory and processor capped ([`Limits`]), no
//!   clipboard, no desktop or display changes, no other process's windows; it ends with
//!   the game (the job closes with the game's handle to it).
//! - **Above-normal priority** ([`Priority`]): a window-less background process at normal
//!   priority gets next to no processor time beside a game that fills every core, and the
//!   pages then lag or stop. So that the game does not wait for pages either, the host makes fewer
//!   pictures when the processor is short (`crate::pace`), and the job's processor cap holds it to its
//!   share.
//! - **Mitigations**: no extension points (no DLL that Windows would inject), no DLL from the
//!   network or written by a low process, heap corruption ends the process. Strict handle
//!   checks stay on as the AppContainer gives them, unless the player turned them off
//!   ([`Options::strict_handles`], `STRICT_HANDLES_OFF` says why one would).
//!
//! Its only links to the game are two pipes and the picture's memory, handed to it at start
//! and nothing else (the handle list): no socket, no name another program could open.
//!
//! The player's own overlay ([`crate::social`]) runs in the same program held the same way, in an
//! AppContainer of its own (`ROMEVI.Social`), started for the launcher and not by the game
//! ([`social`]): neither host can open anything of the other's.
//!
//! Inside, the servers' pages' host checks every connection itself ([`crate::guard`]): only
//! addresses on the internet, and none at all while no page lists an allowed site.
//!
//! Under Wine or Proton none of the above is enforced: Wine runs every program as the Linux user
//! with all of its rights, and has no AppContainer, token or job limits to speak of. There the
//! host runs as a plain process; what the engine itself refuses ([`crate::web`]: other sites,
//! files, devices, popups, the clipboard) and the connection guard (nothing on the player's PC
//! or network) are what holds. [`Host::isolation`] says which.
use std::os::windows::io::{FromRawHandle, OwnedHandle, RawHandle};
use windows::Win32::{
    Foundation::HANDLE,
    System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
};
use windows::core::{PCWSTR, s, w};

mod access;
mod job;
mod pipes;
pub mod social;
mod start;
pub mod starter;
pub mod steps;
mod token;

pub use job::*;
use pipes::*;
pub use start::*;
pub use token::*;

/// An AppContainer: its name, and what Windows shows of it.
pub(crate) struct Container {
    pub(crate) name: &'static str,
    title: PCWSTR,
    description: PCWSTR,
}

/// The AppContainer every copy of ROME VI on the PC runs pages in.
pub(crate) const PAGES: Container = Container {
    name: "ROMEVI.Pages",
    title: w!("ROME VI pages"),
    description: w!("The pages (NUI) of ROME VI servers' resources"),
};

/// The AppContainer the player's own overlay runs in.
pub(crate) const SOCIAL: Container = Container {
    name: "ROMEVI.Social",
    title: w!("ROME VI"),
    description: w!("The player's own overlay over the game"),
};

fn handle(owned: &OwnedHandle) -> HANDLE {
    use std::os::windows::io::AsRawHandle;
    HANDLE(owned.as_raw_handle())
}

fn owned(raw: HANDLE) -> OwnedHandle {
    // SAFETY: `raw` is a handle this process just opened and gives up here.
    unsafe { OwnedHandle::from_raw_handle(raw.0 as RawHandle) }
}

fn error(what: &str, error: impl std::fmt::Display) -> String {
    format!("{what}: {error}")
}

/// Wine (and Proton, which is Wine) says so in its ntdll.
pub fn under_wine() -> bool {
    // SAFETY: looks a name up in a module every process has.
    unsafe {
        GetModuleHandleW(w!("ntdll.dll"))
            .is_ok_and(|ntdll| GetProcAddress(ntdll, s!("wine_get_version")).is_some())
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
