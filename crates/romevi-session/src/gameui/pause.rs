// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Resources' entries and pages in the game's own pause (Esc) menu (`PauseEntry`, `PausePage`,
//! `PauseMenu`): what a game is given to show, and the limits both sides hold to.
//!
//! A game reports only "row `row` of the page of this serial was pressed" or "is now `value`";
//! it never says what a row does. The server checks each against the page it sent.

use serde::{Deserialize, Serialize};

/// The most entries a player's game shows.
pub const MAX_ENTRIES: usize = 4;
/// The most pages of an entry: each is a tab.
pub const MAX_TABS: usize = 6;
/// The most sections of a page.
pub const MAX_SECTIONS: usize = 8;
/// The most rows of a page, its sections' together.
pub const MAX_ROWS: usize = 64;
/// The most choices of a `choice` row.
pub const MAX_CHOICES: usize = 16;
/// Bytes of an entry's label, a page's or a section's title and the "back" row.
pub const MAX_TITLE: usize = 40;
/// Bytes of a choice.
pub const MAX_CHOICE: usize = 40;
/// The highest value of a slider; the lowest is 0.
pub const MAX_SLIDER: u8 = 10;

/// The entries of the game's own first list that a resource may change. Settings, the map and
/// everything that resumes, saves, loads or quits are never among them: a player can always
/// reach those.
pub const GAME_ENTRIES: [&str; 1] = ["store"];
/// Entries of the game's own that no resource may change.
pub const PROTECTED_ENTRIES: [&str; 7] =
    ["resume", "map", "settings", "help", "save", "load", "quit"];

/// Text for the pause menu: [`super::clean`], with the characters a text formatter may read as
/// its own marks (`~`, `<`, `>`, `{`, `}`) made spaces.
pub fn clean(text: &str, most: usize) -> String {
    let plain: String = text
        .chars()
        .map(|character| match character {
            '~' | '<' | '>' | '{' | '}' => ' ',
            other => other,
        })
        .collect();
    super::clean(&plain, most)
}

/// What a row is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RowKind {
    /// A button.
    Action,
    /// A line that cannot be pressed.
    #[default]
    Text,
    /// A switch: 0 off, 1 on.
    Toggle,
    /// A gauge: 0 to [`MAX_SLIDER`].
    Slider,
    /// One of several texts, counted from 1. A press steps to the next.
    Choice,
    /// A button that opens another page in the same tab.
    Page,
}

impl RowKind {
    /// Whether the player presses it: the game reports `ui.pause.selected`.
    pub fn pressed(self) -> bool {
        matches!(self, Self::Action | Self::Choice | Self::Page)
    }

    /// The values the game may report for it with `ui.pause.changed`; none for a row it cannot
    /// set.
    pub fn set_by_the_game(self) -> Option<std::ops::RangeInclusive<u8>> {
        match self {
            Self::Toggle => Some(0..=1),
            Self::Slider => Some(0..=MAX_SLIDER),
            _ => None,
        }
    }
}

/// A row as a game is given it. Never its id or data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub kind: RowKind,
    pub label: String,
    /// The help line shown while the row is highlighted.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    /// Its value for this player ([`RowKind`]); 0 for a row without one.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub value: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

fn is_zero(value: &u8) -> bool {
    *value == 0
}

/// A section: a heading and its rows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub rows: Vec<Row>,
}

/// A page as one player sees it, hidden rows left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub page: u32,
    /// This version of it: what the game's reports name.
    pub serial: u32,
    pub title: String,
    /// The tab's help line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The words of the last row when this page was opened from another one.
    pub back: String,
    pub sections: Vec<Section>,
    /// Show it now in the tab of this page, over what the tab shows (the player pressed a `page`
    /// row there); none: only a new version of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<u32>,
}

/// An entry of a resource's as a game is given it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: u32,
    pub label: String,
    /// Its pages, one tab each, in order.
    pub pages: Vec<u32>,
    /// Shown as tabs of the game's Settings, never as a row of the first list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_settings: bool,
}

/// What resources changed of one of the game's own entries ([`GAME_ENTRIES`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameEntry {
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// What a game can do with its pause menu. Unlike the rest of [`super::Support`], a game that did
/// not say can do nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Support {
    /// Pages, as tabs of the game's Settings screen.
    pub pages: bool,
    /// Entries in the menu's first list.
    pub entries: bool,
    /// Changes to the game's own entries.
    pub game_entries: bool,
    /// Opening a page from a script.
    pub open: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_of_a_formatter_become_spaces() {
        assert_eq!(clean("~r~Red <b>{x}</b>", MAX_TITLE), " r Red  b  x  /b ");
        assert_eq!(clean("Garage\n", MAX_TITLE), "Garage");
        assert!(clean(&"é~".repeat(40), MAX_TITLE).len() <= MAX_TITLE);
    }

    #[test]
    fn a_row_is_pressed_or_set_or_neither() {
        for kind in [RowKind::Action, RowKind::Choice, RowKind::Page] {
            assert!(kind.pressed() && kind.set_by_the_game().is_none());
        }
        assert_eq!(RowKind::Toggle.set_by_the_game(), Some(0..=1));
        assert_eq!(RowKind::Slider.set_by_the_game(), Some(0..=MAX_SLIDER));
        assert!(!RowKind::Text.pressed() && RowKind::Text.set_by_the_game().is_none());
    }

    #[test]
    fn a_row_leaves_out_what_it_does_not_have() {
        let row = Row {
            kind: RowKind::Text,
            label: "Cars owned: 3".into(),
            ..Row::default()
        };
        let text = serde_json::to_string(&row).unwrap();
        assert_eq!(text, r#"{"kind":"text","label":"Cars owned: 3"}"#);
        assert_eq!(serde_json::from_str::<Row>(&text).unwrap(), row);
    }

    #[test]
    fn a_game_that_said_nothing_can_do_nothing() {
        assert_eq!(
            serde_json::from_str::<Support>("{}").unwrap(),
            Support::default()
        );
        assert!(!Support::default().pages);
    }

    #[test]
    fn no_entry_is_both_changeable_and_protected() {
        assert!(
            GAME_ENTRIES
                .iter()
                .all(|name| !PROTECTED_ENTRIES.contains(name))
        );
    }
}
