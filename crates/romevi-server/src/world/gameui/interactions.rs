// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Interactions as the resources made them: what each is on, its options, and the changes
//! resources make to them. What a game is sent of them is `faces`, whether an option is for a
//! player `asking`, and a use of one `uses`.
use std::collections::{BTreeMap, BTreeSet};

use romevi_session::entity::Kind;
use romevi_session::gameui::{self as wire, Target};

use super::registry::{Refused, Registry};
use super::view::{Nearby, PlayerView, View, target_position};

/// The radius an option gets when its own is not a number, in metres.
const DEFAULT_RADIUS: f32 = 1.5;

/// The version of a face a game has to be sent again: no entry has it.
pub(super) const OUTDATED: u64 = 0;

/// The kinds `Interaction.CreateOnEvery` takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Every {
    Entity(Kind),
    Player,
}

/// What an interaction is on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum On {
    /// A place, a shared entity, a player, or a model: every object the games have of it, and
    /// every shared vehicle and ped of it.
    One(Target),
    /// Every shared entity of a kind, or every other player.
    Every { kind: Every, offset: [f32; 3] },
    /// A resource's area: shown wherever in it the player is. `at`: its middle.
    Area { at: [f32; 3] },
}

impl On {
    /// The offset of a shared entity's prompt when this interaction is on `entity` as one of
    /// many; none when it is not.
    pub(super) fn each(&self, entity: &Nearby) -> Option<[f32; 3]> {
        match *self {
            On::Every {
                kind: Every::Entity(kind),
                offset,
            } => (entity.kind == kind).then_some(offset),
            On::One(Target::Model { model, offset }) => {
                // The games find the objects of a model themselves.
                (entity.model == model && entity.kind != Kind::Object).then_some(offset)
            }
            _ => None,
        }
    }

    /// Whether shared entities near a player have to be looked at for it.
    pub(super) fn looks_at_entities(&self) -> bool {
        matches!(
            self,
            On::Every {
                kind: Every::Entity(_),
                ..
            } | On::One(Target::Model { .. })
        )
    }
}

/// One option of an interaction, as a resource made it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    /// Its number in its interaction, never given twice; [`FIRST`] for the first one made.
    pub key: u32,
    /// Its id, as the resource wrote it: for the log.
    pub name: String,
    pub label: String,
    /// What a greyed one says after its label, and the second line in the list; or empty.
    pub description: String,
    pub hold: u32,
    pub radius: f32,
    /// False: shown greyed, and no use of it counts.
    pub enabled: bool,
    /// Only these players see it; none: everyone.
    pub visible_to: Option<BTreeSet<u64>>,
    pub on_foot: bool,
    /// Whether it has a `canInteract`: the resource is asked.
    pub asks: bool,
}

/// The [`Choice::key`] of the first option an interaction was given.
pub(super) const FIRST: u32 = 1;

impl Choice {
    fn checked(mut self) -> Self {
        self.label = wire::clean(&self.label, wire::MAX_LABEL);
        self.description = wire::clean(&self.description, wire::MAX_ROW);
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

    /// Whether `player` is shown it, not counting its `canInteract` and the distance; one that is
    /// not `enabled` is shown greyed.
    pub(super) fn shown_to(&self, player: u64, seen: &PlayerView) -> bool {
        !(self.on_foot && seen.in_vehicle)
            && self
                .visible_to
                .as_ref()
                .is_none_or(|to| to.contains(&player))
    }
}

/// What an interaction is, as a resource made it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spec {
    pub on: On,
    /// Its words as a whole, when a player has several options: the title where the game shows
    /// one, and the prompt that opens the list in a game that cannot show the options themselves.
    pub label: String,
    /// Whether its resource wrote `label`: the words everyone gets are no title.
    pub titled: bool,
    pub options: Vec<Choice>,
    pub enabled: bool,
    /// Only these players see it; none: everyone.
    pub visible_to: Option<BTreeSet<u64>>,
    /// Only players in this routing bucket see it; none: every bucket.
    pub bucket: Option<u32>,
    pub facing: bool,
}

