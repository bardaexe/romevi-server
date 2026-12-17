// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's orders to a player's game, and the game's answer: one definition for both sides.
//!
//! The server builds an [`Order`] wherever a rule decides one; the game matches on it. Each
//! variant carries a body of its own (`bodies`), the same fields both sides read. An order
//! travels on the push stream as the packet `ToClient::Order` (`{"t":"order","order":"spawn",
//! ...}`: its name and its body's fields). The game's answers are packets of their own: that it
//! carried out a spawn, `ToServer::Spawned` ([`Spawned`]); that it made a look,
//! `ToServer::LookMade`.
//!
//! What the server tells the resources' hooks is no order: those stay the server's own events.

mod bodies;
pub mod marks;
#[cfg(test)]
mod tests;

pub use bodies::{
    Appearances, Armour, Become, BlastRefused, Cause, Claim, Damage, Explosion, Fire, GiveWeapon,
    LookPreview, Looks, Pickup, Projectile, Proposal, Refused, Relationships, Seat, SeatOrder,
    Spawn, SpawnTaken, Spawned, StreetAnswer, Streets, Teleport, VehicleLooks,
};
pub use marks::{BlipDrop, BlipMove, BlipPut, MarkerDrop, MarkerPut, MarksClear};

use crate::features::Features;
use crate::shared_world::Environment;
use serde::{Deserialize, Serialize};

/// An order from the server to a player's game, named on the wire by its constant below.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "order", rename_all = "camelCase")]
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
    /// Become this person (protocol 20), and answer with the token.
    Look(Become),
    /// A person only this player sees, or none.
    LookPreview(LookPreview),
    /// What players are drawn as: all of them when the push stream opens, one when it changes.
    Looks(Looks),
    /// Make or replace these blips (protocol 20).
    BlipPut(BlipPut),
    /// Where these following blips' targets are.
    BlipMove(BlipMove),
    /// Remove these blips.
    BlipDrop(BlipDrop),
    /// Make or replace these markers.
    MarkerPut(MarkerPut),
    /// Remove these markers.
    MarkerDrop(MarkerDrop),
    /// Remove a resource's blips and markers, or every one.
    MarksClear(MarksClear),
    /// What shared vehicles look like: all of them when the push stream opens, one when it
    /// changes or goes.
    VehicleLooks(VehicleLooks),
}

/// [`Order::World`]'s name.
pub const WORLD: &str = "world";
/// [`Order::Features`]'s name.
pub const FEATURES: &str = "features";
/// [`Order::Spawn`]'s name.
pub const SPAWN: &str = "spawn";
/// [`Order::SpawnTaken`]'s name.
pub const SPAWN_TAKEN: &str = "spawnTaken";
/// [`Order::Teleport`]'s name.
pub const TELEPORT: &str = "teleport";
/// [`Order::GiveWeapon`]'s name.
pub const GIVE_WEAPON: &str = "giveWeapon";
/// [`Order::Armour`]'s name.
pub const ARMOUR: &str = "armour";
/// [`Order::Damage`]'s name.
pub const DAMAGE: &str = "damage";
/// [`Order::Refused`]'s name.
pub const REFUSED: &str = "refused";
/// [`Order::Explosion`]'s name.
pub const EXPLOSION: &str = "explosion";
/// [`Order::Projectile`]'s name.
pub const PROJECTILE: &str = "projectile";
/// [`Order::Fire`]'s name.
pub const FIRE: &str = "fire";
/// [`Order::BlastRefused`]'s name.
pub const BLAST_REFUSED: &str = "blastRefused";
/// [`Order::Proposal`]'s name.
pub const PROPOSAL: &str = "proposal";
/// [`Order::Seat`]'s name.
pub const SEAT: &str = "seat";
/// [`Order::SeatOrder`]'s name.
pub const SEAT_ORDER: &str = "seatOrder";
/// [`Order::Relationships`]'s name.
pub const RELATIONSHIPS: &str = "relationships";
/// [`Order::Pickup`]'s name.
pub const PICKUP: &str = "pickup";
/// [`Order::Streets`]'s name.
pub const STREETS: &str = "streets";
/// [`Order::StreetAnswer`]'s name.
pub const STREET_ANSWER: &str = "streetAnswer";
/// [`Order::Appearances`]'s name.
pub const APPEARANCES: &str = "appearances";
/// [`Order::Look`]'s name.
pub const LOOK: &str = "look";
/// [`Order::LookPreview`]'s name.
pub const LOOK_PREVIEW: &str = "lookPreview";
/// [`Order::Looks`]'s name.
pub const LOOKS: &str = "looks";
/// [`Order::BlipPut`]'s name.
pub const BLIP_PUT: &str = "blipPut";
/// [`Order::BlipMove`]'s name.
pub const BLIP_MOVE: &str = "blipMove";
/// [`Order::BlipDrop`]'s name.
pub const BLIP_DROP: &str = "blipDrop";
/// [`Order::MarkerPut`]'s name.
pub const MARKER_PUT: &str = "markerPut";
/// [`Order::MarkerDrop`]'s name.
pub const MARKER_DROP: &str = "markerDrop";
/// [`Order::MarksClear`]'s name.
pub const MARKS_CLEAR: &str = "marksClear";
/// [`Order::VehicleLooks`]'s name.
pub const VEHICLE_LOOKS: &str = "vehicleLooks";

/// Every order's name, in the order of [`Order`]'s variants.
pub const NAMES: [&str; 31] = [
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
    LOOK,
    LOOK_PREVIEW,
    LOOKS,
    BLIP_PUT,
    BLIP_MOVE,
    BLIP_DROP,
    MARKER_PUT,
    MARKER_DROP,
    MARKS_CLEAR,
    VEHICLE_LOOKS,
];

impl Order {
    /// The order's name, as the wire names it.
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
            Self::Look(_) => LOOK,
            Self::LookPreview(_) => LOOK_PREVIEW,
            Self::Looks(_) => LOOKS,
            Self::BlipPut(_) => BLIP_PUT,
            Self::BlipMove(_) => BLIP_MOVE,
            Self::BlipDrop(_) => BLIP_DROP,
            Self::MarkerPut(_) => MARKER_PUT,
            Self::MarkerDrop(_) => MARKER_DROP,
            Self::MarksClear(_) => MARKS_CLEAR,
            Self::VehicleLooks(_) => VEHICLE_LOOKS,
        }
    }
}
