// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Explosions, projectiles and fire: the server decides (phase 3 of
//! `docs/design/SERVER-AUTHORITY.md`). Here: the resources' rules (`rules`), the server's book
//! (`book`), how claims are judged (`claims`), the explosion types ([`kinds`]) and what is
//! ordered and told (`orders`); the `World` methods are `world::rules::blasts`.
//!
//! - **Explosions.** The game where something explodes (a grenade, a rocket, a vehicle, the
//!   world, a legacy client script) claims it (`blast.explosion`). The server takes it with basic
//!   sanity checks and the resources' rules, orders every other game within
//!   [`EXPLOSION_RANGE`] to show it, and computes the damage to each player from their distance
//!   to it ([`kinds`]), judged where they were when the claimer saw it (the hit-rewind window).
//!   Walls do not count. The damage goes out as phase 1's orders `damage`.
//! - **Projectiles.** The launch is claimed (`blast.projectile`: weapon, place, velocity); the
//!   games near its path are told and fly a copy. The thrower's game flies the real one, and its
//!   detonation is an explosion claim naming the launch: the server's point is where it went off
//!   in every game.
//! - **Fire.** A fire a game started is claimed (`blast.fire`); the server orders it to the
//!   games in range, and each game spreads its own. The server keeps each fire for
//!   [`FIRE_LIFE`]: a player who comes within [`FIRE_REACH`] catches fire, and a burning player
//!   loses [`BURN_PER_SECOND`] for [`BURN`], ordered as damage like any other. A game also says
//!   when its player starts and stops burning (`blast.burning`), which covers fire that spread
//!   there and the server never saw: they burn while it lasts.
//! - **Hooks.** A game says whether its hooks are on (`game.hooks`). Without them it cannot
//!   withhold its own fire damage to its player, so the server takes none of its burn damage
//!   from them (explosions it shows without hooks do no damage there, so theirs stays).
//! - **Shared vehicles.** A claim may name one; only the game that simulates it may, and an
//!   explosion of one wrecks it (`romevi:vehicleDestroyed`). Its health is its game's.
//! - **Rules** ([`Rules`]): explosion types, projectile weapons and fire allowed or not, each
//!   type's damage and radius, and zones where none of them is taken. Friendly fire off spares
//!   teammates.
//!
//! Everything here is within one routing bucket (`world::buckets`): a claim's, its claimer's; a
//! resource's explosion or fire, its owner's (bucket 0 without one). Only the games of that
//! bucket are ordered, hurt or set alight, and a player who changes bucket stops burning.
//!
//! - **Causes** ([`causes`]). An explosion or a fire a game reports is near its player, or has a
//!   cause the server knows of: the end of their projectile, one of their shots, a vehicle their
//!   game simulates, or a blast before it. One without, and one past the owner's number a
//!   minute, is logged or refused (`blast_claim_check`).
//!
//! Basic sanity only, as for hits: places are finite and near the claimer, a detonation is no
//! farther from its launch than the projectile could fly, at most [`MAX_CLAIMS_PER_SECOND`]
//! claims a second (past it, `ERROR rate`).
mod book;
pub(crate) mod causes;
mod claims;
pub(crate) mod kinds;
pub(crate) mod lasting;
pub(crate) mod orders;
mod rules;
#[cfg(test)]
mod tests;

use std::time::Duration;

pub(crate) use book::Book;
pub(crate) use causes::{ClaimRules, SETTINGS};
pub(crate) use kinds::Kind;
pub(crate) use rules::Rules;

