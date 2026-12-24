// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `romevi-nui-start.exe [--width <w>] [--height <h>] [--strict-handles 0]`: starts the overlay's host for
//! the launcher (`romevi_nui::launch::starter`).
// No console window of its own beside the game.
#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() {
    use romevi_nui::launch::starter;
    let mut args = std::env::args().skip(1).peekable();
    // What the launcher says to the host's own program.
    let _ = args.next_if(|name| name == "--social-start");
    starter::start(&starter::values(args));
}

/// The game, and so the overlay, is a Windows program.
#[cfg(not(windows))]
fn main() {}
