// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who sees what: each game is given the blips and markers its player should see, and only the
//! difference is sent.

use std::collections::{BTreeMap, BTreeSet};

use romevi_session::order::marks::{self, MAX_IDS, MAX_MARKS};
use romevi_session::order::{BlipDrop, BlipPut, MarkerDrop, MarkerPut, MarksClear};
use romevi_session::{Order, PlayerId};

use super::registry::{Marks, Shown};
use super::{Blip, Marker, Target, View, Where};

impl Blip {
    /// Where it is seen now: its target's bucket when it follows one.
    pub(super) fn seen_where(&self, view: &dyn View) -> Where {
        match self.target {
            Some(target) => match Marks::target_at(view, target) {
                Some((_, bucket)) => Where::Bucket(bucket),
                None => Where::Nowhere,
            },
            None => self.bucket.map_or(Where::Anywhere, Where::Bucket),
        }
    }

    fn wire(&self, id: u32) -> marks::Blip {
        marks::Blip {
            id,
            position: self.position,
            sprite: self.sprite,
            scale: self.scale,
            radius: self.radius,
            player: match self.target {
                Some(Target::Player(player)) => Some(player.get()),
                _ => None,
            },
            entity: match self.target {
                Some(Target::Entity(entity)) => Some(entity.get()),
                _ => None,
            },
            flashing: self.flashing,
            label: self.label.clone(),
            colour: self.colour,
            every_zoom: self.every_zoom,
        }
    }
}

impl Marker {
    pub(super) fn seen_where(&self) -> Where {
        self.bucket.map_or(Where::Anywhere, Where::Bucket)
    }

    fn wire(&self, id: u32) -> marks::Marker {
        marks::Marker {
            id,
            shape: self.shape.code(),
            position: self.position,
            rotation: self.rotation,
            radius: self.radius,
            height: self.height,
            colour: self.colour,
            alpha: self.alpha,
        }
    }
}

impl Marks {
    /// Send `player` the blips `ids` (made or replaced), an order per resource and
    /// [`MAX_MARKS`].
    fn put_blips(&mut self, player: PlayerId, ids: &[u32]) {
        let mut by_resource: BTreeMap<String, Vec<marks::Blip>> = BTreeMap::new();
        for id in ids {
            if let Some(blip) = self.blips.get(id) {
                by_resource
                    .entry(blip.resource.clone())
                    .or_default()
                    .push(blip.wire(*id));
            }
        }
        for (resource, blips) in by_resource {
            self.given.insert(player);
            for chunk in blips.chunks(MAX_MARKS) {
                let order = Order::BlipPut(BlipPut {
                    resource: resource.clone(),
                    blips: chunk.to_vec(),
                });
                self.sends.push((player, order));
            }
        }
    }

    fn put_markers(&mut self, player: PlayerId, ids: &[u32]) {
        let mut by_resource: BTreeMap<String, Vec<marks::Marker>> = BTreeMap::new();
        for id in ids {
            if let Some(marker) = self.markers.get(id) {
                by_resource
                    .entry(marker.resource.clone())
                    .or_default()
                    .push(marker.wire(*id));
            }
        }
        for (resource, markers) in by_resource {
            self.given.insert(player);
            for chunk in markers.chunks(MAX_MARKS) {
                let order = Order::MarkerPut(MarkerPut {
                    resource: resource.clone(),
                    markers: chunk.to_vec(),
                });
                self.sends.push((player, order));
            }
        }
    }

    fn drop_blips(&mut self, player: PlayerId, ids: &[u32]) {
        for chunk in ids.chunks(MAX_IDS) {
            let order = Order::BlipDrop(BlipDrop {
                ids: chunk.to_vec(),
            });
            self.sends.push((player, order));
        }
    }

    fn drop_markers(&mut self, player: PlayerId, ids: &[u32]) {
        for chunk in ids.chunks(MAX_IDS) {
            let order = Order::MarkerDrop(MarkerDrop {
                ids: chunk.to_vec(),
            });
            self.sends.push((player, order));
        }
    }

    fn ready_players(&self) -> Vec<(PlayerId, u32)> {
        self.shown
            .iter()
            .map(|(player, shown)| (*player, shown.bucket))
            .collect()
    }