impl Spec {
    /// The spec with its words cleaned and its numbers in their ranges.
    pub(crate) fn checked(mut self) -> Self {
        self.label = wire::clean(&self.label, wire::MAX_LABEL);
        self.options = self.options.into_iter().map(Choice::checked).collect();
        self
    }

    pub(super) fn option(&self, key: u32) -> Option<&Choice> {
        self.options.iter().find(|option| option.key == key)
    }

    /// How far its widest option reaches, in metres.
    pub(super) fn reach(&self) -> f32 {
        self.options
            .iter()
            .fold(0.0, |widest, option| widest.max(option.radius))
    }
}

pub(super) struct Entry {
    pub(super) resource: String,
    pub(super) spec: Spec,
    /// Per player: enabled or not, over `spec.enabled`.
    pub(super) overrides: BTreeMap<u64, bool>,
    /// Per player: other words, over the prompt's own.
    pub(super) labels: BTreeMap<u64, String>,
    /// For one in an area: the players in it.
    pub(super) inside: BTreeSet<u64>,
    /// The options whose `canInteract` failed, which the log was told.
    pub(super) failed: BTreeSet<u32>,
    /// Counts every change, so a game is sent it again.
    pub(super) version: u64,
}

impl Entry {
    /// Whether `player` may see it at all: not counting where it is and its options.
    pub(super) fn open_to(&self, player: u64, seen: &PlayerView) -> bool {
        let enabled = self.overrides.get(&player).copied();
        enabled.unwrap_or(self.spec.enabled)
            && seen.spawned
            && seen.alive
            && self
                .spec
                .visible_to
                .as_ref()
                .is_none_or(|to| to.contains(&player))
            && self.spec.bucket.is_none_or(|b| b == seen.bucket)
    }
}

impl Registry {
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
                labels: BTreeMap::new(),
                inside: BTreeSet::new(),
                failed: BTreeSet::new(),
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

    /// Interaction `id`, when it is `resource`'s.
    fn owned(&mut self, resource: &str, id: u32) -> Option<&mut Entry> {
        self.interactions
            .get_mut(&id)
            .filter(|entry| entry.resource == resource)
    }

    /// Change interaction `id` of `resource`; false when it is gone.
    pub(crate) fn update(&mut self, resource: &str, id: u32, spec: Spec) -> bool {
        let Some(entry) = self.owned(resource, id) else {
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
        let Some(entry) = self.owned(resource, id) else {
            return false;
        };
        match enabled {
            Some(enabled) => entry.overrides.insert(player, enabled),
            None => entry.overrides.remove(&player),
        };
        true
    }

    /// Give interaction `id` other words for one player (none: its own again).
    pub(crate) fn label_for(
        &mut self,
        resource: &str,
        id: u32,
        player: u64,
        label: Option<&str>,
    ) -> bool {
        let Some(entry) = self.owned(resource, id) else {
            return false;
        };
        let label = label.map(|label| wire::clean(label, wire::MAX_LABEL));
        let before = match label.clone() {
            Some(label) => entry.labels.insert(player, label),
            None => entry.labels.remove(&player),
        };
        // Their game is sent it again, nobody else's.
        if before != label
            && let Some(state) = self.players.get_mut(&player)
        {
            for face in state.faces.values_mut() {
                if face.interaction == id {
                    face.version = OUTDATED;
                }
            }
        }
        true
    }

    /// `player` entered or left the area interaction `id` is in.
    pub(crate) fn in_area(&mut self, resource: &str, id: u32, player: u64, inside: bool) -> bool {
        let Some(entry) = self.owned(resource, id) else {
            return false;
        };
        if inside {
            entry.inside.insert(player);
        } else {
            entry.inside.remove(&player);
        }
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

    /// Where interaction `id` is now; none when its entity or player is not, and for one on many.
    pub(crate) fn position_of(&self, view: &dyn View, id: u32) -> Option<[f32; 3]> {
        match &self.interactions.get(&id)?.spec.on {
            On::One(target) => target_position(view, target),
            On::Area { at } => Some(*at),
            On::Every { .. } => None,
        }
    }
}
