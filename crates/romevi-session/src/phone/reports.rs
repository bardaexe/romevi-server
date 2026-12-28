// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game reports of its phone: what it can do and what the player did in it.

use serde::{Deserialize, Serialize};

use super::is_stock;
use crate::Error;

/// What a game's phone can do, from its checks of the game's code: sent once a session. Where it
/// says no, the server answers a resource `false, 'unsupported'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Support {
    /// The phone's events are read, its home screen and borrowed screens can change.
    pub apps: bool,
    /// Pictures can be put in the game's picture store.
    pub pictures: bool,
}

impl Support {
    /// Everything: what a game that did not say yet is taken to have.
    pub const ALL: Support = Support {
        apps: true,
        pictures: true,
    };
}

/// An app as a report names it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    /// A stock app, by its word.
    Stock(String),
    /// An app of a resource, by the server's id.
    App(u32),
}

/// What the player did in their phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// They opened the app (for a taken stock app or an app without a screen, nothing opened in
    /// the game).
    Opened,
    /// They chose row `row` (from 0) of its screen, or of its list page; in a borrowed Gallery,
    /// album `row`, or photo `row` of album `album`.
    Selected,
    /// They moved to row `row`.
    Highlighted,
    /// They went back inside it (from its list page, or from an album).
    Back,
    /// They left it: back to the home screen, or the phone was put away.
    Closed,
}

/// A report of what the player did: `phone.event`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub kind: Kind,
    pub app: Target,
    #[serde(default)]
    pub row: u32,
    /// On the app's list page.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub list: bool,
    /// In a borrowed Gallery: the album whose photo it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<u32>,
}

impl Target {
    /// The target, when it is one the server could have sent: a known stock word.
    pub fn checked(self) -> Result<Self, Error> {
        match &self {
            Target::Stock(word) if !is_stock(word) => Err(Error::BadFrame),
            _ => Ok(self),
        }
    }
}
