// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map's broken and looted objects the server holds (protocol 32): a display case smashed,
//! a till emptied. A map object has no id; it is named by its routing bucket, its model and the
//! place it stands (the map gives every game the same floats, so the place's bits are its
//! key). A game reports one that changed near its player (`map.object`); what is held is told
//! (the order `mapObjects`) to the games of the bucket near it, and to a game that comes near
//! later; an entry put back (state 0) is told to every game it was told to, and then forgotten.
//!
//! Here the store alone, pure; the `World` methods that use it are
//! `crate::world::rules::map_objects`.
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use crate::config::{MAX_SECONDS, Setting, Takes, Value, place};

use romevi_session::PlayerId;
use romevi_session::map_object::{MAX_MAP_OBJECTS, MapObject};
use romevi_session::resource::Event;
use serde_json::json;

/// How long a broken or looted object stays so before the server puts it back, unless the owner
/// sets `map_object_reset_seconds` (0: never).
pub(crate) const DEFAULT_RESET: Duration = Duration::from_secs(1800);

/// The map objects' setting.
pub(crate) const SETTINGS: &[Setting] = &[Setting::live(
    "map_object_reset_seconds",
    place("world", "map_object_reset_seconds"),
    Takes::Whole(0, MAX_SECONDS, " seconds"),
    Value::Whole(DEFAULT_RESET.as_secs()),
    module_path!(),
)];

/// Games within this of a held object are told of it.
pub(crate) const TELL_RADIUS: f32 = 150.0;
/// A game told of an object forgets it past this (and is told again when it comes back).
pub(crate) const FORGET_RADIUS: f32 = 250.0;
/// A game reports only objects within this of its player (it watches 25 m around them).
pub(crate) const REPORT_REACH: f32 = 60.0;
/// Two places of the same model this close are the same object.
pub(crate) const SAME_PLACE: f32 = 0.12;
/// The most objects held in one bucket: past it the oldest is put back.
pub(crate) const MAX_HELD: usize = 4096;
/// How many reports a game may make a second, and in one burst.
pub(crate) const REPORTS_A_SECOND: f32 = 8.0;
pub(crate) const REPORTS_BURST: f32 = 32.0;
/// How often the games are told of the objects they came near.
pub(crate) const NEAR_EVERY: Duration = Duration::from_secs(1);
/// The most metres a resource asks around for.
pub(crate) const MAX_RADIUS: f32 = 500.0;

/// What resources hear: `{model, position, broken, looted, bucket}`, with the reporting player
/// as the source (0 for a resource or the reset timer).
pub(crate) const MAP_OBJECT_CHANGED: &str = "romevi:mapObjectChanged";

/// A held object's key: its bucket, its model and its place's bits.
pub(crate) type Key = (u32, u64, [u32; 3]);

/// One held object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Held {
    pub(crate) position: [f32; 3],
    pub(crate) state: u8,
    pub(crate) changed: Instant,
    pub(crate) by: Option<PlayerId>,
}

/// How many reports a game has left, refilled with time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Allowance {
    left: f32,
    at: Instant,
}

/// The held objects, who was told of which, and the games' report allowances.
#[derive(Default)]
pub(crate) struct MapObjects {
    pub(crate) held: BTreeMap<Key, Held>,
    /// By player: the bucket they were told in, and the objects they were told of.
    pub(crate) told: BTreeMap<PlayerId, (u32, BTreeSet<Key>)>,
    pub(crate) reports: BTreeMap<PlayerId, Allowance>,
    /// When the games were last told of what they came near.
    pub(crate) looked: Option<Instant>,
}

/// One object changed: what it is now (state 0: put back and no longer held), and who did it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Change {
    pub(crate) key: Key,
    pub(crate) object: MapObject,
    pub(crate) by: Option<PlayerId>,
}

pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

fn bits(position: [f32; 3]) -> [u32; 3] {
    position.map(f32::to_bits)
}

impl Change {
    /// What resources hear of it.
    pub(crate) fn event(&self) -> Option<(u64, Event)> {
        use romevi_session::map_object::map_object_state::{BROKEN, LOOTED};
        let body = json!({
            "model": self.object.model as i64,
            "position": self.object.position,
            "broken": self.object.state & BROKEN != 0,
            "looted": self.object.state & LOOTED != 0,
            "bucket": self.key.0,
        });
        let event = Event::new(MAP_OBJECT_CHANGED, vec![body]).ok()?;
        Some((self.by.map_or(0, PlayerId::get), event))
    }
}

