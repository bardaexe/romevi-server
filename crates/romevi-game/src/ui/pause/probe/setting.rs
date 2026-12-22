// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the probe's environment variable asks for.

/// The environment variable. The launcher never sets it: the probe is a developer's.
pub const ENV: &str = "ROMEVI_PAUSE_PROBE";

/// The words the variable knows, by their place.
const WORDS: [&str; 5] = ["0", "1", "tab", "only", "open"];
const OFF: usize = 0;
const RECORD: usize = 1;
const TAB: usize = 2;
const ONLY: usize = 3;
const OPEN: usize = 4;

/// What to do. Everything but [`Setting::on`] changes the menu, each by its own word.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Setting {
    /// Record what the game does with its pause menu and its Settings.
    pub on: bool,
    /// `tab`: a tab of ours in Settings.
    pub tab: bool,
    /// `only`: every other opening of Settings has our tab alone.
    pub only: bool,
    /// `open`: Settings is opened once from play.
    pub open: bool,
    /// Words that meant nothing.
    pub ignored: Vec<String>,
}

impl Setting {
    /// Read the variable's value: words separated by commas or spaces. Any step's word turns the
    /// recording on; `only` needs our tab, so it adds it.
    pub fn parse(value: &str) -> Self {
        let mut setting = Self::default();
        for word in value
            .split([',', ' ', ';'])
            .map(str::trim)
            .filter(|word| !word.is_empty())
        {
            match WORDS
                .iter()
                .position(|known| word.eq_ignore_ascii_case(known))
            {
                Some(OFF) => {}
                Some(RECORD) => setting.on = true,
                Some(TAB) => setting.tab = true,
                Some(ONLY) => (setting.tab, setting.only) = (true, true),
                Some(OPEN) => setting.open = true,
                _ => setting.ignored.push(word.to_owned()),
            }
        }
        setting.on |= setting.tab || setting.open;
        setting
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_and_zero_leave_it_off() {
        for value in ["", " , ", "0"] {
            assert_eq!(Setting::parse(value), Setting::default(), "{value:?}");
        }
    }

    #[test]
    fn each_word_asks_for_its_own_step() {
        let recording = Setting::parse("1");
        assert!(recording.on && !recording.tab && !recording.only && !recording.open);
        let tab = Setting::parse("1,tab");
        assert!(tab.on && tab.tab && !tab.only && !tab.open);
        let only = Setting::parse("ONLY");
        assert!(only.on && only.tab && only.only);
        let open = Setting::parse("1 open");
        assert!(open.on && open.open && !open.tab);
    }

    #[test]
    fn other_words_are_told_and_turn_nothing_on() {
        let setting = Setting::parse("yes;hide");
        assert_eq!(setting.ignored, ["yes", "hide"]);
        assert!(!setting.on);
    }
}
