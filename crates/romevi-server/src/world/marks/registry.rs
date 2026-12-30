// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The registry: every blip and marker, made, changed and deleted by the resource that owns it.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use romevi_session::{Order, PlayerId};

use super::{
    Blip, BlipChange, Fired, MAX_BLIPS, MAX_MARKERS, MAX_PER_RESOURCE, Marker, MarkerChange,
    NewBlip, NewMarker, Problem, Target, View, Where, label, place, range,
};

/// What one game has been given.
#[derive(Clone, Debug, Default)]
pub(super) struct Shown {
    pub blips: BTreeSet<u32>,
    pub markers: BTreeSet<u32>,
    pub bucket: u32,
}

/// Every blip and marker on the server, and what each game shows.
#[derive(Debug, Default)]
pub(crate) struct Marks {
    pub(super) blips: BTreeMap<u32, Blip>,
    pub(super) markers: BTreeMap<u32, Marker>,
    /// The last ids given: ids are never given twice in a server's run.
    last_blip: u32,
    last_marker: u32,
    /// The games whose push stream is open, and what each was given.
    pub(super) shown: BTreeMap<PlayerId, Shown>,
    /// The players whose game was given something since they joined: a new push stream of
    /// theirs starts with `marksClear`.
    pub(super) given: BTreeSet<PlayerId>,
    /// The players on the server at the last maintenance.
    pub(super) known: BTreeSet<PlayerId>,
    pub(super) maintained: Option<Instant>,
    /// Orders for the games, in order, until the host takes them.
    pub(super) sends: Vec<(PlayerId, Order)>,
    /// What resources hear, until the host takes it.
    pub(super) fired: Vec<Fired>,
}

impl Marks {
    /// The orders to send, in order.
    pub(crate) fn take_sends(&mut self) -> Vec<(PlayerId, Order)> {
        std::mem::take(&mut self.sends)
    }

    /// What the resources that made markers hear, in order.
    pub(crate) fn take_fired(&mut self) -> Vec<Fired> {
        std::mem::take(&mut self.fired)
    }

    #[cfg(test)]
    pub(crate) fn blip(&self, id: u32) -> Option<&Blip> {
        self.blips.get(&id)
    }

    /// `resource`'s blip `id`.
    pub(crate) fn blip_of(&self, resource: &str, id: u32) -> Option<&Blip> {
        self.blips.get(&id).filter(|blip| blip.resource == resource)
    }

    /// `resource`'s marker `id`.
    pub(crate) fn marker_of(&self, resource: &str, id: u32) -> Option<&Marker> {
        self.markers
            .get(&id)
            .filter(|marker| marker.resource == resource)
    }

    /// The ids of `resource`'s blips, in order.
    pub(crate) fn blips_of(&self, resource: &str) -> Vec<u32> {
        self.blips
            .iter()
            .filter(|(_, blip)| blip.resource == resource)
            .map(|(id, _)| *id)
            .collect()
    }

    /// The ids of `resource`'s markers, in order.
    pub(crate) fn markers_of(&self, resource: &str) -> Vec<u32> {
        self.markers
            .iter()
            .filter(|(_, marker)| marker.resource == resource)
            .map(|(id, _)| *id)
            .collect()
    }

    fn own_blip(&mut self, resource: &str, id: u32) -> Result<&mut Blip, Problem> {
        self.blips
            .get_mut(&id)
            .filter(|blip| blip.resource == resource)
            .ok_or(Problem::Gone)
    }

    fn own_marker(&mut self, resource: &str, id: u32) -> Result<&mut Marker, Problem> {
        self.markers
            .get_mut(&id)
            .filter(|marker| marker.resource == resource)
            .ok_or(Problem::Gone)
    }

    // Blips ----------------------------------------------------------------------------------

