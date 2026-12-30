// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the blips' and markers' rules are made of: the ranges a resource's values must be in,
//! who sees one, what a blip follows, the blips and markers as the server keeps them, and what a
//! resource asks and hears.

use std::collections::BTreeSet;

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use romevi_session::order::marks;

/// The farthest any coordinate of a blip or marker may be from the map's middle.
const MAP: f32 = 100_000.0;

/// The ranges of what a resource gives.
pub(crate) mod range {
    use std::ops::RangeInclusive;
    /// A blip's scale.
    pub const SCALE: RangeInclusive<f32> = 0.1..=10.0;
    /// An area blip's radius, in metres.
    pub const AREA: RangeInclusive<f32> = 1.0..=10_000.0;
    /// A marker's radius and height, in metres.
    pub const SIZE: RangeInclusive<f32> = 0.25..=100.0;
    /// A marker's alpha.
    pub const ALPHA: RangeInclusive<f32> = 0.0..=1.0;
}

/// Whether `label` is a blip's name: 1 to [`marks::MAX_LABEL`] bytes, no control characters.
pub(crate) fn label(label: &str) -> bool {
    !label.is_empty() && label.len() <= marks::MAX_LABEL && !label.chars().any(char::is_control)
}

/// Whether `position` is a place: finite and on the map.
pub(crate) fn place(position: [f32; 3]) -> bool {
    position.iter().all(|v| v.is_finite() && v.abs() <= MAP)
}

pub(super) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>()
        .sqrt()
}

/// Who sees a blip or a marker, routing buckets aside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Audience {
    Everyone,
    Players(BTreeSet<PlayerId>),
}

impl Audience {
    pub(super) fn has(&self, player: PlayerId) -> bool {
        match self {
            Audience::Everyone => true,
            Audience::Players(players) => players.contains(&player),
        }
    }
}

/// What a blip follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Player(PlayerId),
    Entity(EntityId),
}

/// Why the registry said no.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    /// No such blip or marker of this resource, or its target is gone.
    Gone,
    /// At the resource's or the server's limit.
    Limit,
    /// A value that is not one (off the map, out of range), or a change that does not fit (a
    /// radius for a blip that is not an area).
    State,
}

impl Problem {
    /// The word primitives give scripts' class files.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Problem::Gone => "gone",
            Problem::Limit => "limit",
            Problem::State => "state",
        }
    }
}

/// The marker shapes of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    Cylinder,
    Chevron,
    PinkCylinder,
}

impl Shape {
    pub(crate) const ALL: [Shape; 3] = [Shape::Cylinder, Shape::Chevron, Shape::PinkCylinder];

    /// The word scripts use for it.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Shape::Cylinder => "cylinder",
            Shape::Chevron => "chevron",
            Shape::PinkCylinder => "pink_cylinder",
        }
    }

    pub(crate) fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|shape| shape.word() == word)
    }

    /// Its number on the wire.
    pub(super) fn code(self) -> u8 {
        match self {
            Shape::Cylinder => marks::CYLINDER,
            Shape::Chevron => marks::CHEVRON,
            Shape::PinkCylinder => marks::PINK_CYLINDER,
        }
    }
}

/// A blip on the server.
#[derive(Clone, Debug)]
pub(crate) struct Blip {
    pub resource: String,
    /// Where it is; for one that follows, where its target was last seen.
    pub position: [f32; 3],
    pub target: Option<Target>,
    pub sprite: Option<u32>,
    pub scale: f32,
    pub radius: Option<f32>,
    pub flashing: bool,
    /// Its icon stays on the big map at every zoom.
    pub every_zoom: bool,
    /// Its name on the map; none: the name the game gives it.
    pub label: Option<String>,
    /// One of the game's named colours (the hash of its `color_*` name); none: its own.
    pub colour: Option<u32>,
    pub audience: Audience,
    pub bucket: Option<u32>,
    /// Where the games far from its target were last told it was, and when (`now` given).
    pub(super) told: Option<([f32; 3], std::time::Instant)>,
    /// When the games farther than [`super::MOVE_DISTANT`] from its target were last told.
    pub(super) told_distant: Option<std::time::Instant>,
    /// The games farther than [`super::MOVE_DISTANT`] that a move was held back from: each is
    /// told the place at its next turn, even when the target stopped since.
    pub(super) distant_behind: BTreeSet<PlayerId>,
    /// The bucket it was last seen in (a following blip's is its target's).
    pub(super) seen_in: Where,
}

