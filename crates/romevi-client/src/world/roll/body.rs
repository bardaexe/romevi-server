// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit dc54648c:
// `mods/sixm/src/tumble.rs` (`made`: the skeleton read under the pose's checks, the head by its
// tag, the floor under the body) and `mods/sixm/src/pose.rs` (`own_rig`: the local rig learned
// while nobody is near). Changed by the ROME VI contributors, 2026: through the framework's
// skeleton reads and `Game`; the roll's pose goes to the pose hooks as the local player's own
// target.

//! The local player's body for a roll: its skeleton read when a roll starts, its rig learned
//! beforehand, and each moment's pose handed to the pose hooks.

use std::sync::Arc;

use romevi_game::pose::bones::{self, Bones};
use romevi_game::pose::skeleton;
use romevi_game::pose::target::{Shown, Target};
use romevi_game::roll::limbs::Body;
use romevi_game::roll::torso::Placed;
use romevi_game::roll::{Posed, Remembered, Tumble};
use serde_json::Value;

use crate::game::Game;
use crate::game::local::Reading;

use super::game::{bone_in_world, ground_under, head_bone};

/// A roll's pose and the skeleton it is shown on.
pub(super) struct Rolled {
    pub(super) tumble: Tumble,
    pub(super) skeleton: u64,
    shared: usize,
    bones: Arc<Bones>,
}

/// The local player's skeleton and its rig's print and bone count.
struct Skeleton {
    skeleton: u64,
    print: u32,
    shape: skeleton::Shape,
    parents: Vec<Option<usize>>,
}

/// Whether the pose hooks are in place and at work (the server shares body poses).
pub(super) fn hooks_on() -> bool {
    romevi_game::pose::installed().is_some_and(|report| report.poses())
        && romevi_game::pose::enabled()
}

fn skeleton_of(game: &Game, ped: &Value) -> Option<Skeleton> {
    let image = game.image();
    let guid = u128::from_str_radix(ped.as_str()?, 16).ok()?;
    // SAFETY: the frame tick, inside the framework's script scope (`Game::new`'s promise); the
    // ped is the local player's, found this frame.
    let entity = unsafe { romevi_game::hooks::entity_address(image, guid) }?;
    // SAFETY: as above.
    let skeleton = unsafe { romevi_game::pose::skeleton_of(image, entity) }?;
    let shape = skeleton::shape(image, skeleton)?;
    let parents = skeleton::parents(image, skeleton, &shape)?;
    Some(Skeleton {
        skeleton,
        print: skeleton::print(&parents),
        shape,
        parents,
    })
}

/// Have the pose hooks learn the local player's rig, whoever is near: a roll needs to know
/// which bones the game animates.
pub(super) fn learn(game: &Game, ped: &Value) {
    if let Some(found) = skeleton_of(game, ped) {
        let rig = bones::of(found.print, found.shape.shared);
        bones::watch(std::collections::HashMap::from([(found.skeleton, rig)]));
    }
}

/// Where the game has the torso in the world, and the head over the floor.
fn placed(
    game: &Game,
    ped: &Value,
    reading: &Reading,
    torso: &romevi_game::roll::torso::Torso,
) -> Option<Placed> {
    let head = bone_in_world(game, ped, torso.head)?;
    let floor = ground_under(game, reading.position);
    Some(Placed {
        head,
        spine: bone_in_world(game, ped, torso.spine)?,
        guide: bone_in_world(game, ped, torso.guide)?,
        heading: reading.heading.to_radians(),
        head_over_floor: floor.map(|floor| head[2] - floor),
    })
}

/// A roll of the local player's body along `travel` radians from where they face; why not,
/// when it cannot roll now.
pub(super) fn begin(
    game: &Game,
    reading: &Reading,
    travel: f32,
    remembered: &mut Remembered,
) -> Result<Rolled, &'static str> {
    if !hooks_on() {
        return Err("pose hooks off");
    }
    let ped = &reading.ped;
    let found = skeleton_of(game, ped).ok_or("skeleton")?;
    let shared = found.shape.shared;
    let known = bones::of(found.print, shared);
    if !known.known() {
        return Err("learning rig");
    }
    let head = head_bone(game, ped)
        .filter(|&head| head < shared)
        .ok_or("head index")?;
    let read = skeleton::bones(game.image(), &found.shape).ok_or("skeleton")?;
    let body = Body {
        bones: &read,
        parents: &found.parents,
        known: &known,
    };
    let torso = body.torso(head)?;
    let placed = placed(game, ped, reading, &torso).ok_or("body direction")?;
    let tumble = Tumble::begin(&body, torso, &placed, (found.print, travel), remembered)?;
    Ok(Rolled {
        tumble,
        skeleton: found.skeleton,
        shared,
        bones: known,
    })
}

impl Rolled {
    /// What the local player's skeleton shows `t` seconds in; none once the roll is over.
    pub(super) fn target(&mut self, t: f32) -> Option<Target> {
        let posed: Posed = self.tumble.pose(t)?;
        Some(Target {
            shared: self.shared,
            bones: Arc::clone(&self.bones),
            shown: Shown::new(self.shared, posed.turns, [posed.place]),
            weight: posed.weight,
        })
    }
}