impl MapObjects {
    /// The held object of `model` within [`SAME_PLACE`] of `position` in `bucket`.
    pub(crate) fn find(&self, bucket: u32, model: u64, position: [f32; 3]) -> Option<Key> {
        let range = (bucket, model, [0; 3])..=(bucket, model, [u32::MAX; 3]);
        self.held
            .range(range)
            .find(|(_, held)| distance(held.position, position) <= SAME_PLACE)
            .map(|(key, _)| *key)
    }

    /// What is held of `model` at `position` in `bucket` (state 0 when nothing is): the place
    /// the reporter named, so its game finds its own object by it.
    pub(crate) fn held_as(&self, bucket: u32, model: u64, position: [f32; 3]) -> MapObject {
        let state = self
            .find(bucket, model, position)
            .and_then(|key| self.held.get(&key))
            .map_or(0, |held| held.state);
        MapObject {
            model,
            position,
            state,
        }
    }

    /// Whether `player` may report one more object now (and spends it).
    pub(crate) fn allow(&mut self, player: PlayerId, now: Instant) -> bool {
        let allowance = self.reports.entry(player).or_insert(Allowance {
            left: REPORTS_BURST,
            at: now,
        });
        let refill = now.saturating_duration_since(allowance.at).as_secs_f32() * REPORTS_A_SECOND;
        allowance.left = (allowance.left + refill).min(REPORTS_BURST);
        allowance.at = now;
        if allowance.left < 1.0 {
            return false;
        }
        allowance.left -= 1.0;
        true
    }

    /// Give the object of `model` at `position` in `bucket` the state `state`, or (`add`) add
    /// its bits to what is held. The change, when there was one; and the entry put back to make
    /// room, if the bucket was full.
    pub(crate) fn put(
        &mut self,
        (bucket, object): (u32, MapObject),
        add: bool,
        by: Option<PlayerId>,
        now: Instant,
    ) -> (Option<Change>, Option<Change>) {
        let key = self.find(bucket, object.model, object.position);
        let before = key
            .and_then(|key| self.held.get(&key))
            .map(|held| held.state);
        let state = match (add, before) {
            (true, Some(before)) => before | object.state,
            _ => object.state,
        };
        if before.unwrap_or(0) == state {
            return (None, None);
        }
        let key = key.unwrap_or((bucket, object.model, bits(object.position)));
        let position = self.held.get(&key).map_or(object.position, |h| h.position);
        let change = Change {
            key,
            object: MapObject {
                model: object.model,
                position,
                state,
            },
            by,
        };
        if state == 0 {
            self.held.remove(&key);
            return (Some(change), None);
        }
        let held = Held {
            position,
            state,
            changed: now,
            by,
        };
        let full = before.is_none() && self.in_bucket(bucket) >= MAX_HELD;
        let dropped = full.then(|| self.drop_oldest(bucket)).flatten();
        self.held.insert(key, held);
        (Some(change), dropped)
    }

    fn in_bucket(&self, bucket: u32) -> usize {
        self.held.keys().filter(|key| key.0 == bucket).count()
    }

    /// Put back the oldest held object of `bucket`.
    fn drop_oldest(&mut self, bucket: u32) -> Option<Change> {
        let (key, _) = self
            .held
            .iter()
            .filter(|(key, _)| key.0 == bucket)
            .min_by_key(|(_, held)| held.changed)?;
        let key = *key;
        let held = self.held.remove(&key)?;
        Some(Change {
            key,
            object: MapObject {
                model: key.1,
                position: held.position,
                state: 0,
            },
            by: None,
        })
    }

    /// Put back every held object of `bucket` within `radius` of `centre` (all of the bucket
    /// without one).
    pub(crate) fn reset(&mut self, bucket: u32, area: Option<([f32; 3], f32)>) -> Vec<Change> {
        let keys: Vec<Key> = self
            .held
            .iter()
            .filter(|(key, held)| {
                key.0 == bucket
                    && area.is_none_or(|(centre, radius)| distance(held.position, centre) <= radius)
            })
            .map(|(key, _)| *key)
            .collect();
        self.remove(&keys)
    }

