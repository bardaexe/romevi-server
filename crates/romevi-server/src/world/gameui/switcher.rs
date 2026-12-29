// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The character switcher (`CharacterSwitcher`): the characters each player is offered. The
//! entries alone decide whether the player's game has a switcher at all: with none its key does
//! nothing and nothing opens. An entry is its resource's and is known to it by its own id; a
//! choice is heard only when the entry was offered, was open, and the switcher was on screen.

use std::collections::{BTreeMap, BTreeSet};

use romevi_session::Look;
use romevi_session::gameui::switcher::{self as wire, Left, Options};
use romevi_session::gameui::{MAX_LABEL, clean};
use romevi_session::packet::ToClient;

use super::registry::Refused;
use super::view::{PlayerView, View};
use crate::world::phone::pictures::Pictures;

/// The name an entry's picture has among its resource's pictures: the entry's id.
type Id = String;

/// A character as a resource offers it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Character {
    pub(crate) name: String,
    pub(crate) line: String,
    pub(crate) look: Option<Look>,
    /// Why it cannot be chosen now.
    pub(crate) locked: Option<String>,
}

struct Offered {
    key: u32,
    resource: String,
    id: Id,
    character: Character,
}

/// One player's switcher.
struct Switcher {
    entries: Vec<Offered>,
    current: Option<u32>,
    pictures: Pictures,
    /// Whether their game said it has one, and can show it; none until it says.
    shows: Option<bool>,
    /// On their screen, by their game's word.
    open: bool,
    /// The entries changed since the game was sent them.
    changed: bool,
    /// Asked by a script to show it, or to take it down, since the last sending.
    asked: Option<bool>,
    /// What it shows, whose word that is, and whether the game was not told of it yet.
    options: Options,
    options_of: Option<String>,
    options_changed: bool,
    /// The character a script put the highlight on since the last sending.
    selected: Option<u32>,
}

impl Default for Switcher {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            current: None,
            pictures: Pictures::with_room_for(wire::MAX_PICTURES),
            shows: None,
            open: false,
            changed: false,
            asked: None,
            options: Options::default(),
            options_of: None,
            options_changed: false,
            selected: None,
        }
    }
}

/// What resources are to hear of a player's switcher.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Fired {
    /// `CharacterSwitcher.OnChosen(player, id)`, to the entry's resource alone.
    Chosen {
        resource: String,
        player: u64,
        id: String,
    },
    /// `CharacterSwitcher.OnClosed(player, reason)`.
    Closed { player: u64, reason: &'static str },
}

impl Fired {
    pub(super) fn hook(&self) -> (&'static str, Vec<serde_json::Value>) {
        use serde_json::json;
        match self {
            Fired::Chosen {
                resource,
                player,
                id,
            } => (
                "CharacterSwitcher.OnChosen",
                vec![json!(player), json!(id), json!(resource)],
            ),
            Fired::Closed { player, reason } => (
                "CharacterSwitcher.OnClosed",
                vec![json!(player), json!(reason)],
            ),
        }
    }
}

/// An entry as its resource reads it back: its id, what it offers, and whether it is current.
pub(crate) type Read<'a> = (&'a str, &'a Character, bool);

/// Every player's switcher.
#[derive(Default)]
pub(crate) struct Switchers {
    players: BTreeMap<u64, Switcher>,
    last_key: u32,
    fired: Vec<Fired>,
}

