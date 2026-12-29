// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Each order's name on the wire, and [`Order::name`].

use super::Order;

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
/// [`Order::TakeWeapon`]'s name.
pub const TAKE_WEAPON: &str = "takeWeapon";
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
/// [`Order::FireOut`]'s name.
pub const FIRE_OUT: &str = "fireOut";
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
/// [`Order::FlightRecord`]'s name.
pub const FLIGHT_RECORD: &str = "flightRecord";
/// [`Order::Phone`]'s name.
pub const PHONE: &str = "phone";
/// [`Order::PhonePicture`]'s name.
pub const PHONE_PICTURE: &str = "phonePicture";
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
/// [`Order::ParticlePlay`]'s name.
pub const PARTICLE_PLAY: &str = "particlePlay";
/// [`Order::ParticlesPut`]'s name.
pub const PARTICLES_PUT: &str = "particlesPut";
/// [`Order::ParticlesStop`]'s name.
pub const PARTICLES_STOP: &str = "particlesStop";
/// [`Order::VehicleLooks`]'s name.
pub const VEHICLE_LOOKS: &str = "vehicleLooks";
/// [`Order::VehicleParts`]'s name.
pub const VEHICLE_PARTS: &str = "vehicleParts";

/// [`Order::Animation`]'s name.
pub const ANIMATION: &str = "animation";
/// [`Order::InteriorSet`]'s name.
pub const INTERIOR_SET: &str = "interiorSet";
/// [`Order::Station`]'s name.
pub const STATION: &str = "station";
/// [`Order::PassThrough`]'s name.
pub const PASS_THROUGH: &str = "passThrough";
/// [`Order::WeaponAttachments`]'s name.
pub const WEAPON_ATTACHMENTS: &str = "weaponAttachments";
/// [`Order::SpawnHeld`]'s name.
pub const SPAWN_HELD: &str = "spawnHeld";
/// [`Order::AttributeRanks`]'s name.
pub const ATTRIBUTE_RANKS: &str = "attributeRanks";
/// [`Order::Carries`]'s name.
pub const CARRIES: &str = "carries";
/// [`Order::Spectate`]'s name.
pub const SPECTATE: &str = "spectate";

/// [`Order::Unlocks`]'s name.
pub const UNLOCKS: &str = "unlocks";
/// [`Order::Sits`]'s name.
pub const SITS: &str = "sits";

/// [`Order::Money`]'s name.
pub const MONEY: &str = "money";

/// [`Order::PhoneModels`]'s name.
pub const PHONE_MODELS: &str = "phoneModels";

/// [`Order::MapPart`]'s name.
pub const MAP_PART: &str = "mapPart";

/// [`Order::Spared`]'s name.
pub const SPARED: &str = "spared";

/// [`Order::MapBounds`]'s name.
pub const MAP_BOUNDS: &str = "mapBounds";

/// [`Order::PedLooks`]'s name.
pub const PED_LOOKS: &str = "pedLooks";
/// [`Order::PedFights`]'s name.
pub const PED_FIGHTS: &str = "pedFights";
/// [`Order::SceneryHide`]'s name.
pub const SCENERY_HIDE: &str = "sceneryHide";

/// [`Order::Photo`]'s name.
pub const PHOTO: &str = "photo";
/// [`Order::Record`]'s name.
pub const RECORD: &str = "record";
/// [`Order::RecordStop`]'s name.
pub const RECORD_STOP: &str = "recordStop";

/// [`Order::Tank`]'s name.
pub const TANK: &str = "tank";
/// [`Order::Condition`]'s name.
pub const CONDITION: &str = "condition";
/// [`Order::Fastened`]'s name.
pub const FASTENED: &str = "fastened";

/// [`Order::TextureReplacements`]'s name.
pub const TEXTURE_REPLACEMENTS: &str = "textureReplacements";

/// [`Order::MapObjects`]'s name.
pub const MAP_OBJECTS: &str = "mapObjects";

/// [`Order::VoiceEffects`]'s name.
pub const VOICE_EFFECTS: &str = "voiceEffects";

/// [`Order::Ammo`]'s name.
pub const AMMO: &str = "ammo";

/// [`Order::Model`]'s name.
pub const MODEL: &str = "model";

/// [`Order::WorldEvents`]'s name.
pub const WORLD_EVENTS: &str = "worldEvents";

/// [`Order::EventAnswer`]'s name.
pub const EVENT_ANSWER: &str = "eventAnswer";

/// [`Order::EventEnd`]'s name.
pub const EVENT_END: &str = "eventEnd";

/// [`Order::EventEntities`]'s name.
pub const EVENT_ENTITIES: &str = "eventEntities";

