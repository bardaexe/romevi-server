// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shots and aiming as resources hear them: every shot the server takes of a player's own
//! (`Player.OnShot`, before it is judged), and the shared thing a player aims at
//! (`player:GetAimTarget`, `Player.OnAimingAt`), taken from their game's word (`fight.aim`) when
//! it is near and in their bucket. Pure: the world's rules (`rules/aim.rs`) call it.

use romevi_session::packet::Hit;
use romevi_session::resource::Event;
use serde_json::{Value, json};

use super::part;

/// The farthest a player's aim target may be from them, in metres: farther than any weapon
/// reaches (a claim past it is taken as aiming at nothing).
pub(crate) const MAX_AIM_DISTANCE: f32 = 300.0;
/// The event resources hear for a shot (`Player.OnShot`).
pub(crate) const PLAYER_SHOT: &str = "romevi:playerShot";
/// The event resources hear when what a player aims at changed (`Player.OnAimingAt`).
pub(crate) const PLAYER_AIMING_AT: &str = "romevi:playerAimingAt";

/// Where a player or a target is: its routing bucket and place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub(crate) bucket: u32,
    pub(crate) at: [f32; 3],
}

/// The aim target taken from a game's `claim`: the claimed id when its target is found
/// (`target`), in the claimant's bucket and within [`MAX_AIM_DISTANCE`] of them; none otherwise.
pub(crate) fn taken(
    claim: Option<u64>,
    claimant: Option<Place>,
    target: Option<Place>,
) -> Option<u64> {
    let (claim, claimant, target) = (claim?, claimant?, target?);
    let near = distance(claimant.at, target.at) <= MAX_AIM_DISTANCE;
    (claimant.bucket == target.bucket && near).then_some(claim)
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>()
        .sqrt()
}

/// What `Player.OnShot` hears of a shot: the weapon, the ray, and what their game says it hit.
/// Nothing for a ray or a place that is not finite numbers.
pub(crate) fn shot_event(
    weapon: u32,
    (origin, direction): ([f32; 3], [f32; 3]),
    hit: Option<Hit>,
) -> Option<Event> {
    let finite = |place: [f32; 3]| place.iter().all(|value| value.is_finite());
    if !finite(origin) || !finite(direction) || !hit.is_none_or(|hit| finite(hit.point)) {
        return None;
    }
    let shot = json!({
        "weapon": weapon,
        "hit": hit.is_some(),
        "origin": origin,
        "direction": direction,
        "target": hit.map(|hit| hit.target),
        "position": hit.map(|hit| hit.point),
        "bone": hit.map_or(0, |hit| hit.bone),
        "part": hit.map_or(Value::Null, |hit| part(hit.bone)),
    });
    Event::new(PLAYER_SHOT, vec![shot]).ok()
}

/// What `Player.OnAimingAt` hears: `player` aims at `target` now, at `previous` before.
pub(crate) fn aiming_event(
    player: u64,
    target: Option<u64>,
    previous: Option<u64>,
) -> Option<Event> {
    Event::new(
        PLAYER_AIMING_AT,
        vec![json!(player), json!(target), json!(previous)],
    )
    .ok()
}