/// Claims a game may make in a second, all kinds together.
pub(crate) const MAX_CLAIMS_PER_SECOND: u32 = 20;
/// A claimed explosion or fire is this near its claimer (no weapon reaches farther).
pub(crate) const CLAIM_REACH: f32 = crate::world::fights::MAX_RANGE;
/// A launch leaves this near its claimer (the player may be in a fast vehicle).
pub(crate) const LAUNCH_SLACK: f32 = 25.0;
/// No projectile flies faster, in metres a second.
pub(crate) const MAX_PROJECTILE_SPEED: f32 = 500.0;
/// The speed a detonation's distance from its launch is judged by, at least: a grenade bounces
/// and a rocket speeds up after it leaves.
const MIN_FLIGHT_SPEED: f32 = 60.0;
/// Metres a detonation may be beyond the farthest the projectile could have flown.
const FLIGHT_SLACK: f32 = 30.0;
/// How long a launch waits for its detonation.
pub(crate) const FLIGHT_LIFE: Duration = Duration::from_secs(30);
/// Launches in flight a player may have; the oldest goes first.
const FLIGHTS_PER_PLAYER: usize = 32;
/// Games this near an explosion are ordered to show it.
pub(crate) const EXPLOSION_RANGE: f32 = 400.0;
/// Games this near a projectile's path (its first seconds) are told of its launch.
pub(crate) const PROJECTILE_RANGE: f32 = 300.0;
/// The seconds of a projectile's path that count for [`PROJECTILE_RANGE`].
const PATH_SECONDS: f32 = 5.0;
/// Games this near a fire are ordered to show it.
pub(crate) const FIRE_RANGE: f32 = 250.0;
/// A player this near a fire (on the ground) catches it...
pub(crate) const FIRE_REACH: f32 = 3.5;
/// ...and this near in height.
const FIRE_HEIGHT: f32 = 3.0;
/// How long the server keeps a fire.
pub(crate) const FIRE_LIFE: Duration = Duration::from_secs(20);
/// Fires the server keeps; the oldest goes first.
const MAX_FIRES: usize = 64;
/// The longest a resource's fire may last (`World.StartFire`'s `duration`), in seconds.
pub(crate) const MAX_FIRE_SECONDS: u32 = 600;
/// Lasting fires the server keeps at once, of every resource.
pub(crate) const MAX_LASTING_FIRES: usize = 32;
/// Lasting fires one resource keeps at once.
pub(crate) const MAX_LASTING_FIRES_PER_RESOURCE: usize = 16;
/// A game near a lasting fire is ordered to light it again this long after the last time. How
/// long a script fire burns in the game by itself is not known yet (to be checked in the game):
/// this is [`FIRE_LIFE`], and an order where the fire still burns starts nothing (the game
/// checks), so a shorter time costs only orders.
pub(crate) const RELIGHT_EVERY: Duration = FIRE_LIFE;
/// A lasting fire that ends is put out this far round its place: as far as the game's fire is
/// taken to spread from it (the game's own `SPREAD_REACH`).
pub(crate) const FIRE_OUT_REACH: f32 = 10.0;
/// The nearest and farthest `World.StopFiresNear` puts fires out, in metres.
pub(crate) const MIN_FIRE_OUT_RADIUS: f32 = 0.5;
pub(crate) const MAX_FIRE_OUT_RADIUS: f32 = 100.0;
/// How long a player burns.
pub(crate) const BURN: Duration = Duration::from_secs(6);
/// What burning takes, in points of a 100-point bar a second.
pub(crate) const BURN_PER_SECOND: f32 = 12.0;
/// Burn damage is ordered in steps of at least this many points (and when the burn ends).
pub(crate) const BURN_STEP: f32 = 5.0;
/// The longest gap between two of a player's syncs that burns them (a game that stops syncing
/// does not take the time it was away at once).
const BURN_GAP: Duration = Duration::from_millis(500);
/// A fire claimed on a player is this near them.
pub(crate) const TARGET_REACH: f32 = 6.0;
/// The largest scale a claim is taken at.
pub(crate) const MAX_CLAIM_SCALE: f32 = 1.0;

pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    crate::world::entities::distance(a, b)
}

fn finite(v: [f32; 3]) -> bool {
    v.iter().all(|c| c.is_finite())
}

/// How far `point` is from the path a projectile takes in its first [`PATH_SECONDS`].
pub(crate) fn path_distance(point: [f32; 3], from: [f32; 3], velocity: [f32; 3]) -> f32 {
    let path: [f32; 3] = std::array::from_fn(|i| velocity[i] * PATH_SECONDS);
    let length2: f32 = path.iter().map(|c| c * c).sum();
    if !length2.is_finite() || length2 < 1e-6 {
        return distance(point, from);
    }
    let along: f32 = (0..3).map(|i| (point[i] - from[i]) * path[i]).sum::<f32>() / length2;
    let share = along.clamp(0.0, 1.0);
    distance(point, std::array::from_fn(|i| from[i] + path[i] * share))
}
