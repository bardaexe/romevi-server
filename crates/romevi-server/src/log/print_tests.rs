// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What reaches a terminal, the kept lines and an answer heard elsewhere, for ordinary lines and
//! for what resources print.
use super::*;

/// A colour and a code that clears the screen.
const COLOURED_AND_CLEARING: &str = "\x1b[31mred\x1b[0m then \x1b[2J";

#[test]
fn an_ordinary_line_writes_out_every_escape_with_colours_on_or_off() {
    let said = ordinary(COLOURED_AND_CLEARING);
    let written = "\\x1b[31mred\\x1b[0m then \\x1b[2J";
    assert_eq!((&*said.kept, &*said.shown), (written, written));
    for color in [false, true] {
        let line = format_line(Level::Info, "admin", &said.shown, color, "14:02:11");
        assert!(
            line.contains(written) && !line.contains("\x1b[2J"),
            "{line:?}"
        );
    }
}

#[test]
fn a_print_keeps_its_colours_only_in_a_terminal_that_shows_them() {
    let coloured = printed(COLOURED_AND_CLEARING, true);
    assert_eq!(coloured.shown, "\x1b[31mred\x1b[0m then \\x1b[2J\x1b[0m");
    assert_eq!(coloured.kept, "red then \\x1b[2J");
    let plain = printed(COLOURED_AND_CLEARING, false);
    assert_eq!(
        (&*plain.kept, &*plain.shown),
        ("red then \\x1b[2J", "red then \\x1b[2J")
    );
}

#[test]
fn a_coloured_print_is_heard_and_kept_without_an_escape() {
    let marker = "print-tests-marker";
    let mut follower = follow(None);
    let ((), heard) = heard::listen(Level::Info, || {
        print(marker, COLOURED_AND_CLEARING);
    });
    let said = format!("{marker} · red then \\x1b[2J");
    assert_eq!(heard.lines, std::slice::from_ref(&said));
    // Tests that start servers silence the console, and a silenced console keeps nothing; it
    // never speaks again once silenced, so a console that speaks now spoke during the print.
    if !QUIET.load(Ordering::Relaxed) {
        let batch = follower.next(Duration::ZERO);
        let kept = batch
            .entries
            .iter()
            .find(|line| line.message.starts_with(marker));
        assert_eq!(kept.map(|line| line.message.clone()), Some(said));
    }
}
