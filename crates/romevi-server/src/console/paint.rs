// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How the console's answers look: they print straight away, whatever the verbosity.
use crate::log;

pub(super) const GREEN: &str = "\x1b[38;5;78m";
pub(super) const RED: &str = "\x1b[38;5;203m";
pub(super) const YELLOW: &str = "\x1b[38;5;221m";
pub(super) const DIM: &str = "\x1b[38;5;244m";
pub(super) const BOLD: &str = "\x1b[1m";
pub(super) const RESET: &str = "\x1b[0m";

pub(super) fn paint(color: &str, text: &str) -> String {
    if log::color() {
        format!("{color}{text}{RESET}")
    } else {
        text.to_owned()
    }
}

pub(super) fn say(text: &str) {
    println!("{text}");
}

pub(super) fn fail(text: &str) {
    say(&paint(RED, &format!("✗ {text}")));
}

pub(super) fn done(text: &str) {
    say(&paint(GREEN, &format!("✓ {text}")));
}

pub(super) fn heading(text: &str) {
    say(&paint(BOLD, text));
}
