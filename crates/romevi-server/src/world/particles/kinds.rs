// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the particle effects' rules are made of: where an effect runs, a resource's asks, the
//! loops as the server keeps them, and the world as the rules see it.

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use romevi_session::order::particles::{Look, Looped, finite};

use super::{MAP, OFFSET};

/// Where a looped effect runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Place {
    At([f32; 3]),
    /// On a shared entity, this far from its middle.
    On(EntityId, [f32; 3]),
}

/// A one-shot effect, as a resource asks for it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OneShot {
    pub asset: u32,
    pub name: u32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub look: Look,
    /// Only games in this routing bucket; none: every bucket.
    pub bucket: Option<u32>,
}

/// A new looped effect, as a resource asks for it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NewLoop {
    pub asset: u32,
    pub name: u32,
    pub place: Place,
    pub rotation: [f32; 3],
    pub look: Look,
    /// At a place: only games in this routing bucket; none: every bucket. On an entity, its
    /// entity's bucket rules.
    pub bucket: Option<u32>,
}

/// A looped effect on the server.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Loop {
    pub resource: String,
    pub new: NewLoop,
}

/// A change to how a loop is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LookChange {
    Scale(f32),
    Alpha(f32),
    /// None: the effect's own colours.
    Tint(Option<[f32; 3]>),
}

/// Why a resource's ask was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    /// No such loop of this resource, or its entity is gone.
    Gone,
    /// At the resource's or the server's limit.
    Limit,
    /// A value that is not one: off the map, out of range.
    State,
}

impl Problem {
    /// The word primitives give the class file.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Problem::Gone => "gone",
            Problem::Limit => "limit",
            Problem::State => "state",
        }
    }
}

/// What the rules need of a player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seen {
    pub bucket: u32,
    /// Their position as the server has it, once their game sent one.
    pub position: Option<[f32; 3]>,
}

/// The world as the rules need it.
pub(crate) trait View {
    /// The players on the server.
    fn players(&self) -> Vec<PlayerId>;
    fn player(&self, id: PlayerId) -> Option<Seen>;
    /// A shared entity: where it is and its routing bucket.
    fn entity(&self, id: EntityId) -> Option<([f32; 3], u32)>;
}

/// Whether `position` is a place on the map.
pub(super) fn on_map(position: [f32; 3]) -> bool {
    finite(position) && position.iter().all(|value| value.abs() <= MAP)
}

impl OneShot {
    pub(super) fn valid(&self) -> bool {
        on_map(self.position) && finite(self.rotation) && self.look.check()
    }
}

impl NewLoop {
    pub(super) fn valid(&self) -> bool {
        let place = match self.place {
            Place::At(position) => on_map(position),
            Place::On(_, offset) => finite(offset) && offset.iter().all(|v| v.abs() <= OFFSET),
        };
        place && finite(self.rotation) && self.look.check()
    }

    /// Where it is now and the bucket it is seen in (none: every bucket); none when its entity
    /// is gone.
    pub(super) fn whereabouts(&self, view: &dyn View) -> Option<([f32; 3], Option<u32>)> {
        match self.place {
            Place::At(position) => Some((position, self.bucket)),
            Place::On(entity, _) => view
                .entity(entity)
                .map(|(position, bucket)| (position, Some(bucket))),
        }
    }

    /// As a game is given it.
    pub(super) fn wire(&self, id: u32) -> Looped {
        let (position, entity) = match self.place {
            Place::At(position) => (position, None),
            Place::On(entity, offset) => (offset, Some(entity.get())),
        };
        Looped {
            id,
            asset: self.asset,
            name: self.name,
            position,
            rotation: self.rotation,
            entity,
            look: self.look,
        }
    }
}

impl LookChange {
    /// `look` with the change; none when the new value is out of range.
    pub(super) fn applied(self, mut look: Look) -> Option<Look> {
        match self {
            LookChange::Scale(scale) => look.scale = scale,
            LookChange::Alpha(alpha) => look.alpha = alpha,
            LookChange::Tint(tint) => look.tint = tint,
        }
        look.check().then_some(look)
    }
}

/// How far apart two places are, in metres.
pub(super) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}
