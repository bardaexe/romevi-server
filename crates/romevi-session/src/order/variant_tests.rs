// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every variant of [`Order`] by its number, for the samples of `tests.rs`.

use super::{AttributeRanks, Cause, Order};
use serde_json::json;

/// How many variants [`Order`] has.
pub(super) const VARIANTS: usize = 74;

/// Every variant once: a new one does not compile until it has a sample (`tests.rs`).
pub(super) fn covered(order: &Order) -> usize {
    match order {
        Order::World(_) => 0,
        Order::Features(_) => 1,
        Order::Spawn(_) => 2,
        Order::SpawnTaken(_) => 3,
        Order::Teleport(_) => 4,
        Order::GiveWeapon(_) => 5,
        Order::Armour(_) => 6,
        Order::Damage(_) => 7,
        Order::Refused(_) => 8,
        Order::Explosion(_) => 9,
        Order::Projectile(_) => 10,
        Order::Fire(_) => 11,
        Order::BlastRefused(_) => 12,
        Order::Proposal(_) => 13,
        Order::Seat(_) => 14,
        Order::SeatOrder(_) => 15,
        Order::Relationships(_) => 16,
        Order::Pickup(_) => 17,
        Order::Streets(_) => 18,
        Order::StreetAnswer(_) => 19,
        Order::Appearances(_) => 20,
        Order::FlightRecord(_) => 21,
        Order::Phone(_) => 22,
        Order::PhonePicture(_) => 23,
        Order::Look(_) => 24,
        Order::LookPreview(_) => 25,
        Order::Looks(_) => 26,
        Order::BlipPut(_) => 27,
        Order::BlipMove(_) => 28,
        Order::BlipDrop(_) => 29,
        Order::MarkerPut(_) => 30,
        Order::MarkerDrop(_) => 31,
        Order::MarksClear(_) => 32,
        Order::VehicleLooks(_) => 33,
        Order::Animation(_) => 34,
        Order::InteriorSet(_) => 35,
        Order::Station(_) => 36,
        Order::PassThrough(_) => 37,
        Order::WeaponAttachments(_) => 38,
        Order::SpawnHeld(_) => 39,
        Order::AttributeRanks(_) => 40,
        Order::Carries(_) => 41,
        Order::Spectate(_) => 42,
        Order::Sits(_) => 43,
        Order::Money(_) => 44,
        Order::PhoneModels(_) => 45,
        Order::MapPart(_) => 46,
        Order::SceneryHide(_) => 47,
        Order::Photo(_) => 48,
        Order::PedLooks(_) => 49,
        Order::Condition(_) => 50,
        Order::TextureReplacements(_) => 51,
        Order::MapObjects(_) => 52,
        Order::VoiceEffects(_) => 53,
        Order::Fastened(_) => 54,
        Order::TakeWeapon(_) => 55,
        Order::Ammo(_) => 56,
        Order::Model(_) => 57,
        Order::Spared(_) => 58,
        Order::ParticlePlay(_) => 59,
        Order::ParticlesPut(_) => 60,
        Order::ParticlesStop(_) => 61,
        Order::Record(_) => 62,
        Order::RecordStop(_) => 63,
        Order::MapBounds(_) => 64,
        Order::Unlocks(_) => 65,
        Order::FireOut(_) => 66,
        Order::WorldEvents(_) => 67,
        Order::EventAnswer(_) => 68,
        Order::EventEnd(_) => 69,
        Order::EventEntities(_) => 70,
        Order::Tank(_) => 71,
        Order::PedFights(_) => 72,
        Order::VehicleParts(_) => 73,
    }
}

#[test]
fn attribute_ranks_out_of_range_are_left_out() {
    let told = AttributeRanks {
        ranks: vec![(0, 0), (40, 100), (41, 50), (12, 101)],
    };
    assert_eq!(told.checked(), vec![(0, 0), (40, 100)]);
}

#[test]
fn a_damage_s_cause_is_its_word() {
    for cause in [Cause::Explosion, Cause::Fire] {
        assert_eq!(json!(cause), json!(cause.as_str()));
    }
}
