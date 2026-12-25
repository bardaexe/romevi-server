// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own pause menu: the resources' pages as tabs of its Settings screen.
//!
//! `tabs` is which page is where and what the server is told, `view` how a page looks, `presses`
//! one press heard two ways, `trail` what the log says of it, `settings` the game's screen they are
//! in, `probe` a developer's probe. Here: the game behind them (`romevi_game::ui::pause`), once a
//! frame.

mod presses;
pub(crate) mod probe;
mod settings;
mod tabs;
mod trail;
mod view;

use std::time::Instant;

use romevi_game::image::Image;
use romevi_game::ui::pause::entries;
use romevi_game::ui::pause::pages::{self, Event, Screen};
use romevi_session::gameui::pause::{GAME_ENTRIES, GameEntry, Support};
use romevi_session::packet::{ToClient, ToServer};
use serde_json::json;

use crate::game::{Game, native};
use presses::{Presses, Way};
use settings::Settings;
use tabs::Tabs;
use trail::Trail;
use view::Forms;

/// How often free hashes for our texts are looked for before the pages are given up.
const LOOKS: u32 = 3;

/// The pause menu's pages of one server.
#[derive(Default)]
pub(crate) struct Pause {
    tabs: Tabs,
    presses: Presses,
    trail: Trail,
    inbox: Vec<ToClient>,
    /// How often free hashes were looked for in vain.
    looks: u32,
    given_up: bool,
}

/// The words a server gives the game's Store entry, the one entry a server can touch.
fn store_words(changed: &[GameEntry]) -> Option<&str> {
    let [store] = GAME_ENTRIES;
    changed
        .iter()
        .find(|entry| entry.name == store)
        .and_then(|entry| entry.label.as_deref())
}

/// Whether a packet is the pause menu's.
pub(crate) fn ours(packet: &ToClient) -> bool {
    matches!(
        packet,
        ToClient::UiPauseEntries { .. }
            | ToClient::UiPausePage(_)
            | ToClient::UiPauseForget { .. }
            | ToClient::UiPauseOpen { .. }
            | ToClient::UiPauseClose { .. }
    )
}

pub(crate) fn install(image: &Image) {
    // SAFETY: called from attach, before any game thread runs.
    let Err(why) = (unsafe { pages::install(image) }) else {
        return tracing::info!("pause menu: resources' pages can be shown in Settings");
    };
    tracing::warn!("pause menu: resources' pages are not shown: {why}");
    crate::platform::parts_off::add("servers' pages in the pause menu");
}

impl Pause {
    /// What this game can do with its pause menu.
    pub(crate) fn support(&self) -> Support {
        Support {
            pages: pages::supported() && !self.given_up,
            game_entries: entries::supported() && !self.given_up,
            ..Support::default()
        }
    }

    pub(crate) fn receive(&mut self, packet: ToClient) {
        self.inbox.push(packet);
    }

    /// The session was taken back: the menu is the game's own again.
    pub(crate) fn clear(&mut self, game: &Game) {
        self.inbox.clear();
        entries::rename_store(None);
        if !self.tabs.idle() {
            self.tabs.clear(&mut Settings { game });
        }
    }

    /// Once a frame. `accept`: the game's own accept control.
    pub(crate) fn tick(&mut self, game: &Game, accept: u32, now: Instant, out: &mut Vec<ToServer>) {
        if self.given_up || (self.inbox.is_empty() && self.tabs.idle()) {
            return;
        }
        let image = game.image();
        if !self.ready(image) {
            return;
        }
        let mut menu = Settings { game };
        let before = out.len();
        for packet in std::mem::take(&mut self.inbox) {
            if let ToClient::UiPauseEntries { game, .. } = &packet {
                entries::rename_store(store_words(game));
            }
            self.tabs.receive(packet, &mut menu, out);
        }
        let screen = pages::screen(image);
        self.tabs.on_screen(screen, out);
        for event in self.events(game, screen, accept, now) {
            self.tabs.event(event, out);
        }
        self.trail.told(&out[before..]);
        let (switch, gauge) = pages::forms();
        self.tabs.flush(Forms { switch, gauge }, now, &mut menu);
        if pages::given_up() {
            tracing::warn!(
                "pause menu: the game's rows do not come back; no page is shown any more"
            );
            self.give_up();
        }
    }

    /// Whether our texts have hashes. After a few looks in vain the pages are given up.
    fn ready(&mut self, image: &Image) -> bool {
        // SAFETY: on the framework's script thread, inside its scope (the features' tick); the
        // hooks are in, or the server would not have been told the game can show pages.
        if !pages::supported() || unsafe { pages::ready(image) } {
            return pages::supported();
        }
        self.looks += 1;
        if self.looks >= LOOKS {
            tracing::warn!("pause menu: no free text hashes were found; no page is shown");
            self.give_up();
        }
        false
    }

    fn give_up(&mut self) {
        self.given_up = true;
        self.inbox.clear();
        entries::rename_store(None);
        pages::show(&[]);
    }

    /// What the player did in our tabs since the last frame.
    fn events(&mut self, game: &Game, screen: Screen, accept: u32, now: Instant) -> Vec<Event> {
        let mut events = pages::events();
        for event in &events {
            self.trail.event(event, Way::Menu);
        }
        events.retain(|event| match event {
            Event::Pressed { .. } => self.presses.counts(Way::Menu, now),
            Event::Set { .. } | Event::NoButton { .. } | Event::Input { .. } => true,
        });
        let asked = matches!(screen, Screen::Ours(_))
            && game.bool(
                native!("IS_CONTROL_JUST_PRESSED"),
                &[json!(0), json!(accept)],
            );
        if asked {
            match pages::focused(game.image()) {
                Some(press) => {
                    self.trail.event(&press, Way::Control);
                    if self.presses.counts(Way::Control, now) {
                        events.push(press);
                    }
                }
                None => self.trail.no_button(),
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_store_is_given_other_words() {
        let entry = |name: &str, label: Option<&str>| GameEntry {
            name: name.into(),
            hidden: true,
            label: label.map(Into::into),
        };
        let asked = [entry("settings", Some("X")), entry("store", Some("Shop"))];
        assert_eq!(store_words(&asked), Some("Shop"));
        assert_eq!(store_words(&asked[..1]), None);
        assert_eq!(store_words(&[entry("store", None)]), None);
    }
}
