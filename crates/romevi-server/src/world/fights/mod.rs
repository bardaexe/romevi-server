// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Fights between players: the server is the referee (protocol 14, phase 1 of
//! `docs/design/SERVER-AUTHORITY.md`).
//!
//! - **Health.** The server keeps every player's health ([`Standing`]). A game may report its
//!   player with less (its own world hurt them: a fall, drowning), but with more only as fast as
//!   [`REGEN_PER_SECOND`] allows, or all of it after a respawn. Others are shown the server's
//!   value. A resource sets it with `SetPlayerHealth` ([`Standing::set`]), and the games are
//!   ordered to show it like damage.
//! - **Armour.** The server keeps every player's armour too ([`Standing::armour`]): a resource
//!   sets it (`player:SetArmour`, [`Standing::set_armour`]), the server's damage lowers it, a
//!   death takes it, and a spawn keeps it. The game never reports armour (this build has no
//!   native that reads it), so the server's value is the only one: it goes to the player's game
//!   with every damage order, and again after each spawn.
//! - **Hits.** The shooter's game reports each shot (`fight.shot`) with what it hit. The server
//!   judges the hit against where the target was when the shooter saw it ([`History`]), looking
//!   back at most the hit-rewind window (`hit_rewind_ms`, [`DEFAULT_REWIND_MS`]): a shooter on a
//!   slow connection is not punished for it within that limit. The checks are basic sanity, not
//!   anti-cheat: the hit point is near the target then, the ray passes near the point, the shot
//!   leaves near the shooter, a blow lands within reach, and a game does not shoot faster than
//!   any weapon can (`ERROR rate` past [`MAX_SHOTS_PER_SECOND`]).
//! - **What fits the shooter** ([`bounds`]). A shot is with a weapon their game showed in their
//!   hand lately ([`Shown`]) and leaves near them; `shot_check` says whether one that does not is
//!   only logged. A resource says which weapons count, how fast and how far
//!   (`limits::WeaponLimits`), and the owner whether only those the server gave do
//!   (`weapons_from_game`).
//! - **Damage** comes from the server's weapon table ([`weapons`]), then the resources' rules
//!   ([`Rules`]: weapon damage, friendly fire between teams, defined weapons). The armour takes
//!   it first, until it is empty, and the rest comes off the health (`standing::split`); the server
//!   orders every game concerned to show it, and at zero health the player is dead. Whether the
//!   game shares a blow between armour and health the same way is not checked in the game yet.
//! - **Coming back** is `player:Spawn` only ([`Standing::respawn`]).
//!
//! The server keeps no wanted level: police are off in every game, and what stars mean is the
//! resources' business.
//!
//! Here: where a player was ([`History`]), their health and fight state ([`Standing`]), the
//! resources' rules ([`Rules`]), how a shot is judged ([`judge`]) and what the referee orders
//! games and tells resources (`orders`), the weapon in each player's hand ([`held`]); the weapon
//! table is [`weapons`].
pub(crate) mod aim;
pub(crate) mod bounds;
pub(crate) mod held;
mod history;
mod limits;
pub(crate) mod orders;
mod rays;
mod rules;
mod shot;
mod shown;
mod standing;
pub(crate) mod weapons;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod variant_tests;

pub(crate) use bounds::{HealthRules, SETTINGS, ShotRules, within_health};
pub(crate) use history::History;
pub(crate) use orders::{died, part};
pub(crate) use rays::Rays;
pub(crate) use rules::{Owners, Rules};
pub(crate) use shot::{Claim, Fighter, Refusal, Shot, distance, judge, rewound, strayed};
pub(crate) use shown::Shown;
pub(crate) use standing::{Dealt, Death, Standing, deal};

use std::time::Duration;

/// Damage points are a percent of a full health bar: this many take all of it.
pub(crate) const FULL_HEALTH_POINTS: f32 = 100.0;

/// After a resource sets a player's health, how long their game has to take it up: until then
/// its reports of life (sent before it had the order) do not change it.
pub(crate) const SET_GRACE: Duration = Duration::from_secs(2);
/// The hit-rewind window when `hit_rewind_ms` is not set, and the most it may be.
pub(crate) const DEFAULT_REWIND_MS: u32 = 200;
pub(crate) const MAX_REWIND_MS: u32 = 1000;
/// A hit point this near the target's place at the time counts (a body's reach from its root,
/// with room for the game's own interpolation).
pub(crate) const HIT_TOLERANCE: f32 = 2.5;
/// A shot leaves this near its shooter, or where they were within the rewind window (the camera
/// can be well behind the character).
pub(crate) const ORIGIN_SLACK: f32 = 10.0;
/// The same for a shooter in a vehicle: the seat is metres from its middle, and it moves on.
pub(crate) const RIDING_SLACK: f32 = 25.0;
/// A shot leaves this near its shooter as a rule: the muzzle, or the camera behind them. One
/// farther off, but within [`ORIGIN_SLACK`], is what `shot_check` looks at.
pub(crate) const NEAR_ORIGIN: f32 = 6.0;
/// The time a shooter's speed adds to where a shot may leave, in seconds: between two poses, with
/// room for one that came late.
pub(crate) const ORIGIN_SECONDS: f32 = 0.25;
/// The ray passes this near the point it hit.
pub(crate) const RAY_SLACK: f32 = 1.5;
/// No weapon reaches farther.
pub(crate) const MAX_RANGE: f32 = 1500.0;
/// A blow lands within this of its attacker.
pub(crate) const MELEE_REACH: f32 = 3.5;
/// Shots a second no weapon exceeds.
pub(crate) const MAX_SHOTS_PER_SECOND: u32 = 30;
/// A death within this long of a hit is that attacker's kill.
pub(crate) const KILL_CREDIT: Duration = Duration::from_secs(10);
/// The maximum health assumed until a game reports its own.
const DEFAULT_MAX_HEALTH: f32 = 200.0;
/// The most armour a player has, in the game's units (what `player:SetArmour` takes).
pub(crate) const MAX_ARMOUR: f32 = 100.0;
/// The most health may rise per second of server time without a respawn, in the game's units.
pub(crate) const REGEN_PER_SECOND: f32 = 5.0;
