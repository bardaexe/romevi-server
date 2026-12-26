// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A game started to join a server, and ROME VI cannot get into it: it closes again and the player is told
//! why. It never goes on into the story, which nobody asked for.

use std::ffi::c_void;
use std::ptr::null_mut;
use std::time::Duration;

use crate::words::{self, Words};
use crate::{hold, log};

/// The launcher's name for the server a game is started for. A start of the story has none.
const SERVER_VARIABLE: &str = "ROMEVI_SERVER";
/// How long the message stands before the game closes by itself: less than the title takes to its first
/// screen, so the story does not come up behind it.
const STANDS: Duration = Duration::from_secs(20);
/// What the closed game's process answers.
const NOT_JOINED: u32 = 1;
/// MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST.
const OVER_THE_GAME: u32 = 0x30 | 0x1_0000 | 0x4_0000;

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(owner: *mut c_void, text: *const u16, title: *const u16, how: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn TerminateProcess(process: *mut c_void, code: u32) -> i32;
}

/// Whether this game was started to join a server.
pub fn asked() -> bool {
    is_a_server(std::env::var(SERVER_VARIABLE).ok().as_deref())
}

fn is_a_server(named: Option<&str>) -> bool {
    named.is_some_and(|server| !server.trim().is_empty())
}

/// Tell the player, and close the game once they have read it, or after [`STANDS`]. `files`: ROME VI's
/// own files are what is wrong.
pub fn close_instead(files: bool) {
    log::line("this game was started to join a server and ROME VI is not in it: it closes");
    let (read, waits) = std::sync::mpsc::channel();
    let told = std::thread::Builder::new()
        .name("romevi-not-joined".into())
        .spawn(move || {
            tell(&words::not_joined(files));
            let _ = read.send(());
        });
    if told.is_ok() {
        let _ = waits.recv_timeout(STANDS);
    }
    // SAFETY: this process, which has begun nothing yet that it would have to save.
    unsafe { TerminateProcess(GetCurrentProcess(), NOT_JOINED) };
    hold::release();
}

fn tell(words: &Words) {
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, line) = (wide(&words.title), wide(&words.line));
    // SAFETY: two NUL-terminated texts that live through the call; no owner.
    unsafe { MessageBoxW(null_mut(), line.as_ptr(), title.as_ptr(), OVER_THE_GAME) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_named_server_is_a_join() {
        assert!(is_a_server(Some("203.0.113.5:30120")));
        for story in [None, Some(""), Some(" ")] {
            assert!(!is_a_server(story));
        }
    }
}
