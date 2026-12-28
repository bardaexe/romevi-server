// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own UI for server resources (`Interaction`, `Menu`, `Dialog`, `player:Notify`, the
//! pause menu's entries and pages in [`pause`], and the character switcher in [`switcher`]):
//! what the server sends a game to show and what the game reports back (the `ui.*` packets of
//! [`crate::packet`]), with the limits both sides hold to.
//!
//! The game only shows and reports; the server decides. A report names what the server sent
//! (an interaction's id, a menu opening's serial and a row of it, a dialog's id and a choice) and
//! never a price, an item or an amount: the server checks it against what it sent before a
//! resource hears it.

pub mod pause;
pub mod switcher;

use serde::{Deserialize, Serialize};

/// Bytes of an interaction's words, a menu's title, a dialog's title or choice.
pub const MAX_LABEL: usize = 60;
/// Bytes of a menu row's words and second line.
pub const MAX_ROW: usize = 120;
/// Bytes of a dialog's text or an objective.
pub const MAX_TEXT: usize = 200;
/// Bytes of a notice's text: 200 letters of any language, each line break as the game's mark.
pub const MAX_NOTICE_TEXT: usize = 1000;
/// Bytes of a menu's currency sign.
pub const MAX_CURRENCY: usize = 8;
/// The most rows one menu has.
pub const MAX_ROWS: usize = 256;
/// The most categories one menu has.
pub const MAX_CATEGORIES: usize = 32;
/// The most choices of a dialog.
pub const MAX_CHOICES: usize = 5;
/// The most interactions one `ui.interactions` sets.
pub const MAX_SENT_INTERACTIONS: usize = 64;
/// The most options one packet carries: more go in further packets.
pub const MAX_SENT_OPTIONS: usize = 256;
/// The most interactions on models a game has, beside those.
pub const MAX_SENT_MODELS: usize = 64;
/// The longest hold, in milliseconds (an interaction's `hold` is 0 or [`MIN_HOLD`] to this).
pub const MAX_HOLD: u32 = 10_000;
/// The shortest hold.
pub const MIN_HOLD: u32 = 200;
/// The reach of an interaction, in metres.
pub const MIN_RADIUS: f32 = 0.5;
pub const MAX_RADIUS: f32 = 10.0;
/// How long a notice is asked to stay, in milliseconds.
pub const MIN_NOTICE_MS: u32 = 1_000;
pub const MAX_NOTICE_MS: u32 = 30_000;

/// The notice kinds, as `player:Notify` names them.
pub const NOTICE_KINDS: [&str; 5] = ["toast", "tip", "card", "big", "banner"];

/// Text the game can show: no control characters (NUL included), at most `most` bytes, cut at
/// a character.
pub fn clean(text: &str, most: usize) -> String {
    let mut clean: String = text.chars().filter(|c| !c.is_control()).collect();
    if clean.len() > most {
        let mut end = most;
        while !clean.is_char_boundary(end) {
            end -= 1;
        }
        clean.truncate(end);
    }
    clean
}

/// A notice's text as the game can show it: [`clean`], with its line breaks as the game's own mark.
pub fn notice_text(text: &str) -> String {
    let marked = text.replace("\r\n", "\n").replace('\n', "~n~");
    clean(&marked, MAX_NOTICE_TEXT)
}

/// What an interaction is on: a place, a shared entity (a vehicle, ped or object, by its id), a
/// player (by the server's id) or every object of a model the game has near its player (protocol
/// 40), with an offset in the frame of the entity, player or object: right, front, up.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Position([f32; 3]),
    Entity { id: u32, offset: [f32; 3] },
    Player { id: u64, offset: [f32; 3] },
    Model { model: u64, offset: [f32; 3] },
}

/// An interaction as a game is given it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interaction {
    pub id: u32,
    pub target: Target,
    pub label: String,
    /// 0 for a press, else how long it is held, in ms.
    #[serde(default)]
    pub hold: u32,
    pub radius: f32,
    /// Shown only to a player turned to it (the game's own rule); false: shown anyway.
    #[serde(default = "yes")]
    pub facing: bool,
    /// Hidden from a player in a vehicle.
    #[serde(default = "yes")]
    pub on_foot: bool,
}

fn yes() -> bool {
    true
}

