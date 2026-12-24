// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Starting the social host ([`crate::social`]) for the launcher.
//!
//! The launcher runs `romevi-nui-start.exe` ([`super::starter`]) with its standard input and output as pipes:
//! a small process that holds nothing back of what the player's user may do, makes the overlay's
//! two links, starts the locked host with them and with those same two pipe ends, says the links'
//! names in one line, and then only waits. So the launcher needs no sandbox of its own to start
//! one, on Windows and under Proton alike. The host lives in that process's job: it ends with it.

use std::{
    os::windows::io::{AsRawHandle, OwnedHandle},
    path::Path,
    time::Duration,
};
use windows::Win32::{
    Foundation::{
        DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
        WAIT_OBJECT_0,
    },
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND},
    System::{
        Console::{GetStdHandle, STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
            PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
        },
        Threading::{GetCurrentProcess, GetExitCodeProcess, INFINITE, WaitForSingleObject},
    },
};
use windows::core::PCWSTR;

use super::access::UserOnly;
use super::*;
use crate::shm::Shared;
use crate::social::{INPUT_PREFIX, NAME_DIGITS, PICTURE_PREFIX, frame, ipc::Starting};

/// The room in the input pipe, in bytes: many polls of mouse and keys.
const INPUT_BUFFER: u32 = 64 * 1024;
/// One game writes to the input pipe at a time.
const ONE_GAME: u32 = 1;

/// The social host, locked down and not running yet ([`Social::resume`]). It ends with this.
pub struct Social {
    locked: Locked,
    /// The links the game opens by name; the host has handles of its own to both.
    links: Links,
}

/// The overlay's two links, made with names only the player's user may open.
pub struct Links {
    pub picture: Shared,
    pub picture_name: String,
    /// The host's end of the input pipe, which it inherits.
    pub input: OwnedHandle,
    pub input_name: String,
}

impl Links {
    pub fn new() -> Result<Self, String> {
        let (access, random) = (UserOnly::new()?, random_name()?);
        let picture_name = format!("{PICTURE_PREFIX}{random}");
        let input_name = format!("{INPUT_PREFIX}{random}");
        let picture = Shared::create_named(
            frame::MAX_WIDTH,
            frame::MAX_HEIGHT,
            &picture_name,
            &access.attributes(false),
        )
        .map_err(|e| error("the overlay's picture", e))?;
        let input = input_pipe(&input_name, &access)?;
        Ok(Self {
            picture,
            picture_name,
            input,
            input_name,
        })
    }
}

fn random_name() -> Result<String, String> {
    let mut random = [0u8; NAME_DIGITS / 2];
    getrandom::fill(&mut random).map_err(|e| error("a random name", e))?;
    Ok(hex::encode(random))
}

/// The host's end of the input pipe `name`: the game writes, the host reads.
fn input_pipe(name: &str, access: &UserOnly) -> Result<OwnedHandle, String> {
    let name = wide(name);
    // SAFETY: a valid name and attributes that live through the call; the handle is owned below.
    let pipe = unsafe {
        CreateNamedPipeW(
            PCWSTR(name.as_ptr()),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            ONE_GAME,
            0,
            INPUT_BUFFER,
            0,
            Some(&access.attributes(true)),
        )
    };
    if pipe == INVALID_HANDLE_VALUE {
        return Err(error(
            "the overlay's input pipe",
            std::io::Error::last_os_error(),
        ));
    }
    Ok(owned(pipe))
}

/// This process's standard handle `which`, as one the host inherits.
fn inherited(which: STD_HANDLE) -> Result<OwnedHandle, String> {
    let mut copy = HANDLE::default();
    // SAFETY: duplicates a standard handle of this process into this process, owned below.
    unsafe {
        let standard = GetStdHandle(which).map_err(|e| error("the launcher's pipe", e))?;
        DuplicateHandle(
            GetCurrentProcess(),
            standard,
            GetCurrentProcess(),
            &mut copy,
            0,
            true,
            DUPLICATE_SAME_ACCESS,
        )
    }
    .map_err(|e| error("the launcher's pipe", e))?;
    Ok(owned(copy))
}

/// This process, which only starts the host, runs above normal priority as the host does
/// ([`Priority`]): beside a game that fills every core it would take seconds to get to it.
pub fn raise_this_process() {
    use windows::Win32::System::Threading::{ABOVE_NORMAL_PRIORITY_CLASS, SetPriorityClass};
    // SAFETY: this process's own pseudo-handle. Without it the start is only slower.
    let _ = unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) };
}

/// Start `program` (romevi-nui.exe) as the social host, talking to whoever holds this process's
/// standard input and output. It waits for [`Social::resume`], so that the links' names
/// ([`Social::started`]) are said before its own first word.
///
/// `begun` ([`super::steps::begun`]) is what the host's log of its start counts from.
pub fn start(program: &Path, options: &Options, begun: &str) -> Result<Social, String> {
    let links = Links::new()?;
    let (host_input, host_output) = (inherited(STD_INPUT_HANDLE)?, inherited(STD_OUTPUT_HANDLE)?);
    let picture = frame_handle(&links.picture)?;
    let arguments = format!(
        "--social {} --frame {} --input {} {begun}",
        control_arguments(&host_input, &host_output),
        number(&picture),
        number(&links.input)
    );
    let handles = vec![
        handle(&host_input),
        handle(&host_output),
        handle(&picture),
        handle(&links.input),
    ];
    let locked = start_locked(program, &SOCIAL, &arguments, handles, options)?;
    Ok(Social { locked, links })
}

impl Social {
    /// The line that tells the launcher of it.
    pub fn started(&self) -> Starting {
        Starting::Started {
            picture: self.links.picture_name.clone(),
            input: self.links.input_name.clone(),
            isolation: match self.locked.isolation {
                Isolation::Container => "container",
                Isolation::Wine => "wine",
            }
            .to_owned(),
        }
    }

    pub fn resume(&self) {
        self.locked.resume();
    }

    /// Wait for it to end (for ever without `timeout`): its exit code if it did.
    pub fn wait(&self, timeout: Option<Duration>) -> Option<u32> {
        let milliseconds = timeout.map_or(INFINITE, |time| {
            u32::try_from(time.as_millis()).unwrap_or(INFINITE - 1)
        });
        let process = handle(&self.locked.process);
        let mut code = 0u32;
        // SAFETY: the process handle is ours.
        unsafe {
            if WaitForSingleObject(process, milliseconds) != WAIT_OBJECT_0 {
                return None;
            }
            GetExitCodeProcess(process, &mut code).ok()?;
        }
        Some(code)
    }
}

/// Wait for a game to open the input pipe `pipe` (the host's end); one that opened it before the
/// host looked counts. `false` when the pipe is broken for good.
pub fn await_game(pipe: &impl AsRawHandle) -> bool {
    // SAFETY: the caller's live pipe handle; a synchronous call.
    match unsafe { ConnectNamedPipe(HANDLE(pipe.as_raw_handle()), None) } {
        Ok(()) => true,
        Err(error) => error.code() == ERROR_PIPE_CONNECTED.to_hresult(),
    }
}

/// The game that had the input pipe is gone: another may open it.
pub fn let_go_of_game(pipe: &impl AsRawHandle) {
    // SAFETY: the caller's live pipe handle.
    let _ = unsafe { DisconnectNamedPipe(HANDLE(pipe.as_raw_handle())) };
}
