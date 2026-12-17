// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Interactions: what a resource made, the checks of a use, and what each game is sent.
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::gameui::{self as wire, Support, Target};
use romevi_session::packet::ToClient;

use super::registry::{Fired, PlayerUi, Refused, Registry};
use super::view::{PlayerView, View, distance, target_position};
use super::{MIN_USE_GAP, STREAM_RADIUS, USE_SLACK};

/// The radius an interaction gets when its own is not a number, in metres.
const DEFAULT_RADIUS: f32 = 1.5;

/// What an interaction is, as a resource made it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spec {
    pub target: Target,
    pub label: String,
    pub hold: u32,
    pub radius: f32,
    pub enabled: bool,
    /// Only these players see it; none: everyone.
    pub visible_to: Option<BTreeSet<u64>>,
    /// Only players in this routing bucket see it; none: every bucket.
    pub bucket: Option<u32>,
    pub facing: bool,
    pub on_foot: bool,
}

impl Spec {
    /// The spec with its words cleaned and its numbers in their ranges.
    pub(crate) fn checked(mut self) -> Self {
        self.label = wire::clean(&self.label, wire::MAX_LABEL);
        self.hold = match self.hold {
            0 => 0,
            hold => hold.clamp(wire::MIN_HOLD, wire::MAX_HOLD),
        };
        self.radius = if self.radius.is_finite() {
            self.radius.clamp(wire::MIN_RADIUS, wire::MAX_RADIUS)
        } else {
            DEFAULT_RADIUS
        };
        self
    }
}

pub(super) struct Entry {
    pub(super) resource: String,
    pub(super) spec: Spec,
    /// Per player: enabled or not, over `spec.enabled`.
    pub(super) overrides: BTreeMap<u64, bool>,
    /// Counts every change, so a game is sent it again.
    pub(super) version: u64,
}

impl Registry {
    // --- Interactions ---------------------------------------------------------------------

    /// A new interaction of `resource`: its id, or `'limit'` past `limits` (the server's, the
    /// resource's).
    pub(crate) fn create(
        &mut self,
        resource: &str,
        spec: Spec,
        limits: (usize, usize),
    ) -> Result<u32, Refused> {
        let mine = self
            .interactions
            .values()
            .filter(|entry| entry.resource == resource)
            .count();
        if self.interactions.len() >= limits.0 || mine >= limits.1 {
            return Err("limit");
        }
        let id = loop {
            let id = self.next_id();
            if !self.interactions.contains_key(&id) {
                break id;
            }
        };
        self.interactions.insert(
            id,
            Entry {
                resource: resource.to_owned(),
                spec: spec.checked(),
                overrides: BTreeMap::new(),
                version: 1,
            },
        );
        Ok(id)
    }

    /// Whether interaction `id` is still there (and `resource`'s, when given).
    pub(crate) fn exists(&self, id: u32, resource: Option<&str>) -> bool {
        self.interactions
            .get(&id)
            .is_some_and(|entry| resource.is_none_or(|r| entry.resource == r))
    }

    /// Change interaction `id` of `resource`; false when it is gone.
    pub(crate) fn update(&mut self, resource: &str, id: u32, spec: Spec) -> bool {
        let Some(entry) = self
            .interactions
            .get_mut(&id)
            .filter(|entry| entry.resource == resource)
        else {
            return false;
        };
        let spec = spec.checked();
        if entry.spec != spec {
            entry.spec = spec;
            entry.version += 1;
        }
        true
    }

    /// Enable or disable interaction `id` for one player (none: their override goes).
    pub(crate) fn enable_for(
        &mut self,
        resource: &str,
        id: u32,
        player: u64,
        enabled: Option<bool>,
    ) -> bool {
        let Some(entry) = self
            .interactions
            .get_mut(&id)
            .filter(|entry| entry.resource == resource)
        else {
            return false;
        };
        match enabled {
            Some(enabled) => entry.overrides.insert(player, enabled),
            None => entry.overrides.remove(&player),
        };
        true
    }

    /// Delete interaction `id` of `resource`.
    pub(crate) fn delete(&mut self, resource: &str, id: u32) -> bool {
        if !self.exists(id, Some(resource)) {
            return false;
        }
        self.interactions.remove(&id);
        true
    }

