// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Explosions, projectiles and fire (phase 3 of `docs/design/SERVER-AUTHORITY.md`): what a game
//! claims, as [`packet::ToServer`](crate::packet::ToServer) packets on `PUSH`.
//!
//! The game where something explodes, is launched or catches fire reports it; the server decides
//! with basic sanity checks and the resources' rules, orders every game in range to show it
//! (the orders `explosion`, `projectile` and `fire` on the push streams; a refusal is the order
//! `blastRefused` to the claimer), and computes the damage to players itself, from distance,
//! sending it as orders `damage`. A game never names an amount.
//!
//! The packets are small JSON documents with short fields; coordinates are metres in the world.

use serde::{Deserialize, Serialize};

fn one() -> f32 {
    1.0
}

fn is_one(scale: &f32) -> bool {
    *scale == 1.0
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// An explosion that went off in this game and was not the server's order (`blast.explosion`):
/// a grenade or rocket of the player's, a vehicle, the world, a legacy client script.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Explosion {
    /// The server's time of what the game was showing (as `fight.shot`): distances to players
    /// are judged where they were then, within the hit-rewind window.
    pub seen: u32,
    /// The explosion type (the script natives' `explosionType`).
    pub kind: u32,
    pub at: [f32; 3],
    /// The game's damage scale; the server takes at most 1 (a claim can soften its blast, never
    /// strengthen it).
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub scale: f32,
    /// The player's own explosion (their projectile, their vehicle, their weapon): they are
    /// blamed for its damage. Otherwise nobody is.
    #[serde(default)]
    pub own: bool,
    /// The weapon behind it, when known (a projectile's launcher or grenade); 0 otherwise.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub weapon: u32,
    /// The launch it ends ([`Launch::id`]): a projectile of this player's detonated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projectile: Option<u32>,
    /// The shared vehicle that exploded (its server id), when one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vehicle: Option<u64>,
}

/// A projectile this game's player launched (`blast.projectile`): a rocket, a grenade, a
/// thrown explosive. The others fly a copy; its detonation is an [`Explosion`] naming it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Launch {
    /// This game's number for the launch, new for each in a session.
    pub id: u32,
    pub weapon: u32,
    /// Where it was when the game saw it leave, and its velocity (metres a second).
    pub at: [f32; 3],
    pub velocity: [f32; 3],
}

/// What is burning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Burning {
    /// The ground, a fire in the world.
    #[default]
    World,
    /// A player's character (with [`Ignition::player`]).
    Player,
    /// A shared vehicle (with [`Ignition::vehicle`]).
    Vehicle,
    /// Anything else of this game's own: a car from traffic, an object, a pedestrian.
    Other,
}

/// A fire that started in this game and was not the server's order (`blast.fire`). Fire that
/// spreads from a fire every game already has is not reported: each game spreads its own.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ignition {
    pub at: [f32; 3],
    #[serde(default)]
    pub on: Burning,
    /// The player set alight (the server's id), when [`Burning::Player`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<u64>,
    /// The shared vehicle set alight, when [`Burning::Vehicle`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vehicle: Option<u64>,
    /// The player's own fire (a molotov, a flame weapon): they are blamed for its damage.
    #[serde(default)]
    pub own: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub weapon: u32,
}

/// Why the server did not take a claim; the code goes to the claimer (the order `blastRefused`)
/// and its telemetry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u32)]
pub enum Refusal {
    /// The claimer is not in the world (or, for a launch, dead).
    Claimer = 1,
    /// A place, velocity or scale that is not a finite number, or a place far from the claimer.
    Place = 2,
    /// A resource forbids this type, weapon or fire.
    Forbidden = 3,
    /// Inside a zone where resources forbid explosions, projectiles and fire.
    Zone = 4,
    /// A detonation of a launch the server does not have (never taken, or long gone).
    Projectile = 5,
    /// A detonation farther from its launch than the projectile could have flown.
    Flight = 6,
    /// A fire on a player who is not in the world, or not near it.
    Target = 7,
    /// A shared vehicle the server does not let this game explode or set alight.
    Vehicle = 8,
    /// Far from the claimer, with no shot, projectile, vehicle or earlier blast behind it.
    Cause = 9,
    /// More explosions and fires in a minute than the server's owner lets a game report.
    Budget = 10,
    /// A projectile the server has no round for.
    Rounds = 11,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::ToServer;

    #[test]
    fn claims_round_trip_and_stay_small() {
        let explosion = ToServer::Explosion(Explosion {
            seen: 1200,
            kind: 4,
            at: [10.0, -20.5, 31.0],
            scale: 1.0,
            own: true,
            weapon: 0x9C77_67FE,
            projectile: Some(3),
            vehicle: None,
        });
        let launch = ToServer::Projectile(Launch {
            id: 3,
            weapon: 0x9C77_67FE,
            at: [0.0, 0.0, 1.5],
            velocity: [0.0, 40.0, 2.0],
        });
        let fire = ToServer::Fire(Ignition {
            at: [1.0, 2.0, 3.0],
            on: Burning::Player,
            player: Some(2),
            vehicle: None,
            own: true,
            weapon: 0,
        });
        for packet in [explosion.clone(), launch, fire] {
            assert_eq!(ToServer::decode(&packet.encode().unwrap()).unwrap(), packet);
        }
        assert_eq!(
            String::from_utf8(explosion.encode().unwrap()).unwrap(),
            r#"{"t":"blast.explosion","seen":1200,"kind":4,"at":[10.0,-20.5,31.0],"own":true,"weapon":2625071102,"projectile":3}"#
        );
        // What is left out takes its default.
        assert_eq!(
            ToServer::decode(br#"{"t":"blast.fire","at":[1,2,3]}"#).unwrap(),
            ToServer::Fire(Ignition {
                at: [1.0, 2.0, 3.0],
                on: Burning::World,
                player: None,
                vehicle: None,
                own: false,
                weapon: 0,
            })
        );
        assert!(matches!(
            ToServer::decode(br#"{"t":"blast.explosion","seen":0,"kind":7,"at":[0,0,0]}"#),
            Ok(ToServer::Explosion(Explosion {
                scale: 1.0,
                own: false,
                ..
            }))
        ));
        // A field the server does not know is refused, as an unknown packet is.
        assert!(
            ToServer::decode(
                br#"{"t":"blast.explosion","seen":0,"kind":7,"at":[0,0,0],"damage":500}"#
            )
            .is_err()
        );
    }
}