/// Every order's name, in the order of [`Order`]'s variants.
pub const NAMES: [&str; 73] = [
    WORLD,
    FEATURES,
    SPAWN,
    SPAWN_TAKEN,
    TELEPORT,
    GIVE_WEAPON,
    TAKE_WEAPON,
    ARMOUR,
    DAMAGE,
    REFUSED,
    EXPLOSION,
    PROJECTILE,
    FIRE,
    FIRE_OUT,
    BLAST_REFUSED,
    PROPOSAL,
    SEAT,
    SEAT_ORDER,
    RELATIONSHIPS,
    PICKUP,
    STREETS,
    STREET_ANSWER,
    APPEARANCES,
    FLIGHT_RECORD,
    PHONE,
    PHONE_PICTURE,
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
    VEHICLE_PARTS,
    ANIMATION,
    INTERIOR_SET,
    STATION,
    PASS_THROUGH,
    WEAPON_ATTACHMENTS,
    SPAWN_HELD,
    ATTRIBUTE_RANKS,
    CARRIES,
    SPECTATE,
    SITS,
    MONEY,
    PHONE_MODELS,
    MAP_PART,
    MAP_BOUNDS,
    SCENERY_HIDE,
    PHOTO,
    RECORD,
    RECORD_STOP,
    PED_LOOKS,
    PED_FIGHTS,
    CONDITION,
    TEXTURE_REPLACEMENTS,
    MAP_OBJECTS,
    VOICE_EFFECTS,
    FASTENED,
    AMMO,
    MODEL,
    PARTICLE_PLAY,
    PARTICLES_PUT,
    PARTICLES_STOP,
    UNLOCKS,
    WORLD_EVENTS,
    EVENT_ANSWER,
    EVENT_END,
    EVENT_ENTITIES,
    TANK,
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
            Self::TakeWeapon(_) => TAKE_WEAPON,
            Self::Armour(_) => ARMOUR,
            Self::Damage(_) => DAMAGE,
            Self::Refused(_) => REFUSED,
            Self::Explosion(_) => EXPLOSION,
            Self::Projectile(_) => PROJECTILE,
            Self::Fire(_) => FIRE,
            Self::FireOut(_) => FIRE_OUT,
            Self::BlastRefused(_) => BLAST_REFUSED,
            Self::Proposal(_) => PROPOSAL,
            Self::Seat(_) => SEAT,
            Self::SeatOrder(_) => SEAT_ORDER,
            Self::Relationships(_) => RELATIONSHIPS,
            Self::Pickup(_) => PICKUP,
            Self::Streets(_) => STREETS,
            Self::StreetAnswer(_) => STREET_ANSWER,
            Self::Appearances(_) => APPEARANCES,
            Self::FlightRecord(_) => FLIGHT_RECORD,
            Self::Phone(_) => PHONE,
            Self::PhonePicture(_) => PHONE_PICTURE,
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
            Self::VehicleParts(_) => VEHICLE_PARTS,
            Self::Animation(_) => ANIMATION,
            Self::InteriorSet(_) => INTERIOR_SET,
            Self::Station(_) => STATION,
            Self::PassThrough(_) => PASS_THROUGH,
            Self::WeaponAttachments(_) => WEAPON_ATTACHMENTS,
            Self::SpawnHeld(_) => SPAWN_HELD,
            Self::AttributeRanks(_) => ATTRIBUTE_RANKS,
            Self::Carries(_) => CARRIES,
            Self::Spectate(_) => SPECTATE,
            Self::Sits(_) => SITS,
            Self::Money(_) => MONEY,
            Self::PhoneModels(_) => PHONE_MODELS,
            Self::MapPart(_) => MAP_PART,
            Self::MapBounds(_) => MAP_BOUNDS,
            Self::SceneryHide(_) => SCENERY_HIDE,
            Self::Model(_) => MODEL,
            Self::Photo(_) => PHOTO,
            Self::Record(_) => RECORD,
            Self::RecordStop(_) => RECORD_STOP,
            Self::PedLooks(_) => PED_LOOKS,
            Self::PedFights(_) => PED_FIGHTS,
            Self::Condition(_) => CONDITION,
            Self::TextureReplacements(_) => TEXTURE_REPLACEMENTS,
            Self::MapObjects(_) => MAP_OBJECTS,
            Self::VoiceEffects(_) => VOICE_EFFECTS,
            Self::Fastened(_) => FASTENED,
            Self::Ammo(_) => AMMO,
            Self::Spared(_) => SPARED,
            Self::ParticlePlay(_) => PARTICLE_PLAY,
            Self::ParticlesPut(_) => PARTICLES_PUT,
            Self::ParticlesStop(_) => PARTICLES_STOP,
            Self::Unlocks(_) => UNLOCKS,
            Self::WorldEvents(_) => WORLD_EVENTS,
            Self::EventAnswer(_) => EVENT_ANSWER,
            Self::EventEnd(_) => EVENT_END,
            Self::EventEntities(_) => EVENT_ENTITIES,
            Self::Tank(_) => TANK,
        }
    }
}
