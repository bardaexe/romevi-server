// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's orders to a player's game, and the game's answer: one definition for both sides.
//!
//! The server builds an [`Order`] wherever a rule decides one; the game matches on it. Each
//! variant carries a body of its own ([`bodies`]), the same fields both sides read. Today an
//! order travels on the push stream as a named event ([`Order::to_event`], read back with
//! [`Order::from_event`]), with the names and JSON the protocol has always used. The game's one
//! answer, that it carried out a spawn, is [`Spawned`].
//!
//! Script-facing events are not orders: what the server tells the resources' hooks, and the
//! names of the framework's in-game functions, stay events.

mod bodies;
mod event;
#[cfg(test)]
mod tests;

pub use bodies::{
    Appearances, Armour, BlastRefused, Cause, Claim, Damage, Explosion, Fire, GiveWeapon, Pickup,
    Projectile, Proposal, Refused, Relationships, Seat, SeatOrder, Spawn, SpawnTaken, Spawned,
    StreetAnswer, Streets, Teleport,
};

use crate::features::Features;
use crate::shared_world::Environment;

/// An order from the server to a player's game.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// The world's clock, weather, population and telemetry for the player's routing bucket:
    /// when the push stream opens, every minute, and when they change.
    World(Environment),
    /// What exists in the game (the map, the places, activities, street events): sent beside
    /// [`Order::World`].
    Features(Features),
    /// Put the player at a place and answer with the spawn's token ([`Spawned`]).
    Spawn(Spawn),
    /// The server took the game's answer to a spawn: the player is shown to others now.
    SpawnTaken(SpawnTaken),
    /// A resource moved the player.
    Teleport(Teleport),
    /// Give the player a weapon and put it in hand.
    GiveWeapon(GiveWeapon),
    /// Set the player's armour.
    Armour(Armour),
    /// A player's or a shared ped's health is now this, and whether it died.
    Damage(Damage),
    /// A hit the server did not take, to the shooter's game.
    Refused(Refused),
    /// Show this explosion.
    Explosion(Explosion),
    /// Fly a copy of this launch.
    Projectile(Projectile),
    /// Start this fire.
    Fire(Fire),
    /// An explosion, launch or fire the game claimed that the server did not take.
    BlastRefused(BlastRefused),
    /// The answer to a car the game proposed for the shared world.
    Proposal(Proposal),
    /// The answer to a seat the player asked for.
    Seat(Seat),
    /// A resource seated the player, or took them out.
    SeatOrder(SeatOrder),
    /// The relationship groups and how each feels about another.
    Relationships(Relationships),
    /// The answer to a pickup the player claimed.
    Pickup(Pickup),
    /// The cells of the shared streets the game's population fills, and the limits.
    Streets(Streets),
    /// Which of the pedestrians and cars the game proposed for the streets were taken.
    StreetAnswer(StreetAnswer),
    /// How the streets' own the game asked about look.
    Appearances(Appearances),
}

/// `romevi:world`.
pub const WORLD: &str = crate::shared_world::WORLD;
/// `romevi:features`.
pub const FEATURES: &str = crate::features::EVENT;
/// `romevi:spawn`.
pub const SPAWN: &str = "romevi:spawn";
/// `romevi:playerSpawned`: the same name is what the server tells the resources of a spawn.
pub const SPAWN_TAKEN: &str = "romevi:playerSpawned";
/// `romevi:teleport`.
pub const TELEPORT: &str = "romevi:teleport";
/// `romevi:giveWeapon`.
pub const GIVE_WEAPON: &str = "romevi:giveWeapon";
/// `romevi:armour`.
pub const ARMOUR: &str = "romevi:armour";
/// `romevi:damage`.
pub const DAMAGE: &str = "romevi:damage";
/// `romevi:refused`.
pub const REFUSED: &str = "romevi:refused";
/// `romevi:explosion`: the same name is what the server tells the resources of one.
pub const EXPLOSION: &str = "romevi:explosion";
/// `romevi:projectile`: the same name is what the server tells the resources of one.
pub const PROJECTILE: &str = "romevi:projectile";
/// `romevi:fire`: the same name is what the server tells the resources of one.
pub const FIRE: &str = "romevi:fire";
/// `romevi:blastRefused`.
pub const BLAST_REFUSED: &str = "romevi:blastRefused";
/// `romevi:proposal`.
pub const PROPOSAL: &str = "romevi:proposal";
/// `romevi:seat`.
pub const SEAT: &str = "romevi:seat";
/// `romevi:seatOrder`.
pub const SEAT_ORDER: &str = "romevi:seatOrder";
/// `romevi:relationships`.
pub const RELATIONSHIPS: &str = "romevi:relationships";
/// `romevi:pickup`.
pub const PICKUP: &str = "romevi:pickup";
/// `romevi:streets`.
pub const STREETS: &str = "romevi:streets";
/// `romevi:street`.
pub const STREET_ANSWER: &str = "romevi:street";
/// `romevi:appearance`.
pub const APPEARANCES: &str = "romevi:appearance";
/// `romevi:spawned`: the game's answer to a spawn.
pub const SPAWNED: &str = "romevi:spawned";

/// Every order's name, in the order of [`Order`]'s variants.
pub const NAMES: [&str; 21] = [
    WORLD,
    FEATURES,
    SPAWN,
    SPAWN_TAKEN,
    TELEPORT,
    GIVE_WEAPON,
    ARMOUR,
    DAMAGE,
    REFUSED,
    EXPLOSION,
    PROJECTILE,
    FIRE,
    BLAST_REFUSED,
    PROPOSAL,
    SEAT,
    SEAT_ORDER,
    RELATIONSHIPS,
    PICKUP,
    STREETS,
    STREET_ANSWER,
    APPEARANCES,
];

impl Order {
    /// The order's name, as its event is named.
    pub fn name(&self) -> &'static str {
        match self {
            Self::World(_) => WORLD,
            Self::Features(_) => FEATURES,
            Self::Spawn(_) => SPAWN,
            Self::SpawnTaken(_) => SPAWN_TAKEN,
            Self::Teleport(_) => TELEPORT,
            Self::GiveWeapon(_) => GIVE_WEAPON,
            Self::Armour(_) => ARMOUR,
            Self::Damage(_) => DAMAGE,
            Self::Refused(_) => REFUSED,
            Self::Explosion(_) => EXPLOSION,
            Self::Projectile(_) => PROJECTILE,
            Self::Fire(_) => FIRE,
            Self::BlastRefused(_) => BLAST_REFUSED,
            Self::Proposal(_) => PROPOSAL,
            Self::Seat(_) => SEAT,
            Self::SeatOrder(_) => SEAT_ORDER,
            Self::Relationships(_) => RELATIONSHIPS,
            Self::Pickup(_) => PICKUP,
            Self::Streets(_) => STREETS,
            Self::StreetAnswer(_) => STREET_ANSWER,
            Self::Appearances(_) => APPEARANCES,
        }
    }
}
