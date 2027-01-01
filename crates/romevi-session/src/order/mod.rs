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
#[cfg(test)]
mod capture_tests;
pub mod clear_zone;
#[cfg(test)]
mod clear_zone_tests;
#[cfg(test)]
mod event_tests;
#[cfg(test)]
mod fastened_tests;
#[cfg(test)]
mod fire_out_tests;
mod map_bounds;
#[cfg(test)]
mod map_bounds_tests;
pub mod marks;
mod names;
pub mod particles;
#[cfg(test)]
mod particles_tests;
#[cfg(test)]
mod ped_fights_tests;
#[cfg(test)]
mod tank_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod texture_tests;
#[cfg(test)]
mod unlocks_tests;
#[cfg(test)]
mod variant_tests;
#[cfg(test)]
mod vehicle_parts_tests;

pub use crate::radio::Station;
pub use crate::voice_effect::VoiceEffects;
pub use bodies::{
    ATTRIBUTES, Ammo, Animation, Appearances, Armour, AttributeRanks, Become, BlastRefused,
    Carries, Cause, Claim, Condition, Damage, EventAnswer, EventEnd, EventEntities, Explosion,
    Fastened, Fastening, Fire, FireOut, FlightRecord, GiveWeapon, InteriorSet, LookPreview, Looks,
    MAX_ATTRIBUTE_RANK, MAX_HELD_EVENTS, MAX_ITEM_UNLOCKS, MapObjects, MapPart, Money, PassThrough,
    PedFights, PedLooks, PhoneModels, Pickup, Projectile, Proposal, Refused, Relationships,
    SceneryHide, Seat, SeatOrder, Sits, Spared, Spawn, SpawnHeld, SpawnTaken, Spawned, Spectate,
    StreetAnswer, Streets, TakeWeapon, Tank, Teleport, TextureReplacement, TextureReplacements,
    Unlocks, VehicleLooks, VehicleParts, WeaponAttachments, WorldEvents,
};
pub use bodies::{MAX_TEXTURE_NAME, MAX_TEXTURE_REPLACEMENTS};
pub use clear_zone::{ClearZone, MAX_CLEAR_RADIUS, MAX_CLEAR_SIDE, MAX_CLEAR_ZONES};
pub use map_bounds::{MAX_MAP_BOUNDS, MapBounds, MapBox, is_box};
pub use marks::{BlipDrop, BlipMove, BlipPut, MarkerDrop, MarkerPut, MarksClear};
pub use names::*;
pub use particles::{ParticlePlay, ParticlesPut, ParticlesStop};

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
    /// Take a weapon out of the player's inventory (protocol 39).
    TakeWeapon(TakeWeapon),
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
    /// Put out what burns here: a resource's lasting fire ended.
    FireOut(FireOut),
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
    /// Write the flight recorder now.
    FlightRecord(FlightRecord),
    /// What the player's phone shows of the resources ([`crate::phone::Setup`]).
    Phone(crate::phone::Setup),
    /// A picture for the phone ([`crate::phone::Picture`]), before the setup that names it.
    PhonePicture(crate::phone::Picture),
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
    /// Everything fitted on shared vehicles, for a game that said it can fit it
    /// ([`crate::vehicle_parts`]): as each comes into its view, and when it changes.
    VehicleParts(VehicleParts),
    /// A player's ped plays a resource's animation, or stops it.
    Animation(Animation),
    /// An entity set of one of the game's interiors is on or off.
    InteriorSet(InteriorSet),
    /// The server's own radio station, or none on the air (protocol 20): when the push stream
    /// opens and when the owner changes it.
    Station(Station),
    /// Which other players this game's player passes through (protocol 21): when the player is
    /// spawned and when it changes.
    PassThrough(PassThrough),
    /// The attachments on players' weapons (protocol 21): all of them when the push stream
    /// opens, one player's when they change or the player leaves.
    WeaponAttachments(WeaponAttachments),
    /// Whether a resource holds this player's spawn (protocol 24): when it changes.
    SpawnHeld(SpawnHeld),
    /// The player's character attribute ranks the server keeps (protocol 27): at a join, after
    /// each spawn and skin, and when a resource changes one.
    AttributeRanks(AttributeRanks),
    /// Who carries whom (protocol 27): when the push stream opens and when it changes.
    Carries(Carries),
    /// A resource made the player a spectator, moved their feed, or let them go (protocol 27).
    Spectate(Spectate),
    /// Where players sit (protocol 27): all of them when the push stream opens, one player's
    /// when their sit starts or ends.
    Sits(Sits),
    /// The server's cash and bank for this player (protocol 27), which the game shows as its
    /// own money: when the push stream opens and whenever one of them changes, also after a
    /// change the game reported, made or refused.
    Money(Money),
    /// The phone each player takes out (protocol 27): every player's when the game says what
    /// its phone can do, one player's when it changes or the player leaves.
    PhoneModels(PhoneModels),
    /// A map part of the game's own world is shown, hidden or given back (protocol 27): when a
    /// resource changes it, when its last holder stops, and each held one when the player spawns.
    MapPart(MapPart),
    /// One of the game's own scenery objects is hidden or given back (protocol 27): when a
    /// resource changes it, when its last holder stops, and each hidden one when the player
    /// spawns.
    SceneryHide(SceneryHide),
    /// Take a photo of the game's frame and send it back (protocol 27, [`crate::photo`]).
    Photo(crate::photo::Ask),
    /// Record the player, once they allow it (protocol 42, [`crate::record`]).
    Record(crate::record::Ask),
    /// End a recording (protocol 42).
    RecordStop(crate::record::Stop),
    /// What shared peds are drawn as (protocol 28): all of them when the push stream opens, one
    /// when it changes or goes.
    PedLooks(PedLooks),
    /// How shared peds fight, and which of them fall now ([`crate::entity::PedSupport`]).
    PedFights(PedFights),
    /// Whether this player is invincible and frozen, as resources set it (protocol 28): when it
    /// changes, and when the push stream opens while either is on.
    Condition(Condition),
    /// A shared vehicle's tank holds this much from now on (protocol 42), for the
    /// game that simulates it: the server took no fill-up, or that game said more than it holds.
    Tank(Tank),
    /// Which of the game's textures show a streamed one instead (protocol 29): the whole map,
    /// when the push stream opens and when it changes.
    TextureReplacements(TextureReplacements),
    /// Give each of these objects of the map the state named (protocol 32): sent to the games
    /// near one when it changes, and to a game that comes near held ones. State 0 puts one back.
    MapObjects(MapObjects),
    /// Every voice effect resources defined (protocol 33, [`crate::voice_effect`]): when the push
    /// stream opens, and when one is defined, changed or removed.
    VoiceEffects(VoiceEffects),
    /// Who is fastened to what, as resources attached them (protocol 36): to every game when it
    /// changes, all of it when the push stream opens.
    Fastened(Fastened),
    /// The player's ammunition changes by the server's word (protocol 39): all of it when the push
    /// stream opens, then what resources give and take, and what the game may not keep.
    Ammo(Ammo),
    /// Say what a model is: its size and its bones (protocol 40, [`crate::model`]).
    Model(crate::model::Ask),
    /// Whom of those it is shown this game's player cannot hurt (protocol 42): when that changes.
    Spared(Spared),
    /// Play one of the game's particle effects once, at a place (protocol 42): sent to the games
    /// near it.
    ParticlePlay(ParticlePlay),
    /// Start these looped particle effects, or change how they are drawn (protocol 42): to a
    /// game as one comes near its player.
    ParticlesPut(ParticlesPut),
    /// Stop these looped particle effects (protocol 42): they ended, or left the game's reach.
    ParticlesStop(ParticlesStop),
    /// Every box resources' maps fill (protocol 42, [`MapBounds`]): to every game when one is
    /// set, cleared or given back, and to a game when its player spawns while any is kept.
    MapBounds(MapBounds),
    /// The single items resources opened or closed for this player (protocol 42): when the
    /// push stream opens and there are any, and when they change.
    Unlocks(Unlocks),
    /// Whether this game may host one of the game's own street events now, and which places are
    /// taken (protocol 42): when it changes.
    WorldEvents(WorldEvents),
    /// The answer to an event this game started (protocol 42).
    EventAnswer(EventAnswer),
    /// The server ends an event this game hosts (protocol 42).
    EventEnd(EventEnd),
    /// Which of an event's entities the server took (protocol 42).
    EventEntities(EventEntities),
}