    /// A new blip of `resource`: its id.
    pub(crate) fn add_blip(
        &mut self,
        view: &dyn View,
        resource: &str,
        new: NewBlip,
        now: Instant,
    ) -> Result<u32, Problem> {
        if !new.valid() {
            return Err(Problem::State);
        }
        let own = self
            .blips
            .values()
            .filter(|blip| blip.resource == resource)
            .count();
        if self.blips.len() >= MAX_BLIPS || own >= MAX_PER_RESOURCE {
            return Err(Problem::Limit);
        }
        let mut position = new.position;
        if let Some(target) = new.target {
            let (at, _) = Self::target_at(view, target).ok_or(Problem::Gone)?;
            if let Some(at) = at {
                position = at;
            }
        }
        self.last_blip = self.last_blip.checked_add(1).ok_or(Problem::Limit)?;
        let id = self.last_blip;
        let blip = Blip {
            resource: resource.to_owned(),
            position,
            target: new.target,
            sprite: new.sprite,
            scale: new.scale,
            radius: new.radius,
            flashing: new.flashing,
            every_zoom: new.every_zoom,
            label: new.label,
            colour: new.colour,
            audience: new.audience,
            bucket: new.bucket,
            told: Some((position, now)),
            told_distant: None,
            distant_behind: BTreeSet::new(),
            seen_in: Where::Nowhere,
        };
        self.blips.insert(id, blip);
        self.refresh_blip(view, id, false);
        Ok(id)
    }

    /// Change `resource`'s blip `id`.
    pub(crate) fn set_blip(
        &mut self,
        view: &dyn View,
        resource: &str,
        id: u32,
        change: BlipChange,
        now: Instant,
    ) -> Result<(), Problem> {
        // The target first: a target that is gone changes nothing.
        let target_at = match &change {
            BlipChange::Target(target) => {
                Some(Self::target_at(view, *target).ok_or(Problem::Gone)?.0)
            }
            _ => None,
        };
        let blip = self.own_blip(resource, id)?;
        match change {
            BlipChange::Position(position) => {
                if !place(position) {
                    return Err(Problem::State);
                }
                blip.position = position;
                blip.target = None;
                blip.told = Some((position, now));
            }
            BlipChange::Target(target) => {
                blip.target = Some(target);
                if let Some(Some(at)) = target_at {
                    blip.position = at;
                }
                blip.told = Some((blip.position, now));
            }
            BlipChange::Sprite(sprite) => blip.sprite = sprite,
            BlipChange::Scale(scale) => {
                if !range::SCALE.contains(&scale) {
                    return Err(Problem::State);
                }
                blip.scale = scale;
            }
            BlipChange::Radius(radius) => {
                if blip.radius.is_none() || !range::AREA.contains(&radius) {
                    return Err(Problem::State);
                }
                blip.radius = Some(radius);
            }
            BlipChange::Flashing(flashing) => blip.flashing = flashing,
            BlipChange::EveryZoom(every_zoom) => blip.every_zoom = every_zoom,
            BlipChange::Label(words) => {
                if !words.as_deref().is_none_or(label) {
                    return Err(Problem::State);
                }
                blip.label = words;
            }
            BlipChange::Colour(colour) => blip.colour = colour,
            BlipChange::Audience(audience) => blip.audience = audience,
            BlipChange::Bucket(bucket) => blip.bucket = bucket,
        }
        self.refresh_blip(view, id, true);
        Ok(())
    }

    /// Delete `resource`'s blip `id`; whether it was there.
    pub(crate) fn remove_blip(&mut self, view: &dyn View, resource: &str, id: u32) -> bool {
        if self.own_blip(resource, id).is_err() {
            return false;
        }
        self.blips.remove(&id);
        self.refresh_blip(view, id, false);
        true
    }

    /// Where blip `id` is now: its target's place when it follows one.
    pub(crate) fn blip_position(&self, view: &dyn View, id: u32) -> Option<[f32; 3]> {
        let blip = self.blips.get(&id)?;
        match blip.target {
            Some(target) => Some(
                Self::target_at(view, target)
                    .and_then(|(at, _)| at)
                    .unwrap_or(blip.position),
            ),
            None => Some(blip.position),
        }
    }