/// A marker on the server.
#[derive(Clone, Debug)]
pub(crate) struct Marker {
    pub resource: String,
    pub shape: Shape,
    pub position: [f32; 3],
    pub radius: f32,
    pub height: f32,
    pub rotation: [f32; 3],
    /// One of the game's named colours: the hash of its `color_*` name.
    pub colour: u32,
    pub alpha: f32,
    /// False for a marker that is only drawn: nobody is ever inside.
    pub trigger: bool,
    pub audience: Audience,
    pub bucket: Option<u32>,
    /// The players inside it now.
    pub inside: BTreeSet<PlayerId>,
}

/// Where a blip or a marker is seen, by routing bucket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Where {
    Anywhere,
    Bucket(u32),
    /// Its target is gone.
    Nowhere,
}

impl Where {
    pub(super) fn admits(self, bucket: u32) -> bool {
        match self {
            Where::Anywhere => true,
            Where::Bucket(only) => only == bucket,
            Where::Nowhere => false,
        }
    }
}

/// What the registry needs of a player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seen {
    pub bucket: u32,
    /// Their position as the server has it, once their game sent one.
    pub position: Option<[f32; 3]>,
    /// Spawned and alive: only such a player is ever inside a marker.
    pub active: bool,
}

/// The world as the registry needs it.
pub(crate) trait View {
    /// The players on the server.
    fn players(&self) -> Vec<PlayerId>;
    /// A player on the server.
    fn player(&self, id: PlayerId) -> Option<Seen>;
    /// A shared entity: where it is and its routing bucket.
    fn entity(&self, id: EntityId) -> Option<([f32; 3], u32)>;
}

/// A new blip, as a resource asks for it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NewBlip {
    pub position: [f32; 3],
    pub target: Option<Target>,
    pub sprite: Option<u32>,
    pub scale: f32,
    pub radius: Option<f32>,
    pub flashing: bool,
    pub every_zoom: bool,
    pub label: Option<String>,
    pub colour: Option<u32>,
    pub audience: Audience,
    pub bucket: Option<u32>,
}

/// A change to a blip.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum BlipChange {
    /// Moves it; one that followed stops following.
    Position([f32; 3]),
    Target(Target),
    Sprite(Option<u32>),
    Scale(f32),
    /// An area's radius (refused for a blip that is not an area).
    Radius(f32),
    Flashing(bool),
    /// Its icon on the big map at every zoom, or as the game's plain style has it.
    EveryZoom(bool),
    /// Its name on the map, or none (the name the game gives it).
    Label(Option<String>),
    /// One of the game's named colours, or none (its own).
    Colour(Option<u32>),
    Audience(Audience),
    Bucket(Option<u32>),
}

/// A new marker, as a resource asks for it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NewMarker {
    pub shape: Shape,
    pub position: [f32; 3],
    pub radius: f32,
    pub height: f32,
    pub rotation: [f32; 3],
    pub colour: u32,
    pub alpha: f32,
    pub trigger: bool,
    pub audience: Audience,
    pub bucket: Option<u32>,
}

/// A change to a marker.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MarkerChange {
    Position([f32; 3]),
    Radius(f32),
    Height(f32),
    Rotation([f32; 3]),
    Colour(u32),
    Alpha(f32),
    Audience(Audience),
    Bucket(Option<u32>),
}

impl NewBlip {
    pub(super) fn valid(&self) -> bool {
        place(self.position)
            && range::SCALE.contains(&self.scale)
            && self
                .radius
                .is_none_or(|radius| range::AREA.contains(&radius))
            && self.label.as_deref().is_none_or(label)
    }
}

impl NewMarker {
    pub(super) fn valid(&self) -> bool {
        place(self.position)
            && range::SIZE.contains(&self.radius)
            && range::SIZE.contains(&self.height)
            && range::ALPHA.contains(&self.alpha)
            && self.rotation.iter().all(|v| v.is_finite())
    }
}

/// What the resource that made a marker hears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fired {
    /// Came inside (`Marker.OnEntered`), or went out (`Marker.OnLeft`).
    pub entered: bool,
    pub marker: u32,
    pub player: PlayerId,
}

impl Fired {
    /// The hook's id and its arguments, as `Runtime::fire` takes them.
    pub(crate) fn hook(&self) -> (&'static str, Vec<serde_json::Value>) {
        let hook = if self.entered {
            "Marker.OnEntered"
        } else {
            "Marker.OnLeft"
        };
        (
            hook,
            vec![
                serde_json::json!(self.marker),
                serde_json::json!(self.player.get()),
            ],
        )
    }
}
