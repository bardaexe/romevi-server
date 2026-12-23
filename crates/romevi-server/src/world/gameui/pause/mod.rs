// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Resources' entries and pages in the game's own pause menu (`PauseEntry`, `PausePage`,
//! `PauseMenu`), and what they changed of the game's own entries.
//!
//! The server holds everything: the pages, each player's own versions and values, and what each
//! game was sent. Pages are sent ahead, when an entry becomes visible to a player and when they
//! change, so opening one needs no round trip. A game reports "row `n` of the page of serial `s`
//! was pressed" or "is now `v`", which counts only when it holds against what that game was sent.
//!
//! Here: the limits. `store` is what the server keeps and who comes and goes, `spec` a page and a
//! player's version of it, `pages`, `entries` and `game_entries` what scripts do, `sending` what
//! each game is sent, `reports` what the games say and `fired` what resources hear.
mod entries;
mod fired;
mod game_entries;
mod pages;
mod reports;
mod sending;
mod spec;
mod store;
#[cfg(test)]
mod tests;

use std::time::Duration;

use super::registry::Refused;
use crate::config::{Setting, Takes, Value, place};
pub(crate) use entries::Entry;
pub(crate) use fired::Fired;
pub(crate) use reports::Reported;
pub(crate) use spec::{Change, Page, Section};
pub(crate) use store::Pause;
use store::{GameChange, Held, Kept, following};

/// The pages a server has at most, and one resource, unless `pause_page_limit` and
/// `pause_page_resource_limit` say otherwise.
pub(crate) const DEFAULT_LIMIT: usize = 64;
pub(crate) const DEFAULT_RESOURCE_LIMIT: usize = 16;
/// The most either setting takes.
const MAX_LIMIT: u64 = 4096;
/// The settings of pages: how many the server, and one resource, may have.
pub(crate) const LIMIT: &str = "pause_page_limit";
pub(crate) const RESOURCE_LIMIT: &str = "pause_page_resource_limit";

pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        LIMIT,
        place("resources", "pause_page_limit"),
        Takes::Whole(0, MAX_LIMIT, ""),
        Value::Whole(DEFAULT_LIMIT as u64),
        module_path!(),
    ),
    Setting::live(
        RESOURCE_LIMIT,
        place("resources", "pause_page_resource_limit"),
        Takes::Whole(0, MAX_LIMIT, ""),
        Value::Whole(DEFAULT_RESOURCE_LIMIT as u64),
        module_path!(),
    ),
];

/// The shortest time between two versions of one page sent to one game.
const SEND_GAP: Duration = Duration::from_millis(250);
/// The presses and changes a player's game may report in a second, and as many openings.
const REPORTS_PER_SECOND: usize = 10;
/// The most pages opened over each other in one tab.
const DEEPEST: usize = 8;
/// How long until a script may open a page for a player again, and how long after they backed out
/// of one a script opened.
const OPEN_GAP: Duration = Duration::from_secs(3);
const OPEN_AFTER_BACK: Duration = Duration::from_secs(10);
/// How often the reports that did not count are told in the log.
const TELL_DROPPED: Duration = Duration::from_secs(60);