impl Switcher {
    fn at(&self, resource: &str, id: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.resource == resource && entry.id == id)
    }

    /// The entries as the game is sent them.
    fn sent(&self) -> Vec<wire::Entry> {
        self.entries
            .iter()
            .map(|entry| wire::Entry {
                key: entry.key,
                name: clean(&entry.character.name, wire::MAX_NAME),
                line: clean(&entry.character.line, wire::MAX_LINE),
                look: entry.character.look.clone(),
                picture: self.pictures.wire_name(&entry.resource, &entry.id),
                locked: entry
                    .character
                    .locked
                    .as_ref()
                    .map(|why| clean(why, wire::MAX_LINE.min(MAX_LABEL))),
                current: self.current == Some(entry.key),
            })
            .collect()
    }

    /// The entries `gone` says go are taken away; whether there were any.
    fn take(&mut self, gone: impl Fn(&Offered) -> bool) -> bool {
        let before = self.entries.len();
        for entry in self.entries.iter().filter(|entry| gone(entry)) {
            self.pictures.remove(&entry.resource, &entry.id);
        }
        self.entries.retain(|entry| !gone(entry));
        let left = |key: u32| self.entries.iter().any(|entry| entry.key == key);
        self.current = self.current.filter(|key| left(*key));
        let taken = self.entries.len() != before;
        self.changed |= taken;
        taken
    }

    /// It left the screen; whether it was there.
    fn close(&mut self) -> bool {
        std::mem::take(&mut self.open)
    }
}

impl Switchers {
    /// Offer `player`, connected or just joining, a new character under `id`, with a picture of its
    /// own (a PNG) or none.
    pub(crate) fn add(
        &mut self,
        player: u64,
        (resource, id): (&str, &str),
        character: Character,
        picture: Option<&[u8]>,
    ) -> Result<(), Refused> {
        let switcher = self.players.entry(player).or_default();
        if switcher.at(resource, id).is_some() {
            return Err("exists");
        }
        if switcher.entries.len() >= wire::MAX_ENTRIES {
            return Err("limit");
        }
        if let Some(png) = picture {
            switcher.pictures.set(resource, id, png)?;
        }
        self.last_key = self.last_key.wrapping_add(1).max(1);
        switcher.entries.push(Offered {
            key: self.last_key,
            resource: resource.to_owned(),
            id: id.to_owned(),
            character,
        });
        switcher.changed = true;
        Ok(())
    }

    /// Entry `id` offers `character` now; `picture`: none leaves it, an empty one takes it off.
    pub(crate) fn change(
        &mut self,
        player: u64,
        (resource, id): (&str, &str),
        character: Character,
        picture: Option<&[u8]>,
    ) -> Result<(), Refused> {
        let switcher = self.players.get_mut(&player).ok_or("gone")?;
        let at = switcher.at(resource, id).ok_or("gone")?;
        match picture {
            Some([]) => switcher.pictures.remove(resource, id),
            Some(png) => switcher.pictures.set(resource, id, png)?,
            None => {}
        }
        switcher.changed |= picture.is_some() || switcher.entries[at].character != character;
        switcher.entries[at].character = character;
        Ok(())
    }

    /// Entry `id` goes; whether it was there.
    pub(crate) fn remove(&mut self, player: u64, resource: &str, id: &str) -> bool {
        self.players
            .get_mut(&player)
            .is_some_and(|all| all.take(|entry| entry.resource == resource && entry.id == id))
    }

    /// Every entry of `resource` for `player` goes; whether there was one.
    pub(crate) fn clear(&mut self, player: u64, resource: &str) -> bool {
        self.players
            .get_mut(&player)
            .is_some_and(|all| all.take(|entry| entry.resource == resource))
    }

    /// Entry `id` is who the player is now; none: none of `resource`'s is.
    pub(crate) fn set_current(
        &mut self,
        player: u64,
        resource: &str,
        id: Option<&str>,
    ) -> Result<(), Refused> {
        let switcher = self.players.get_mut(&player).ok_or("gone")?;
        let current = match id {
            Some(id) => {
                let at = switcher.at(resource, id).ok_or("gone")?;
                Some(switcher.entries[at].key)
            }
            None => switcher.current.filter(|key| {
                let mut entries = switcher.entries.iter();
                entries.any(|entry| entry.key == *key && entry.resource != resource)
            }),
        };
        switcher.changed |= switcher.current != current;
        switcher.current = current;
        Ok(())
    }