    /// Where interaction `id` is now; none when its entity or player is not.
    pub(crate) fn position_of(&self, view: &dyn View, id: u32) -> Option<[f32; 3]> {
        target_position(view, &self.interactions.get(&id)?.spec.target)
    }

    /// Whether `player` sees interaction `entry` (not counting distance).
    pub(super) fn shown_to(entry: &Entry, player: u64, seen: &PlayerView, view: &dyn View) -> bool {
        let spec = &entry.spec;
        let enabled = entry
            .overrides
            .get(&player)
            .copied()
            .unwrap_or(spec.enabled);
        let bucket = match spec.target {
            Target::Position(_) => Some(seen.bucket),
            Target::Entity { id, .. } => view.entity(id).map(|e| e.bucket),
            Target::Player { id, .. } => (id != player)
                .then(|| view.player(id).map(|p| p.bucket))
                .flatten(),
        };
        enabled
            && seen.spawned
            && seen.alive
            && !(spec.on_foot && seen.in_vehicle)
            && spec
                .visible_to
                .as_ref()
                .is_none_or(|to| to.contains(&player))
            && spec.bucket.is_none_or(|b| b == seen.bucket)
            && bucket == Some(seen.bucket)
    }

    /// The game of `player` used interaction `id`: whether it counts (and `OnUsed` is raised).
    pub(crate) fn used(&mut self, view: &dyn View, now: Instant, player: u64, id: u32) -> bool {
        let counts = (|| {
            let seen = view.player(player)?;
            let entry = self.interactions.get(&id)?;
            if !Self::shown_to(entry, player, &seen, view) {
                return None;
            }
            let at = target_position(view, &entry.spec.target)?;
            if distance(seen.position?, at) > entry.spec.radius + USE_SLACK {
                return None;
            }
            let gap = Duration::from_millis(u64::from(entry.spec.hold)).max(MIN_USE_GAP);
            let last = self
                .players
                .get(&player)
                .and_then(|state| state.uses.get(&id).copied());
            if last.is_some_and(|last| now.saturating_duration_since(last) < gap) {
                return None;
            }
            Some(())
        })()
        .is_some();
        if counts {
            self.player(player).uses.insert(id, now);
            self.fired.push(Fired::Used { id, player });
        } else {
            self.refused += 1;
        }
        counts
    }

    /// Send `player`'s game the interactions near them, nearest first, and take away the others.
    pub(super) fn stream(&mut self, view: &dyn View, player: u64, seen: &PlayerView) {
        let support = self
            .players
            .get(&player)
            .map_or(Support::ALL, PlayerUi::support);
        let mut wanted: Vec<(f32, u32)> = Vec::new();
        if support.interactions
            && let Some(position) = seen.position
        {
            for (id, entry) in &self.interactions {
                if !Self::shown_to(entry, player, seen, view) {
                    continue;
                }
                let Some(at) = target_position(view, &entry.spec.target) else {
                    continue;
                };
                let far = distance(position, at);
                if far <= STREAM_RADIUS {
                    wanted.push((far, *id));
                }
            }
        }
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        wanted.truncate(wire::MAX_SENT_INTERACTIONS);
        let wanted: BTreeMap<u32, u64> = wanted
            .into_iter()
            .filter_map(|(_, id)| Some((id, self.interactions.get(&id)?.version)))
            .collect();
        let sent = self
            .players
            .get(&player)
            .map(|s| s.sent.clone())
            .unwrap_or_default();
        let set: Vec<wire::Interaction> = wanted
            .iter()
            .filter(|(id, version)| sent.get(id) != Some(version))
            .filter_map(|(id, _)| {
                let entry = self.interactions.get(id)?;
                Some(wire::Interaction {
                    id: *id,
                    target: entry.spec.target,
                    label: entry.spec.label.clone(),
                    hold: entry.spec.hold,
                    radius: entry.spec.radius,
                    facing: entry.spec.facing,
                    on_foot: entry.spec.on_foot,
                })
            })
            .collect();
        let remove: Vec<u32> = sent
            .keys()
            .filter(|id| !wanted.contains_key(id))
            .copied()
            .collect();
        if set.is_empty() && remove.is_empty() {
            return;
        }
        self.player(player).sent = wanted;
        self.send(player, ToClient::UiInteractions { set, remove });
    }
}
