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

use std::collections::HashSet;
use std::num::NonZeroU16;

use serde::{Deserialize, Serialize};

use crate::Look;

/// The name a server with a character switcher adds to the features' systems.
pub const ANNOUNCED: &str = "character_switcher";
/// The most entries a game keeps of what it is sent, so that a broken or hostile server cannot fill
/// its memory. It is no limit on what a server offers its players: nobody has thousands of characters.
pub const MAX_ENTRIES: usize = 4096;
/// The same for the pictures it keeps, each a texture of the game's for as long as it runs.
pub const MAX_PICTURES: usize = 512;
/// The bytes of entries one packet carries: more go in further packets ([`parts`]).
const PART_BYTES: usize = crate::packet::MAX_PACKET / 2;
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

/// What the switcher shows beside its tiles, and how many tiles: without a word of a script's, nothing
/// but what the game's own draws, and every character there is room for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    /// The highlighted character's name.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub name: bool,
    /// The line under it, or why it is locked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub line: bool,
    /// Which one of how many it is (`2/5`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub counter: bool,
    /// The most tiles at once; none: as many as there is room for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slots: Option<NonZeroU16>,
}

/// `entries` in parts a packet each can carry. There is always one, also of none.
pub fn parts(entries: Vec<Entry>) -> Vec<Vec<Entry>> {
    let mut parts = vec![Vec::new()];
    let mut bytes = 0;
    for entry in entries {
        let size = serde_json::to_vec(&entry).map_or(0, |text| text.len());
        if bytes > 0 && bytes + size > PART_BYTES {
            parts.push(Vec::new());
            bytes = 0;
        }
        bytes += size;
        if let Some(part) = parts.last_mut() {
            part.push(entry);
        }
    }
    parts
}

/// The entries a game takes of what it was sent: at most [`MAX_ENTRIES`], each key once, their
/// words cleaned, a look that is none left out.
pub fn checked(entries: Vec<Entry>) -> Vec<Entry> {
    let mut kept: Vec<Entry> = Vec::new();
    let mut keys = HashSet::new();
    for mut entry in entries {
        if kept.len() >= MAX_ENTRIES || !keys.insert(entry.key) {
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
        let mut sent: Vec<Entry> = (1..=MAX_ENTRIES as u32 + 20).map(entry).collect();
        sent.insert(1, entry(1));
        let kept = checked(sent);
        let keys: Vec<u32> = kept.iter().map(|entry| entry.key).collect();
        assert_eq!(keys, (1..=MAX_ENTRIES as u32).collect::<Vec<_>>());
    }

    #[test]
    fn many_entries_go_in_parts_a_packet_can_carry_and_none_is_lost() {
        assert_eq!(parts(Vec::new()), [Vec::new()]);
        let mut large = entry(1);
        large.look = Some(Look::new(7, vec![u32::MAX; 40]));
        let all: Vec<Entry> = (1..=2000)
            .map(|key| Entry {
                key,
                ..large.clone()
            })
            .collect();
        let sent = parts(all.clone());
        assert!(sent.len() > 1);
        for part in &sent {
            let bytes = serde_json::to_vec(part).unwrap().len();
            assert!(bytes < crate::packet::MAX_PACKET, "{bytes}");
        }
        assert_eq!(sent.concat(), all);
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