    // Markers --------------------------------------------------------------------------------

    /// A new marker of `resource`: its id.
    pub(crate) fn add_marker(&mut self, resource: &str, new: NewMarker) -> Result<u32, Problem> {
        if !new.valid() {
            return Err(Problem::State);
        }
        let own = self
            .markers
            .values()
            .filter(|marker| marker.resource == resource)
            .count();
        if self.markers.len() >= MAX_MARKERS || own >= MAX_PER_RESOURCE {
            return Err(Problem::Limit);
        }
        self.last_marker = self.last_marker.checked_add(1).ok_or(Problem::Limit)?;
        let id = self.last_marker;
        let marker = Marker {
            resource: resource.to_owned(),
            shape: new.shape,
            position: new.position,
            radius: new.radius,
            height: new.height,
            rotation: new.rotation,
            colour: new.colour,
            alpha: new.alpha,
            trigger: new.trigger,
            audience: new.audience,
            bucket: new.bucket,
            inside: BTreeSet::new(),
        };
        self.markers.insert(id, marker);
        self.refresh_marker(id, false);
        Ok(id)
    }

    /// Change `resource`'s marker `id`. Who is inside is judged again at the next maintenance.
    pub(crate) fn set_marker(
        &mut self,
        resource: &str,
        id: u32,
        change: MarkerChange,
    ) -> Result<(), Problem> {
        let marker = self.own_marker(resource, id)?;
        let size = |value: f32| range::SIZE.contains(&value);
        let fits = match &change {
            MarkerChange::Position(position) => place(*position),
            MarkerChange::Radius(value) | MarkerChange::Height(value) => size(*value),
            MarkerChange::Rotation(rotation) => rotation.iter().all(|v| v.is_finite()),
            MarkerChange::Alpha(alpha) => range::ALPHA.contains(alpha),
            _ => true,
        };
        if !fits {
            return Err(Problem::State);
        }
        match change {
            MarkerChange::Position(position) => marker.position = position,
            MarkerChange::Radius(radius) => marker.radius = radius,
            MarkerChange::Height(height) => marker.height = height,
            MarkerChange::Rotation(rotation) => marker.rotation = rotation,
            MarkerChange::Colour(colour) => marker.colour = colour,
            MarkerChange::Alpha(alpha) => marker.alpha = alpha,
            MarkerChange::Audience(audience) => marker.audience = audience,
            MarkerChange::Bucket(bucket) => marker.bucket = bucket,
        }
        self.refresh_marker(id, true);
        Ok(())
    }

    /// Delete `resource`'s marker `id`; whether it was there. The players inside it leave it.
    pub(crate) fn remove_marker(&mut self, resource: &str, id: u32) -> bool {
        if self.own_marker(resource, id).is_err() {
            return false;
        }
        if let Some(marker) = self.markers.remove(&id) {
            for player in marker.inside {
                self.fired.push(Fired {
                    entered: false,
                    marker: id,
                    player,
                });
            }
        }
        self.refresh_marker(id, false);
        true
    }

    /// The players inside `resource`'s marker `id` now.
    pub(crate) fn marker_players(&self, resource: &str, id: u32) -> Option<Vec<PlayerId>> {
        self.marker_of(resource, id)
            .map(|marker| marker.inside.iter().copied().collect())
    }

    /// Where `target` is now, and its bucket; none when it is gone.
    pub(super) fn target_at(view: &dyn View, target: Target) -> Option<(Option<[f32; 3]>, u32)> {
        match target {
            Target::Player(player) => view.player(player).map(|seen| (seen.position, seen.bucket)),
            Target::Entity(entity) => view
                .entity(entity)
                .map(|(position, bucket)| (Some(position), bucket)),
        }
    }
}
