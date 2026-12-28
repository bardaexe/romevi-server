// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The apps resources make themselves on the phone's screen: a page of the resource
//! ([`Content::Page`]), or a list the server fills view by view ([`Content::List`], [`View`]),
//! and the name and picture of the phone's owner ([`Owner`]).
//!
//! No older game or server hears of it, so the protocol's number stays: a server that has it
//! names [`ANNOUNCED`] among the features' systems, which older games keep and never read; only a
//! game that finds it there answers `phone.apps.support`, and only a game that answered is sent
//! any of the packets below. The tiles are the setup's for every game ([`super::Setup`]); an older
//! game is given a borrowed screen with them.
//!
//! The game shows and reports ("in view `serial` of app `app`, row `key`"); the server checks
//! that against the view it sent, and decides what it means.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The name a server with these apps adds to the features' systems.
pub const ANNOUNCED: &str = "phone_apps";
/// The most rows of one view: a longer list goes a part at a time.
pub const MAX_VIEW_ROWS: usize = 40;
/// The most tabs of a list app.
pub const MAX_TABS: usize = 5;
/// Bytes of a row's note, of a button's and a tab's words, and of the hint in an input.
pub const MAX_NOTE: usize = 32;
/// Bytes of a row's second text, of a message and of an article.
pub const MAX_LONG_TEXT: usize = 1000;
/// Bytes of a text the player writes.
pub const MAX_WRITTEN: usize = 500;
/// Bytes of the name of the phone's owner.
pub const MAX_OWNER: usize = 40;
/// Bytes of a file's path in a resource.
pub const MAX_PATH: usize = 256;
/// Bytes of a message to an app's page, as JSON.
pub const MAX_PAGE_MESSAGE: usize = 64 * 1024;

fn is_false(on: &bool) -> bool {
    !*on
}

/// What an app shows once it is opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Content {
    /// The views the server sends (`phone.view`), in the phone's own look.
    List,
    /// A page of a resource (one of its `dui_pages`).
    Page {
        resource: String,
        page: String,
        /// The page lies on its side: twice as wide as high.
        #[serde(default, skip_serializing_if = "is_false")]
        sideways: bool,
        /// Opened, it is given the keyboard at once, and the mouse.
        #[serde(default, skip_serializing_if = "is_false")]
        keyboard: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        cursor: bool,
    },
}

/// One app that shows something of its own, by its id in the setup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shown {
    pub app: u32,
    pub content: Content,
}

/// A picture of a row.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RowPicture {
    /// One the game was sent (`phonePicture`), by its name.
    Named(String),
    /// A PNG, JPEG or WebP among the page files of a resource.
    File { resource: String, path: String },
}

/// What a row is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RowKind {
    /// One the player chooses.
    #[default]
    Choice,
    /// Words to read, whole.
    Text,
    /// A message of the player's own, and one of the other side's.
    Mine,
    Theirs,
}

fn is_choice(kind: &RowKind) -> bool {
    *kind == RowKind::Choice
}

/// One row of a view.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    /// The server's number for it, of its view.
    pub key: u32,
    #[serde(default, skip_serializing_if = "is_choice")]
    pub kind: RowKind,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// A few words at its right edge: a time, a price.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<RowPicture>,
    /// The words of a button of its own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub button: String,
    /// The dot of something new.
    #[serde(default, skip_serializing_if = "is_false")]
    pub dot: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub disabled: bool,
}

/// A line the player writes in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub hint: String,
    pub button: String,
}

/// What a list app shows now: `phone.view`, sent whole when it changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub app: u32,
    /// Another number each time the player goes elsewhere in the app; the same while only what
    /// is shown changes.
    pub serial: u32,
    pub title: String,
    /// Back goes to the view before (else to the home screen).
    #[serde(default, skip_serializing_if = "is_false")]
    pub back: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<String>,
    /// The tab that is open, from 0.
    #[serde(default)]
    pub tab: u32,
    pub rows: Vec<Row>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Input>,
    /// What stands there without a row.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub empty: String,
}

/// What the player did in a view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Act {
    /// They chose the row with this key, or pressed its button.
    Row(u32),
    Button(u32),
    /// They went to this tab, from 0.
    Tab(u32),
    /// They wrote this and sent it.
    Text(String),
    Back,
}

/// A report of what the player did: `phone.act`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Done {
    pub app: u32,
    pub serial: u32,
    pub act: Act,
}

impl Act {
    /// The act as a server takes it: a written text cleaned and cut, none without words.
    pub fn checked(self) -> Option<Self> {
        let Act::Text(text) = self else {
            return Some(self);
        };
        let text = crate::gameui::clean(&text, MAX_WRITTEN);
        let text = text.trim();
        (!text.is_empty()).then(|| Act::Text(text.to_owned()))
    }
}

/// Whose phone it is, as the phone's own apps say it: `phone.owner`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    pub name: String,
    /// A picture the game was sent, by its name; none: the portrait of the player's look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

/// What the server tells a game's phone apps to do: `phone.app`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tell {
    /// The app opens, as if the player had opened it: at once with the phone in the hand, else
    /// when they take it out.
    Open(u32),
    /// The app closes, if it is the one open.
    Close(u32),
    /// The page of the app is given the keyboard, and with `cursor` the mouse, or gives them back.
    Focus { app: u32, focus: bool, cursor: bool },
    /// A message to the page of the app, if it is open.
    Message { app: u32, data: Value },
}
