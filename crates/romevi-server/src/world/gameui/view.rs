// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world as the registry sees it: players' places, life and buckets, entities' places.
use romevi_session::entity::Kind;
use romevi_session::gameui::Target;

/// A player as the registry needs them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlayerView {
    /// Where the server last had them; none before their first report.
    pub position: Option<[f32; 3]>,
    /// Where they face, in degrees.
    pub heading: f32,
    pub alive: bool,
    /// Their game confirmed a spawn and they were not taken out since.
    pub spawned: bool,
    pub bucket: u32,
    pub in_vehicle: bool,
}

/// A shared entity as the registry needs it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EntityView {
    pub position: [f32; 3],
    /// Degrees: pitch, roll and yaw (`romevi_session::entity::Body::rotation`).
    pub rotation: [f32; 3],
    pub bucket: u32,
}

/// A shared entity somewhere near a player, for the interactions on every one of a kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Nearby {
    pub id: u32,
    pub kind: Kind,
    pub model: u64,
    pub seen: EntityView,
}

/// The world as the server has it now.
pub(crate) trait View {
    fn player(&self, id: u64) -> Option<PlayerView>;
    fn entity(&self, id: u32) -> Option<EntityView>;
    /// The shared entities in `bucket` whose place is within `radius` of `at`.
    fn near(&self, at: [f32; 3], radius: f32, bucket: u32) -> Vec<Nearby>;
    /// Every player connected.
    fn players(&self) -> Vec<u64>;
}

pub(super) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let difference = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    difference
        .iter()
        .map(|axis| axis * axis)
        .sum::<f32>()
        .sqrt()
}

pub(super) fn plus(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// `v` turned `degrees` in the plane of its axes `a` and `b`, from `a` to `b`.
fn turned_in(mut v: [f32; 3], (a, b): (usize, usize), degrees: f32) -> [f32; 3] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    (v[a], v[b]) = (v[a] * cos - v[b] * sin, v[a] * sin + v[b] * cos);
    v
}

/// `offset` in the frame of something turned `rotation` (pitch, roll, yaw), along the world's
/// axes: rolled first, then pitched, then yawed, as rotation order 2.
pub(super) fn turned(offset: [f32; 3], [pitch, roll, yaw]: [f32; 3]) -> [f32; 3] {
    const X: usize = 0;
    const Y: usize = 1;
    const Z: usize = 2;
    let rolled = turned_in(offset, (Z, X), roll);
    let pitched = turned_in(rolled, (Y, Z), pitch);
    turned_in(pitched, (X, Y), yaw)
}

/// Where a target is now; none for a model's, whose objects only the games know.
pub(super) fn target_position(view: &dyn View, target: &Target) -> Option<[f32; 3]> {
    match *target {
        Target::Position(position) => Some(position),
        Target::Entity { id, offset } => view.entity(id).map(|e| on_entity(&e, offset)),
        Target::Player { id, offset } => view.player(id).and_then(|p| on_player(&p, offset)),
        Target::Model { .. } => None,
    }
}

/// `offset` on an entity, in the world.
pub(super) fn on_entity(entity: &EntityView, offset: [f32; 3]) -> [f32; 3] {
    plus(entity.position, turned(offset, entity.rotation))
}

/// `offset` on a player, in the world; none before their first report.
pub(super) fn on_player(player: &PlayerView, offset: [f32; 3]) -> Option<[f32; 3]> {
    Some(plus(
        player.position?,
        turned(offset, [0.0, 0.0, player.heading]),
    ))
}
