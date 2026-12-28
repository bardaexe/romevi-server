// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Contacts, Messages and News that no resource filled: an app that says it is empty.
//!
//! The game's own three show the story's people or, in free roam, a page without a word: News
//! and Messages open white. So on a server each opens the framework's list screen (`parts`)
//! with one line of what is missing, until a resource fills it. A resource or `server.toml` that
//! says what the stock app is (shown, taken, hidden) goes first, and so do the apps of resources
//! when the phone has no room for all.

use romevi_session::phone::{MAX_APPS, Rows, Setup};

use super::parts::screen;
use super::stock::Defaults;
use super::{Mode, Part, Phone, Registry};

/// The parts that open empty; the Gallery has the game's own empty look.
const PARTS: [Part; 3] = [Part::Contacts, Part::Messages, Part::News];

/// What `part` says while it is empty.
fn lines(part: Part) -> [&'static str; 2] {
    match part {
        Part::Contacts => ["No contacts yet", "People you can call appear here"],
        Part::Messages => ["No messages yet", "New messages appear here"],
        Part::News => ["No news yet", "New articles appear here"],
        Part::Gallery => ["No pictures yet", "New pictures appear here"],
    }
}

/// The screen of `part` without content, under `title`.
pub(super) fn rows(part: Part, title: &str) -> Rows {
    screen(title, "", &lines(part), Vec::new())
}

impl Phone {
    /// Whether `part` opens empty in place of the stock app.
    fn opens_empty(&self, part: Part, defaults: &Defaults) -> bool {
        let word = part.stock();
        let hidden = match part {
            Part::Contacts => defaults.contacts == Mode::Hidden,
            _ => defaults.apps.contains_key(word),
        };
        !self.active(part) && !self.listed(word) && !hidden && !self.modes.contains_key(word)
    }

    /// The empty parts into `setup`, after the apps in it, as far as there is room: which.
    pub(super) fn show_empty(&self, setup: &mut Setup, defaults: &Defaults) -> Vec<Part> {
        let mut shown = Vec::new();
        for part in PARTS {
            let id = self.part_ids.get(&part);
            if let Some(id) = id.filter(|_| self.opens_empty(part, defaults))
                && setup.apps.len() < MAX_APPS
            {
                setup.apps.push(self.part_app(part, *id));
                shown.push(part);
            }
        }
        shown
    }
}

impl Registry {
    /// The empty parts of `player`'s phone have ids: what their game reports of them names one.
    pub(super) fn name_empty(&mut self, player: u64) {
        for part in PARTS {
            let fresh = self.fresh_id();
            if let Some(phone) = self.phones.get_mut(&player) {
                phone.part_ids.entry(part).or_insert(fresh);
            }
        }
    }
}