    /// `resource`'s entries for `player`, in the order they were added.
    pub(crate) fn entries(&self, player: u64, resource: &str) -> Vec<Read<'_>> {
        let Some(switcher) = self.players.get(&player) else {
            return Vec::new();
        };
        let own = switcher.entries.iter();
        own.filter(|entry| entry.resource == resource)
            .map(|entry| {
                let current = switcher.current == Some(entry.key);
                (entry.id.as_str(), &entry.character, current)
            })
            .collect()
    }

    /// What `player`'s switcher shows: `resource`'s word, until it stops or another says otherwise.
    pub(crate) fn set_options(&mut self, player: u64, resource: &str, options: Options) {
        let switcher = self.players.entry(player).or_default();
        switcher.options_changed |= switcher.options != options;
        switcher.options = options;
        switcher.options_of = Some(resource.to_owned());
    }

    pub(crate) fn options(&self, player: u64) -> Options {
        self.players
            .get(&player)
            .map_or_else(Options::default, |all| all.options)
    }

    /// The highlight goes to entry `id`: now, or once the switcher comes up.
    pub(crate) fn select(&mut self, player: u64, resource: &str, id: &str) -> Result<(), Refused> {
        let switcher = self.players.get_mut(&player).ok_or("gone")?;
        let at = switcher.at(resource, id).ok_or("gone")?;
        switcher.selected = Some(switcher.entries[at].key);
        Ok(())
    }

    /// Show `player` their switcher.
    pub(crate) fn open(&mut self, view: &dyn View, player: u64) -> Result<(), Refused> {
        let switcher = self.players.get_mut(&player).ok_or("empty")?;
        if switcher.entries.is_empty() {
            return Err("empty");
        }
        if switcher.shows != Some(true) {
            return Err("unsupported");
        }
        // One who is only joining is in no view yet, and not dead.
        let dead = |seen: PlayerView| seen.spawned && !seen.alive;
        if view.player(player).is_some_and(dead) {
            return Err("dead");
        }
        switcher.asked = Some(true);
        Ok(())
    }

    /// Take `player`'s switcher down; whether it was on screen, or about to be.
    pub(crate) fn close(&mut self, player: u64) -> bool {
        let Some(switcher) = self.players.get_mut(&player) else {
            return false;
        };
        let coming = switcher.asked.take() == Some(true);
        if !switcher.close() {
            return coming;
        }
        switcher.asked = Some(false);
        let reason = "script";
        self.fired.push(Fired::Closed { player, reason });
        true
    }

    pub(crate) fn is_open(&self, player: u64) -> bool {
        self.players.get(&player).is_some_and(|all| all.open)
    }

    /// Whether `player`'s game can show one; false until it has said so, as it does on joining.
    pub(crate) fn is_supported(&self, player: u64) -> bool {
        self.players
            .get(&player)
            .is_some_and(|all| all.shows == Some(true))
    }

    // --- The games ------------------------------------------------------------------------

    /// `player`'s game has a switcher, and `shows` whether it can show it.
    pub(crate) fn supports(&mut self, player: u64, shows: bool) {
        let switcher = self.players.entry(player).or_default();
        switcher.shows = Some(shows);
        switcher.changed = !switcher.entries.is_empty();
        switcher.options_changed = switcher.options != Options::default();
    }

    /// `player`'s game shows it. One with no entries any more is on its way down again.
    pub(crate) fn game_opened(&mut self, player: u64) {
        if let Some(switcher) = self.players.get_mut(&player) {
            switcher.open = !switcher.entries.is_empty();
        }
    }

    /// `player`'s game took it down, the player having chosen `key` when they did: whether the
    /// choice counts.
    pub(crate) fn game_closed(&mut self, player: u64, left: Left, key: Option<u32>) -> bool {
        let Some(switcher) = self.players.get_mut(&player) else {
            return false;
        };
        if !switcher.close() {
            return false;
        }
        let chosen = switcher.entries.iter().find(|entry| {
            left == Left::Chosen
                && Some(entry.key) == key
                && switcher.current != Some(entry.key)
                && entry.character.locked.is_none()
        });
        let reason = match left {
            Left::Chosen if chosen.is_some() => "chosen",
            Left::Chosen | Left::Player => "player",
            Left::Game => "game",
        };
        let counts = chosen.is_some();
        self.fired.push(Fired::Closed { player, reason });
        if let Some(entry) = chosen {
            self.fired.push(Fired::Chosen {
                resource: entry.resource.clone(),
                player,
                id: entry.id.clone(),
            });
        }
        counts
    }

    /// `player`'s game reconnected: it has nothing of what was sent, and says again what it can.
    pub(crate) fn reconnected(&mut self, player: u64) {
        if let Some(switcher) = self.players.get_mut(&player) {
            switcher.shows = None;
            switcher.asked = None;
            switcher.selected = None;
            switcher.pictures.unsent();
            if switcher.close() {
                let reason = "left";
                self.fired.push(Fired::Closed { player, reason });
            }
        }
    }

    /// `player` left: their characters go with them.
    pub(crate) fn left(&mut self, player: u64) {
        if self.players.remove(&player).is_some_and(|all| all.open) {
            let reason = "left";
            self.fired.push(Fired::Closed { player, reason });
        }
    }

    /// Resource `name` stopped: its entries go from every player's switcher, and its options.
    pub(crate) fn stopped(&mut self, name: &str) {
        for switcher in self.players.values_mut() {
            switcher.take(|entry| entry.resource == name);
            if switcher.options_of.as_deref() == Some(name) {
                switcher.options_of = None;
                switcher.options_changed |= switcher.options != Options::default();
                switcher.options = Options::default();
            }
        }
    }

    /// A player who died has it closed; one who is gone is forgotten.
    pub(super) fn maintain(&mut self, view: &dyn View, connected: &BTreeSet<u64>) {
        let gone = |id: &u64| !connected.contains(id);
        let lost: Vec<u64> = self.players.keys().copied().filter(gone).collect();
        for player in lost {
            self.left(player);
        }
        for (&player, switcher) in &mut self.players {
            let died = view
                .player(player)
                .is_some_and(|seen| seen.spawned && !seen.alive);
            if died && switcher.close() {
                switcher.asked = Some(false);
                let reason = "dead";
                self.fired.push(Fired::Closed { player, reason });
            }
        }
    }

    /// What changed, for the games that have a switcher: new pictures, the entries, then what a
    /// script asked for. One that lost its last entry closes by itself in the game.
    pub(super) fn take_out(&mut self) -> Vec<(u64, ToClient)> {
        let mut out = Vec::new();
        for (&player, switcher) in &mut self.players {
            if switcher.shows != Some(true) {
                continue;
            }
            let pictures = switcher.pictures.take_unsent().into_iter();
            out.extend(pictures.map(|picture| (player, ToClient::UiSwitcherPicture(picture))));
            if std::mem::take(&mut switcher.changed) {
                let entries = switcher.sent();
                if entries.is_empty() && switcher.close() {
                    let reason = "empty";
                    self.fired.push(Fired::Closed { player, reason });
                }
                let mut parts = wire::parts(entries).into_iter().peekable();
                while let Some(entries) = parts.next() {
                    let more = parts.peek().is_some();
                    out.push((player, ToClient::UiSwitcher { entries, more }));
                }
            }
            if std::mem::take(&mut switcher.options_changed) {
                out.push((player, ToClient::UiSwitcherOptions(switcher.options)));
            }
            if let Some(key) = switcher.selected.take() {
                out.push((player, ToClient::UiSwitcherSelect { key }));
            }
            if let Some(open) = switcher.asked.take() {
                out.push((player, ToClient::UiSwitcherShow { open }));
            }
        }
        out
    }

    pub(super) fn take_fired(&mut self) -> Vec<Fired> {
        std::mem::take(&mut self.fired)
    }
}

#[cfg(test)]
#[path = "switcher_tests.rs"]
mod tests;
