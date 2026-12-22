// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The probe's active steps: a tab of ours in Settings (`tab`), that tab alone every other
//! opening (`only`), and Settings opened from play (`open`).

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use super::super::code::FROM_PAUSE_MENU;
use super::super::rows::{Fill, Words};
use super::super::texts::{MOST_WORDS, Texts};
use super::super::{apps, open};
use super::hooks;
use super::notes::Note;
use super::setting::Setting;
use crate::image::Image;

/// How long the player stands in play before Settings is opened over it.
const OPEN_AFTER: Duration = Duration::from_secs(10);
/// How long until free hashes are looked for again, and how often in all.
const LOOK_AGAIN: Duration = Duration::from_secs(5);
const LOOKS: u32 = 5;

/// Our texts, by their place: the tab's, the two headings', then each row's label and help.
const TAB_LABEL: usize = 0;
const TAB_HELP: usize = 1;
const BUTTONS_HEADING: usize = 2;
const TEXTS_HEADING: usize = 3;
const FIRST_ROW: usize = 4;
const HEADINGS: [&str; FIRST_ROW] = [
    "Probe",
    "A tab made by the pause menu probe",
    "Buttons",
    "Texts",
];
/// The three buttons, then the lines that show which characters the game draws as they are.
const BUTTONS: usize = 3;
const ROWS: [(&str, &str); 12] = [
    ("First button", "Press it with the pad, Enter and the mouse"),
    ("Second button", "The second one"),
    ("Greyed button", "It cannot be pressed"),
    ("~r~red ~s~after", "Tildes"),
    ("<b>bold</b> <font color='#FF0000'>red</font>", "Tags"),
    ("{x} {0} [y] %s %d", "Braces and percents"),
    ("a_b \\n c / d & e", "Underscore, backslash, ampersand"),
    ("é à ü ñ ç ß ø", "Accents"),
    ("שלום", "Hebrew"),
    ("Привет", "Cyrillic"),
    ("日本語", "Japanese"),
    ("مرحبا", "Arabic"),
];
const TEXT_COUNT: usize = FIRST_ROW + ROWS.len() * 2;

/// The texts of the probe's tab.
pub(super) static TEXTS: Texts<TEXT_COUNT> = Texts::new();

/// How many times Settings was opened.
static OPENINGS: AtomicU32 = AtomicU32::new(0);

/// Our tab's id: its label's hash, which nothing of the game has either. 0 until it is known.
pub(super) fn tab() -> u32 {
    TEXTS.hash(TAB_LABEL)
}

/// Settings is making its tabs: whether the game's own are kept out this time.
pub(super) fn opening(setting: &Setting) -> bool {
    let first_of_two = OPENINGS.fetch_add(1, Ordering::Relaxed).is_multiple_of(2);
    setting.only && TEXTS.ready() && first_of_two
}

/// Our tab's label and help.
pub(super) fn tab_words() -> (u32, u32) {
    (TEXTS.hash(TAB_LABEL), TEXTS.hash(TAB_HELP))
}

/// Fill our tab.
///
/// # Safety
/// As [`Fill::new`].
pub(super) unsafe fn fill(image: &Image, model: u64) {
    // SAFETY: the caller's promise.
    let fill = unsafe { Fill::new(image, model) };
    let sections = [
        (BUTTONS_HEADING, 0..BUTTONS),
        (TEXTS_HEADING, BUTTONS..ROWS.len()),
    ];
    let count = sections.len();
    for (number, (heading, rows)) in sections.into_iter().enumerate() {
        let Some(section) = fill.section(TEXTS.hash(heading), (count - number) as u32) else {
            return;
        };
        for row in rows {
            let words = Words {
                label: TEXTS.hash(FIRST_ROW + row * 2),
                help: TEXTS.hash(FIRST_ROW + row * 2 + 1),
                order: (ROWS.len() - row) as u32,
            };
            let made = if row < BUTTONS {
                fill.button(section, words, row == BUTTONS - 1)
            } else {
                fill.line(section, words)
            };
            hooks::note(Note::OurRow {
                index: row as u64,
                made: made.into(),
            });
        }
    }
}

