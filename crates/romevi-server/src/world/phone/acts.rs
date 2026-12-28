// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a player does in a list app: the acts their game reports ([`Done`]), checked against the
//! view they were shown, and what follows from them: another view, and what resources hear. The
//! act is a wish: nothing is added, sent or deleted by it.

use std::time::Instant;

use romevi_session::phone::apps::{Act, Done};
use romevi_session::phone::{Event, Kind, Target};

use super::entry_hooks::{EntryFired, EntryHook};
use super::reports::within_rate;
use super::views::{FIRST_OPTION, KEY_CALL, KEY_DELETE, KEY_EARLIER, KEY_MORE, Place, ROOM};
use super::{Fired, Phone, Registry, former, old_look};

impl Registry {
    /// The scripts are asked again what `player` may see in `app`, if it is open.
    pub(crate) fn ask_entries(&mut self, player: u64, app: Target) {
        let place = self.phones.get(&player).and_then(|p| p.place.as_ref());
        if place.is_some_and(|place| place.app == app) {
            let ask = EntryFired::of(player, EntryHook::Ask, app);
            self.fired.push(Fired::Entry(ask));
        }
    }

    /// What `player`'s game says they did in a list app.
    pub(crate) fn acted(&mut self, player: u64, done: Done, now: Instant) {
        let Some(phone) = self.phones.get_mut(&player) else {
            return;
        };
        let shown = phone
            .place
            .as_ref()
            .is_some_and(|place| (place.tile, place.serial) == (done.app, done.serial));
        if !within_rate(phone, now) || !shown {
            return;
        }
        if let Some(act) = done.act.checked() {
            let fired = phone.act(player, act, ROOM);
            self.fired.extend(fired);
        }
    }
}

impl Phone {
    /// `player` opened list app `app`, number `tile`: its first view, and its entries' scripts
    /// are asked what the player may see.
    pub(super) fn list_opened(&mut self, player: u64, tile: u32, app: Target) -> Vec<Fired> {
        self.open = Some(Target::App(tile));
        for entry in self.entries.iter_mut().filter(|entry| entry.app == app) {
            entry.ask_again();
        }
        self.place = Some(Place {
            tile,
            app: app.clone(),
            serial: self.next_serial(),
            tab: 0,
            part: 0,
            entry: None,
        });
        let opened = match app.clone() {
            Target::Stock(app) => Fired::Stock { player, app },
            Target::App(app) => Fired::Opened { app, player },
        };
        let ask = EntryFired::of(player, EntryHook::Ask, app);
        vec![Fired::Entry(ask), opened]
    }

    /// List app `app`, number `tile`, was left.
    pub(super) fn list_closed(&mut self, player: u64, tile: u32, app: Target) -> Fired {
        if self.open == Some(Target::App(tile)) {
            self.open = None;
        }
        if self.place.as_ref().is_some_and(|place| place.tile == tile) {
            self.place = None;
        }
        match app {
            Target::Stock(app) => Fired::StockClosed { player, app },
            Target::App(app) => Fired::Closed { app, player },
        }
    }

    /// What an event of the phone itself is in list app `app`: opened and closed for every game,
    /// and for one that cannot show the views the rows of the borrowed screen (`old_look`).
    pub(super) fn list_event(
        &mut self,
        player: u64,
        tile: u32,
        app: Target,
        event: &Event,
    ) -> Vec<Fired> {
        match event.kind {
            Kind::Opened => self.list_opened(player, tile, app),
            Kind::Closed => vec![self.list_closed(player, tile, app)],
            Kind::Back if !self.shows_apps() => self.act(player, Act::Back, old_look::ROOM),
            Kind::Selected if !self.shows_apps() => {
                let act = self.place.as_ref().and_then(|place| {
                    let view = self.view(place, old_look::ROOM);
                    old_look::act(&view, event.row, event.list)
                });
                act.map_or_else(Vec::new, |act| self.act(player, act, old_look::ROOM))
            }
            _ => Vec::new(),
        }
    }

    fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }

    /// The player goes elsewhere in the open app.
    fn go(&mut self, go: impl FnOnce(&mut Place)) {
        let serial = self.next_serial();
        if let Some(place) = &mut self.place {
            go(place);
            place.serial = serial;
        }
    }

    /// `act` in the view the player sees, with at most `room` entries at once.
    fn act(&mut self, player: u64, act: Act, room: usize) -> Vec<Fired> {
        let Some(place) = self.place.clone() else {
            return Vec::new();
        };
        let view = self.view(&place, room);
        // Only what the view shows, and lets the player choose.
        let offered = |key: u32| view.rows.iter().any(|r| r.key == key && !r.disabled);
        match act {
            Act::Row(key) if !offered(key) => Vec::new(),
            Act::Row(key) if KEY_CALL.contains(&key) => self.call_answered(player, key),
            Act::Row(key) if view.back => self.entry_row(player, &place, key),
            Act::Row(KEY_MORE) => {
                self.go(|place| place.part += 1);
                Vec::new()
            }
            Act::Row(KEY_EARLIER) => {
                self.go(|place| place.part = place.part.saturating_sub(1));
                Vec::new()
            }
            Act::Row(key) => self.entry_picked(player, &place, key),
            Act::Button(key) => {
                let shown = view.rows.iter().find(|row| row.key == key);
                let pressed = shown.is_some_and(|row| !row.button.is_empty() && !row.disabled);
                let fired = EntryFired::of(player, EntryHook::Button, place.app).with(key);
                pressed
                    .then(|| fired.heard())
                    .into_iter()
                    .flatten()
                    .collect()
            }
            Act::Tab(tab) => {
                if usize::try_from(tab).is_ok_and(|tab| tab < view.tabs.len()) {
                    self.go(|place| (place.tab, place.part) = (tab, 0));
                }
                Vec::new()
            }
            Act::Text(text) => {
                let entry = place.entry.filter(|_| view.back).unwrap_or(0);
                let written = EntryFired {
                    text,
                    ..EntryFired::of(player, EntryHook::Written, place.app).with(entry)
                };
                let writes = view.input.is_some();
                writes
                    .then(|| written.heard())
                    .into_iter()
                    .flatten()
                    .collect()
            }
            Act::Back => {
                if view.back {
                    self.go(|place| place.entry = None);
                }
                Vec::new()
            }
        }
    }

    fn call_answered(&mut self, player: u64, key: u32) -> Vec<Fired> {
        let Some(call) = self.contacts.call.clone() else {
            return Vec::new();
        };
        let row = u32::from(key == KEY_CALL[1]);
        self.contacts.call_row(player, &call, row, false)
    }

    /// The player chose an entry of the list: it opens, when it has something to show.
    fn entry_picked(&mut self, player: u64, place: &Place, token: u32) -> Vec<Fired> {
        let held = self.held(&place.app);
        let Some(opens) = held
            .iter()
            .find(|entry| entry.token == token)
            .map(|entry| entry.opens())
        else {
            return Vec::new();
        };
        drop(held);
        if opens {
            self.go(|place| place.entry = Some(token));
        }
        if let Some(kept) = self.entries.iter_mut().find(|kept| kept.token == token) {
            kept.spec.dot = false;
        }
        self.heard_of(player, place, token, None)
    }

    /// The player chose a row of the open entry: an option, or to delete it.
    fn entry_row(&mut self, player: u64, place: &Place, key: u32) -> Vec<Fired> {
        let Some(token) = place.entry else {
            return Vec::new();
        };
        if key == KEY_DELETE {
            let fired = EntryFired::of(player, EntryHook::Delete, place.app.clone());
            return fired.with(token).heard().to_vec();
        }
        let option = key.checked_sub(FIRST_OPTION);
        option.map_or_else(Vec::new, |option| {
            self.heard_of(player, place, token, Some(option))
        })
    }

    /// What resources hear of an entry, or an option of it, that was chosen.
    fn heard_of(
        &mut self,
        player: u64,
        place: &Place,
        token: u32,
        option: Option<u32>,
    ) -> Vec<Fired> {
        if token >= former::FIRST {
            let Target::Stock(word) = &place.app else {
                return Vec::new();
            };
            let option = option.and_then(|at| usize::try_from(at).ok());
            let picked = former::picked(self, player, word, token, option);
            return picked.map(Fired::Part).into_iter().collect();
        }
        let hook = if option.is_some() {
            EntryHook::Option
        } else {
            EntryHook::Picked
        };
        let fired = EntryFired {
            option: option.map_or(0, |at| at + 1),
            ..EntryFired::of(player, hook, place.app.clone()).with(token)
        };
        let call = option
            .filter(|at| self.is_call(token, *at))
            .map(|_| EntryFired {
                hook: EntryHook::Called,
                ..fired.clone()
            });
        let mut heard = fired.heard().to_vec();
        heard.extend(call.map(Fired::Entry));
        heard
    }

    /// Whether option `at` of entry `token` is a call.
    fn is_call(&self, token: u32, at: u32) -> bool {
        self.entries
            .iter()
            .find(|entry| entry.token == token)
            .zip(usize::try_from(at).ok())
            .and_then(|(entry, at)| entry.spec.options.get(at))
            .is_some_and(|option| option.call)
    }
}
