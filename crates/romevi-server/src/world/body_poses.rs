// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' body poses, passed from each player's game to the games near them
//! (`romevi_session::body_pose`). The server keeps each player's newest ([`board::Board`]) and
//! passes it on with a game's view, the nearest players most often ([`tiers`]). It never changes
//! a pose and never makes one: it checks it is one, and only passes on the poses of players the
//! game's view shows. The owner turns it off with `body_poses` and the clips with
//! `body_pose_clips` (`crate::world::features`).

pub(crate) mod board;
#[cfg(test)]
mod tests;
pub(crate) mod tiers;

use std::collections::BTreeSet;

use romevi_session::{PlayerId, Transform};

/// The other players a viewer is shown, each with how far they are, in metres: what a round of
/// poses ranks. Only the players of `shown` (those the viewer's view lists now) are taken: a
/// player the view leaves out, out of range or hidden, is never passed on. A viewer nowhere, or
/// a player with no pose, is left out too.
pub(crate) fn distances(
    at: Option<Transform>,
    others: &[(PlayerId, Option<Transform>)],
    shown: &BTreeSet<PlayerId>,
) -> Vec<(PlayerId, f32)> {
    let Some(at) = at else {
        return Vec::new();
    };
    let here = at.position();
    others
        .iter()
        .filter(|(id, _)| shown.contains(id))
        .filter_map(|(id, pose)| {
            let there = pose.as_ref()?.position();
            let squared: f32 = (0..3).map(|axis| (there[axis] - here[axis]).powi(2)).sum();
            Some((*id, squared.sqrt()))
        })
        .collect()
}