/// What the steps keep between ticks.
#[derive(Default)]
pub(super) struct Steps {
    looks: u32,
    looked: Option<Instant>,
    /// Since when the player stands in play without a break.
    in_play_since: Option<Instant>,
    opened: bool,
}

impl Steps {
    /// Do what is due.
    ///
    /// # Safety
    /// On the framework's script thread, inside its scope.
    pub unsafe fn tick(
        &mut self,
        image: &Image,
        setting: &Setting,
        in_play: bool,
        now: Instant,
        lines: &mut Vec<String>,
    ) {
        if setting.tab && in_play && self.look_due(now) {
            // SAFETY: the caller's promise.
            let ready = unsafe { ready_texts(image) };
            lines.push(match ready {
                true => format!("our texts have the hashes from {:08X}", tab()),
                false => "no free range of text hashes was found: no tab of ours".into(),
            });
        }
        if setting.open && self.open_due(in_play, now) {
            // SAFETY: the caller's promise.
            let asked =
                unsafe { open::screen(image, apps::SETTINGS, apps::PAUSE_MENU, FROM_PAUSE_MENU) };
            lines.push(format!("opening Settings from play: asked {asked}"));
        }
    }

    /// Whether to look for free hashes now.
    fn look_due(&mut self, now: Instant) -> bool {
        let due = !TEXTS.ready()
            && self.looks < LOOKS
            && self.looked.is_none_or(|looked| now - looked >= LOOK_AGAIN);
        if due {
            self.looks += 1;
            self.looked = Some(now);
        }
        due
    }

    /// Whether to open Settings now: once, after the player was in play for a while.
    fn open_due(&mut self, in_play: bool, now: Instant) -> bool {
        if !in_play {
            self.in_play_since = None;
            return false;
        }
        let since = *self.in_play_since.get_or_insert(now);
        let due = !self.opened && now - since >= OPEN_AFTER;
        self.opened |= due;
        due
    }
}

/// Write our words and find hashes for them.
///
/// # Safety
/// On the framework's script thread, inside its scope.
unsafe fn ready_texts(image: &Image) -> bool {
    let words = |text: &str| crate::ui::words(text, MOST_WORDS);
    let Some(find) = hooks::find_text() else {
        return false;
    };
    // SAFETY: the caller's promise; `find` goes on into the game's lookup.
    if !unsafe { TEXTS.find_range(image, find) } {
        return false;
    }
    for (index, text) in HEADINGS.iter().enumerate() {
        TEXTS.set(index, &words(text));
    }
    for (row, (label, help)) in ROWS.iter().enumerate() {
        TEXTS.set(FIRST_ROW + row * 2, &words(label));
        TEXTS.set(FIRST_ROW + row * 2 + 1, &words(help));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_is_opened_once_after_a_while_in_play() {
        let start = Instant::now();
        let mut steps = Steps::default();
        let after = |seconds| start + Duration::from_secs(seconds);
        assert!(!steps.open_due(true, start));
        assert!(!steps.open_due(true, after(9)));
        assert!(!steps.open_due(false, after(10)), "a menu starts it over");
        assert!(!steps.open_due(true, after(11)));
        assert!(!steps.open_due(true, after(20)));
        assert!(steps.open_due(true, after(21)));
        assert!(!steps.open_due(true, after(60)), "once");
    }

    #[test]
    fn free_hashes_are_looked_for_a_few_times() {
        let start = Instant::now();
        let mut steps = Steps::default();
        let looks = (0..100)
            .filter(|&second| steps.look_due(start + Duration::from_secs(second)))
            .count();
        assert_eq!(looks, LOOKS as usize);
    }
}
