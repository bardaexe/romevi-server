// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world as the registry sees it: players' places, life and buckets, entities' places.
use romevi_session::gameui::Target;

/// A player as the registry needs them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlayerView {
    /// Where the server last had them; none before their first report.
    pub position: Option<[f32; 3]>,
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
    pub bucket: u32,
}

/// The world as the server has it now.
pub(crate) trait View {
    fn player(&self, id: u64) -> Option<PlayerView>;
    fn entity(&self, id: u32) -> Option<EntityView>;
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

/// Where a target is now.
pub(super) fn target_position(view: &dyn View, target: &Target) -> Option<[f32; 3]> {
    match *target {
        Target::Position(position) => Some(position),
        Target::Entity { id, offset } => view.entity(id).map(|e| plus(e.position, offset)),
        Target::Player { id, offset } => view
            .player(id)
            .and_then(|p| p.position)
            .map(|p| plus(p, offset)),
    }
}