    /// Put back every held object changed `after` or longer before `now`.
    pub(crate) fn expire(&mut self, after: Duration, now: Instant) -> Vec<Change> {
        let keys: Vec<Key> = self
            .held
            .iter()
            .filter(|(_, held)| now.saturating_duration_since(held.changed) >= after)
            .map(|(key, _)| *key)
            .collect();
        self.remove(&keys)
    }

    fn remove(&mut self, keys: &[Key]) -> Vec<Change> {
        keys.iter()
            .filter_map(|key| {
                let held = self.held.remove(key)?;
                Some(Change {
                    key: *key,
                    object: MapObject {
                        model: key.1,
                        position: held.position,
                        state: 0,
                    },
                    by: None,
                })
            })
            .collect()
    }

    /// The held objects of `bucket` within `radius` of `centre`, nearest first.
    pub(crate) fn within(&self, bucket: u32, centre: [f32; 3], radius: f32) -> Vec<MapObject> {
        let radius = radius.min(MAX_RADIUS);
        let mut found: Vec<MapObject> = self
            .held
            .iter()
            .filter(|(key, held)| key.0 == bucket && distance(held.position, centre) <= radius)
            .map(|(key, held)| MapObject {
                model: key.1,
                position: held.position,
                state: held.state,
            })
            .collect();
        found.sort_by(|a, b| distance(a.position, centre).total_cmp(&distance(b.position, centre)));
        found
    }

    /// Mark `player` (now in `bucket`) told of `key`.
    pub(crate) fn mark_told(&mut self, player: PlayerId, bucket: u32, key: Key) {
        let told = self.told.entry(player).or_insert((bucket, BTreeSet::new()));
        if told.0 != bucket {
            *told = (bucket, BTreeSet::new());
        }
        told.1.insert(key);
    }

    /// Whether `player` was told of `key`.
    pub(crate) fn was_told(&self, player: PlayerId, key: &Key) -> bool {
        self.told
            .get(&player)
            .is_some_and(|(bucket, keys)| *bucket == key.0 && keys.contains(key))
    }

    /// The players told of `key`, who are told of it no more.
    pub(crate) fn untell(&mut self, key: &Key) -> Vec<PlayerId> {
        let mut players = Vec::new();
        for (player, (_, keys)) in &mut self.told {
            if keys.remove(key) {
                players.push(*player);
            }
        }
        players
    }

    /// What `player`, at `at` in `bucket`, is to be told now: the held objects within
    /// [`TELL_RADIUS`] not told yet, nearest first, at most [`MAX_MAP_OBJECTS`] (marked told);
    /// those told beyond [`FORGET_RADIUS`] are forgotten, and a player told in another bucket
    /// starts over.
    pub(crate) fn near(&mut self, player: PlayerId, bucket: u32, at: [f32; 3]) -> Vec<MapObject> {
        let told = self.told.entry(player).or_insert((bucket, BTreeSet::new()));
        if told.0 != bucket {
            *told = (bucket, BTreeSet::new());
        }
        let held = &self.held;
        told.1.retain(|key| {
            held.get(key)
                .is_some_and(|held| distance(held.position, at) <= FORGET_RADIUS)
        });
        let mut new: Vec<(Key, MapObject)> = held
            .iter()
            .filter(|(key, held)| {
                key.0 == bucket
                    && !told.1.contains(key)
                    && distance(held.position, at) <= TELL_RADIUS
            })
            .map(|(key, held)| {
                let object = MapObject {
                    model: key.1,
                    position: held.position,
                    state: held.state,
                };
                (*key, object)
            })
            .collect();
        new.sort_by(|a, b| distance(a.1.position, at).total_cmp(&distance(b.1.position, at)));
        new.truncate(MAX_MAP_OBJECTS);
        told.1.extend(new.iter().map(|(key, _)| *key));
        new.into_iter().map(|(_, object)| object).collect()
    }

    /// Forget every player not in `present`, and what they were told.
    pub(crate) fn keep_players(&mut self, present: &BTreeSet<PlayerId>) {
        self.told.retain(|player, _| present.contains(player));
        self.reports.retain(|player, _| present.contains(player));
    }

    /// Whether the games are due to be told of what they came near; marks it done.
    pub(crate) fn due(&mut self, now: Instant) -> bool {
        let due = self
            .looked
            .is_none_or(|at| now.saturating_duration_since(at) >= NEAR_EVERY);
        if due {
            self.looked = Some(now);
        }
        due
    }
}