    /// Bring every game up to date with blip `id` (gone when it is not in the registry): put
    /// to each game that should see it (again, when `changed`), dropped from each that should
    /// not.
    pub(super) fn refresh_blip(&mut self, view: &dyn View, id: u32, changed: bool) {
        let place = self.blips.get_mut(&id).map(|blip| {
            blip.seen_in = blip.seen_where(view);
            (blip.seen_in, blip.audience.clone())
        });
        for (player, bucket) in self.ready_players() {
            let should = place
                .as_ref()
                .is_some_and(|(seen_in, audience)| audience.has(player) && seen_in.admits(bucket));
            let Some(shown) = self.shown.get_mut(&player) else {
                continue;
            };
            let has = shown.blips.contains(&id);
            if should {
                shown.blips.insert(id);
                if changed || !has {
                    self.put_blips(player, &[id]);
                }
            } else if has {
                shown.blips.remove(&id);
                self.drop_blips(player, &[id]);
            }
        }
    }

    pub(super) fn refresh_marker(&mut self, id: u32, changed: bool) {
        let place = self
            .markers
            .get(&id)
            .map(|marker| (marker.seen_where(), marker.audience.clone()));
        for (player, bucket) in self.ready_players() {
            let should = place
                .as_ref()
                .is_some_and(|(seen_in, audience)| audience.has(player) && seen_in.admits(bucket));
            let Some(shown) = self.shown.get_mut(&player) else {
                continue;
            };
            let has = shown.markers.contains(&id);
            if should {
                shown.markers.insert(id);
                if changed || !has {
                    self.put_markers(player, &[id]);
                }
            } else if has {
                shown.markers.remove(&id);
                self.drop_markers(player, &[id]);
            }
        }
    }

    /// Bring `player`'s game up to date with everything: what it should see and was not given
    /// is put, what it was given and should not see is dropped.
    pub(super) fn refresh_player(&mut self, view: &dyn View, player: PlayerId) {
        let Some(seen) = view.player(player) else {
            return;
        };
        if !self.shown.contains_key(&player) {
            return;
        }
        let blips: BTreeSet<u32> = self
            .blips
            .iter()
            .filter(|(_, blip)| {
                blip.audience.has(player) && blip.seen_where(view).admits(seen.bucket)
            })
            .map(|(id, _)| *id)
            .collect();
        let markers: BTreeSet<u32> = self
            .markers
            .iter()
            .filter(|(_, marker)| {
                marker.audience.has(player) && marker.seen_where().admits(seen.bucket)
            })
            .map(|(id, _)| *id)
            .collect();
        let Some(shown) = self.shown.get_mut(&player) else {
            return;
        };
        shown.bucket = seen.bucket;
        let new_blips: Vec<u32> = blips.difference(&shown.blips).copied().collect();
        let old_blips: Vec<u32> = shown.blips.difference(&blips).copied().collect();
        let new_markers: Vec<u32> = markers.difference(&shown.markers).copied().collect();
        let old_markers: Vec<u32> = shown.markers.difference(&markers).copied().collect();
        shown.blips = blips;
        shown.markers = markers;
        if !old_blips.is_empty() {
            self.drop_blips(player, &old_blips);
        }
        if !old_markers.is_empty() {
            self.drop_markers(player, &old_markers);
        }
        self.put_blips(player, &new_blips);
        self.put_markers(player, &new_markers);
    }

    /// `player`'s push stream opened: their game starts over with everything they should see
    /// (after a `marksClear` when an earlier stream gave it something).
    pub(crate) fn ready(&mut self, view: &dyn View, player: PlayerId) {
        let Some(seen) = view.player(player) else {
            return;
        };
        let shown = Shown {
            bucket: seen.bucket,
            ..Shown::default()
        };
        self.shown.insert(player, shown);
        if self.given.remove(&player) {
            let clear = Order::MarksClear(MarksClear { resource: None });
            self.sends.push((player, clear));
        }
        self.refresh_player(view, player);
    }

    /// `player`'s push stream closed: their game is given nothing until another opens.
    pub(crate) fn unready(&mut self, player: PlayerId) {
        self.shown.remove(&player);
    }

    /// The players whose game is given blips and markers now.
    pub(crate) fn ready_ids(&self) -> Vec<PlayerId> {
        self.shown.keys().copied().collect()
    }

    /// `player` may be in another routing bucket now: their game is brought up to date.
    #[cfg(test)]
    pub(crate) fn refresh(&mut self, view: &dyn View, player: PlayerId) {
        self.refresh_player(view, player);
    }
}