/// One option of an interaction, as a game that shows them itself is given it. Fields a game does
/// not know are ignored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    /// Its number in its interaction: what a use of it names.
    pub key: u32,
    pub label: String,
    /// What a greyed one says after its label, or empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// As [`Interaction::hold`].
    #[serde(default)]
    pub hold: u32,
    pub radius: f32,
    /// Hidden from a player in a vehicle.
    #[serde(default = "yes")]
    pub on_foot: bool,
    /// Shown, but cannot be used now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub greyed: bool,
}

/// The options of one interaction a game is sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offers {
    /// The [`Interaction::id`] they are of.
    pub of: u32,
    /// The words of the interaction as a whole, shown where the game shows a name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub options: Vec<Offer>,
}

/// A menu row as a game is given it: the item's words, second line, price text, category and
/// whether it is greyed. Never the item's id or data.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The price as the menu shows it (the currency sign and the number), or empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub price: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
}

/// A menu as a game is given it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Menu {
    /// This opening: what the game's reports name.
    pub serial: u32,
    pub title: String,
    pub rows: Vec<Row>,
    /// The row highlighted first (from 0).
    #[serde(default)]
    pub highlight: u32,
    /// Where it hangs in the world, or mid-screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f32; 3]>,
}

/// Why a game closed a menu by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Closed {
    /// The player pressed back on its first list.
    Back,
    /// The game's own menu, map or pause menu took over.
    Busy,
}

impl Closed {
    pub fn word(self) -> &'static str {
        match self {
            Closed::Back => "back",
            Closed::Busy => "busy",
        }
    }
}

/// What a game can show of the game's own UI, from its checks of the title's functions: sent
/// once a session. Where it says no, the server answers a resource `false, 'unsupported'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Support {
    pub interactions: bool,
    pub menu: bool,
    pub notices: bool,
    pub objective: bool,
    /// The pause menu ([`pause::Support`]).
    #[serde(default)]
    pub pause: pause::Support,
}

impl Support {
    /// What a game that did not say is taken to have: everything but the pause menu, which a game
    /// has to say it can do.
    pub const ALL: Support = Support {
        interactions: true,
        menu: true,
        notices: true,
        objective: true,
        pause: pause::Support {
            pages: false,
            entries: false,
            game_entries: false,
            open: false,
        },
    };

    /// Whether it has everything a game that did not say is taken to have.
    pub fn complete(self) -> bool {
        Support {
            pause: Self::ALL.pause,
            ..self
        } == Self::ALL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_drops_control_characters_and_cuts_at_a_character() {
        assert_eq!(clean("Buy\0 a\ncoffee", MAX_LABEL), "Buy acoffee");
        let long = "ä".repeat(100);
        let cut = clean(&long, MAX_LABEL);
        assert!(cut.len() <= MAX_LABEL);
        assert_eq!(cut.len() % 2, 0);
        assert_eq!(clean("plain", 3), "pla");
    }

    #[test]
    fn a_notice_keeps_its_line_breaks_and_200_letters_of_any_language() {
        assert_eq!(notice_text("One\r\nTwo\nThree\0"), "One~n~Two~n~Three");
        let long = "語".repeat(200);
        assert_eq!(notice_text(&long), long);
        assert!(notice_text(&"語".repeat(2000)).len() <= MAX_NOTICE_TEXT);
    }

    #[test]
    fn a_target_reads_as_written() {
        let target: Target =
            serde_json::from_str(r#"{"entity":{"id":1048577,"offset":[0,0,1]}}"#).unwrap();
        assert_eq!(
            target,
            Target::Entity {
                id: 1_048_577,
                offset: [0.0, 0.0, 1.0]
            }
        );
        let place: Target = serde_json::from_str(r#"{"position":[1,2,3]}"#).unwrap();
        assert_eq!(place, Target::Position([1.0, 2.0, 3.0]));
    }

    #[test]
    fn the_pause_menu_does_not_count_for_a_complete_game() {
        assert!(Support::ALL.complete());
        let with_pages = Support {
            pause: pause::Support {
                pages: true,
                ..pause::Support::default()
            },
            ..Support::ALL
        };
        assert!(with_pages.complete());
        assert!(
            !Support {
                menu: false,
                ..with_pages
            }
            .complete()
        );
    }

    #[test]
    fn a_row_leaves_out_what_it_does_not_have() {
        let row = Row {
            label: "Espresso".into(),
            ..Row::default()
        };
        assert_eq!(
            serde_json::to_string(&row).unwrap(),
            r#"{"label":"Espresso"}"#
        );
    }
}
