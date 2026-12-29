// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What to put on and take off a weapon object, from the wanted list and what the game says is
//! on it: pure, with the game behind [`Armoury`].

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

/// How often the weapons in hand are looked at: a part the game dropped (a holstered weapon
/// drawn again, a respawn) is back within this.
pub(super) const CHECK_EVERY: Duration = Duration::from_millis(500);
/// Adds of one key to one weapon object before it is given up: the weapon does not take it.
pub(super) const ATTACHMENT_TRIES_MOST: u32 = 5;

/// The game, as the attachments need it.
pub(super) trait Armoury {
    /// The weapon key in `player`'s hand and its weapon object; none when unarmed or not here.
    fn held(&mut self, player: PlayerId) -> Option<(u32, u128)>;
    /// Another player's stand-in; none for this player and when there is none.
    fn body(&self, player: PlayerId) -> Option<u128>;
    /// Whether `key` is on `object`.
    fn is_on(&mut self, object: u128, key: u32) -> bool;
    /// Put `keys` on `object` (one call).
    fn add(&mut self, object: u128, keys: &[u32]);
    /// Take `key` off `object`.
    fn remove(&mut self, object: u128, key: u32);
}

/// A player's weapon and the attachments wanted on it, as the server last said.
struct Wanted {
    weapon: u32,
    keys: Vec<u32>,
}

/// What this game did to one weapon object of a player.
struct Fitted {
    object: u128,
    /// Keys this game put on it (and so takes off when the list drops them).
    added: BTreeSet<u32>,
    /// Adds of each key still missing.
    tries: BTreeMap<u32, u32>,
    /// Keys given up on for this object.
    given_up: BTreeSet<u32>,
}

impl Fitted {
    fn new(object: u128) -> Self {
        Self {
            object,
            added: BTreeSet::new(),
            tries: BTreeMap::new(),
            given_up: BTreeSet::new(),
        }
    }
}

/// The wanted lists by player, and what this game fitted.
#[derive(Default)]
pub(crate) struct Attachments {
    wanted: BTreeMap<PlayerId, Wanted>,
    fitted: BTreeMap<PlayerId, Fitted>,
    /// The stand-ins the weapons were last looked at on.
    bodies: BTreeMap<PlayerId, u128>,
    last_check: Option<Instant>,
}

impl Attachments {
    /// The server said `player`'s weapon is `weapon` (0: none) with `keys` on it.
    pub(super) fn told(&mut self, player: PlayerId, weapon: u32, keys: Vec<u32>) {
        self.wanted.insert(player, Wanted { weapon, keys });
    }

    /// Everything forgotten (a new session).
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Whether a player's attachments are wanted or fitted.
    pub(super) fn holds(&self) -> bool {
        !self.wanted.is_empty() || !self.fitted.is_empty()
    }

    /// Every [`CHECK_EVERY`]: each kept list put right on the weapon in its player's hand. On another body
    /// (a stand-in made again, or somebody else in other clothes) at once.
    pub(super) fn frame(&mut self, armoury: &mut impl Armoury, now: Instant) {
        if self
            .last_check
            .is_some_and(|last| now.duration_since(last) < CHECK_EVERY)
        {
            for player in self.on_other_bodies(armoury) {
                self.player(armoury, player);
            }
            return;
        }
        self.last_check = Some(now);
        self.on_other_bodies(armoury);
        let players: Vec<PlayerId> = self.wanted.keys().copied().collect();
        for player in players {
            self.player(armoury, player);
        }
    }

    /// The players whose stand-in is another one than the last time, noted.
    fn on_other_bodies(&mut self, armoury: &impl Armoury) -> Vec<PlayerId> {
        let bodies: BTreeMap<PlayerId, u128> = (self.wanted.keys())
            .filter_map(|player| Some((*player, armoury.body(*player)?)))
            .collect();
        let others = (bodies.iter())
            .filter(|(player, body)| self.bodies.get(player) != Some(body))
            .map(|(player, _)| *player)
            .collect();
        self.bodies = bodies;
        others
    }

    fn player(&mut self, armoury: &mut impl Armoury, player: PlayerId) {
        let Some(wanted) = self.wanted.get(&player) else {
            return;
        };
        // No weapon and no list: the weapon went with its attachments.
        if wanted.weapon == 0 && wanted.keys.is_empty() {
            self.forget(player);
            return;
        }
        let Some((weapon, object)) = armoury.held(player) else {
            return;
        };
        if weapon != wanted.weapon {
            return;
        }
        let keys = wanted.keys.clone();
        let fitted = self
            .fitted
            .entry(player)
            .or_insert_with(|| Fitted::new(object));
        // Another object (drawn again, a respawn): what was put on the old one is not on it.
        if fitted.object != object {
            *fitted = Fitted::new(object);
        }
        put_on(armoury, fitted, weapon, &keys);
        take_off(armoury, fitted, &keys);
        if keys.is_empty() && fitted.added.is_empty() {
            self.forget(player);
        }
    }

    fn forget(&mut self, player: PlayerId) {
        self.wanted.remove(&player);
        self.fitted.remove(&player);
    }
}

/// The wanted keys missing from the object, in one add; a key added [`ATTACHMENT_TRIES_MOST`]
/// times and still missing is given up (logged once).
fn put_on(armoury: &mut impl Armoury, fitted: &mut Fitted, weapon: u32, keys: &[u32]) {
    let mut missing = Vec::new();
    for &key in keys {
        if fitted.given_up.contains(&key) {
            continue;
        }
        if armoury.is_on(fitted.object, key) {
            fitted.tries.remove(&key);
            continue;
        }
        let tries = fitted.tries.entry(key).or_insert(0);
        if *tries >= ATTACHMENT_TRIES_MOST {
            fitted.given_up.insert(key);
            tracing::warn!("weapon attachment {key:#010X} does not fit weapon {weapon:#010X}");
            continue;
        }
        *tries += 1;
        missing.push(key);
    }
    if !missing.is_empty() {
        armoury.add(fitted.object, &missing);
        fitted.added.extend(missing);
    }
}

/// Keys this game put on that the list no longer has, taken off.
fn take_off(armoury: &mut impl Armoury, fitted: &mut Fitted, keys: &[u32]) {
    let dropped: Vec<u32> = fitted
        .added
        .iter()
        .copied()
        .filter(|key| !keys.contains(key))
        .collect();
    for key in dropped {
        armoury.remove(fitted.object, key);
        fitted.added.remove(&key);
        fitted.tries.remove(&key);
        fitted.given_up.remove(&key);
    }
}
