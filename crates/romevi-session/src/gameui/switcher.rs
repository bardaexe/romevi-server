// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The character switcher (`CharacterSwitcher`): the characters resources offer a player, which
//! the player's game shows on the key of the story's own switch.
//!
//! No older game or server hears of it, so the protocol's number stays: a server that has it
//! names [`ANNOUNCED`] among the features' systems, which older games keep and never read; only a
//! game that finds it there answers `ui.switcher.support`, and only a game that answered is sent
//! any of the packets below.
//!
//! The game shows and reports ("entry `key` was chosen"); the server checks the key against what
//! it sent, and choosing changes nothing by itself.

use serde::{Deserialize, Serialize};

use crate::Look;

/// The name a server with a character switcher adds to the features' systems.
pub const ANNOUNCED: &str = "character_switcher";
/// The most characters one player is offered, every resource's together.
pub const MAX_ENTRIES: usize = 8;
/// Bytes of a character's id, which only its resource reads.
pub const MAX_ID: usize = 64;
/// Bytes of a character's name, of the line under it, and of why it cannot be chosen.
pub const MAX_NAME: usize = 40;
pub const MAX_LINE: usize = 60;

/// One character as the game shows it: `key` is the server's number for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub key: u32,
    pub name: String,
    /// The line under the name; empty: none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    /// The look its portrait is made of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    /// A picture the server sent (`ui.switcher.picture`), by its name: shown instead of a portrait.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// Why it cannot be chosen now, shown in place of the line; none: it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<String>,
    /// The character the player is now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub current: bool,
}

impl Entry {
    /// Whether the player may choose it: not locked, and not who they are already.
    pub fn open(&self) -> bool {
        self.locked.is_none() && !self.current
    }
}

/// The entries a game takes of what it was sent: at most [`MAX_ENTRIES`], each key once, their
/// words cleaned, a look that is none left out.
pub fn checked(entries: Vec<Entry>) -> Vec<Entry> {
    let mut kept: Vec<Entry> = Vec::new();
    for mut entry in entries {
        if kept.len() >= MAX_ENTRIES || kept.iter().any(|other| other.key == entry.key) {
            continue;
        }
        entry.name = super::clean(&entry.name, MAX_NAME);
        entry.line = super::clean(&entry.line, MAX_LINE);
        entry.locked = entry.locked.map(|why| super::clean(&why, MAX_LINE));
        entry.look = entry.look.filter(|look| look.check().is_ok());
        kept.push(entry);
    }
    kept
}

/// Why the switcher is no longer on the player's screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Left {
    /// The player chose a character.
    Chosen,
    /// The player closed it.
    Player,
    /// The game took it down: the player died, or another of the game's screens came up.
    Game,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: u32) -> Entry {
        Entry {
            key,
            name: format!("Character {key}"),
            line: String::new(),
            look: None,
            picture: None,
            locked: None,
            current: false,
        }
    }

    #[test]
    fn a_game_takes_so_many_entries_each_once() {
        let mut sent: Vec<Entry> = (1..=20).map(entry).collect();
        sent.insert(1, entry(1));
        let kept = checked(sent);
        let keys: Vec<u32> = kept.iter().map(|entry| entry.key).collect();
        assert_eq!(keys, (1..=MAX_ENTRIES as u32).collect::<Vec<_>>());
    }

    #[test]
    fn words_are_cleaned_and_a_look_that_is_none_is_left_out() {
        let mut odd = entry(1);
        odd.name = "Ma\u{0}ya".to_owned() + &"a".repeat(MAX_NAME);
        odd.look = Some(Look::default());
        let kept = checked(vec![odd]);
        assert_eq!(kept[0].name.len(), MAX_NAME);
        assert!(kept[0].name.starts_with("Maya"));
        assert_eq!(kept[0].look, None);
    }

    #[test]
    fn neither_a_locked_nor_the_current_character_is_open() {
        let mut locked = entry(1);
        assert!(locked.open());
        locked.locked = Some(String::new());
        assert!(!locked.open());
        let mut current = entry(2);
        current.current = true;
        assert!(!current.open());
    }

    #[test]
    fn a_plain_entry_travels_short() {
        let text = serde_json::to_string(&entry(3)).unwrap();
        assert_eq!(text, r#"{"key":3,"name":"Character 3"}"#);
    }
}
