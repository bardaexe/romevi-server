// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/carinput.rs` (the title offsets with their entry bytes, the struct offsets, the
// control keys, the forced write's flag, the value's layout and the Road/Bike classification).
// FasterMP's file says of these: "Portions ported from GotTwoApples
// (https://github.com/TideOPL/GotTwoApples), crates/gottwoapples-game/src/vehicle/{read,apply}.rs &
// docs/research/carinput/NOTES.md, by TideOPL, GPL-3.0-or-later." Changed by the ROME VI
// contributors, 2026: only the functions ROME VI calls are kept (not the resolver, which ROME VI
// has of its own, nor the fetch, the key range and the enable helper), named here with where each
// is in the title.
//
// `GEARBOX_OF` is ported from FasterMP, https://git.gtahub.st/FasterMP/FasterMP, pull request 212,
// commit ad5be080, by Mesyme: `mods/sixm/src/car_handling_read.rs` (`GET_C10`, `GET_C10_BYTES`, as
// that file has them on FasterMP's main too). Changed by the ROME VI contributors, 2026: named and
// placed with the other sites here, its kind test said with this file's entity constants.

//! Where the vehicle's control component and its functions are in this build, and what its
//! records look like. Every offset is from the title's base and holds for build 1.0.2.1 only: a
//! function is used only when its first sixteen bytes are exactly these.

/// A function of the title: where it starts, and its first sixteen bytes.
pub type Site = (u64, [u8; 16]);

/// `component_of(u32 vehicle_id) -> *Component`: a vehicle's control component (its slot 0Ch).
pub const COMPONENT_OF: Site = (
    0x04EC_2D10,
    [
        0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D, 0x00, 0x00, 0x04, 0x00, 0x75, 0x3A, 0x81,
        0xE1,
    ],
);
/// `steering(*Component) -> f32`: -1 to 1, a share of full lock, left positive.
pub const STEERING: Site = (
    0x0549_43E0,
    [
        0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xCF, 0x8B, 0x49, 0x1C, 0x48, 0xBE,
        0x00,
    ],
);
/// `throttle(*Component) -> f32`: -1 to 1.
pub const THROTTLE: Site = (
    0x04EC_2D60,
    [
        0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D, 0x54, 0x24, 0x20, 0x49, 0xB8, 0x00, 0x00, 0x00, 0x00,
        0xDC,
    ],
);
/// `brake(*Component) -> f32`: 0 to 1.
pub const BRAKE: Site = (
    0x04EC_2F00,
    [
        0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D, 0x54, 0x24, 0x20, 0x49, 0xB8, 0x00, 0x00, 0x00, 0x00,
        0x3C,
    ],
);
/// `handbrake(*Component) -> u8`: bit 0 set while it is pulled.
pub const HANDBRAKE: Site = (
    0x04FC_F9D0,
    [
        0x56, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x8D, 0x74, 0x24, 0x28, 0x49, 0xB8, 0x00, 0x00, 0x00,
        0x00,
    ],
);
/// `store(u32 vehicle_id, u64 key, *const Value, u32 flags)`: a control's value for the
/// component's next update. The value must be 16-byte aligned (it is read with `vmovaps`).
pub const STORE: Site = (
    0x0163_1990,
    [
        0x56, 0x57, 0x48, 0x83, 0xEC, 0x58, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x40, 0xC4, 0xC1, 0x78,
        0x28,
    ],
);

/// Every function used, for the entry check.
pub const ALL: [Site; 6] = [COMPONENT_OF, STEERING, THROTTLE, BRAKE, HANDBRAKE, STORE];

/// A function of the title checked by its first twenty-four bytes: those of the component
/// lookups are the same for their first twenty, so the last four (the low bytes of the table it
/// reads) tell them apart.
pub type LongSite = (u64, [u8; 24]);

/// `gearbox_of(u32 vehicle_id) -> *Gearbox`: a vehicle's gearbox component, 0 for an id of
/// another kind than a vehicle's (its first instructions test [`entity::ID_KIND_MASK`] against
/// [`entity::ID_VEHICLE`]) or a vehicle without one (a boat, a bicycle). The gearbox natives'
/// workers call it (`guards/gearbox.rs`, which reads the same place out of their calls).
pub const GEARBOX_OF: LongSite = (
    0x0505_6860,
    [
        0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D, 0x00, 0x00, 0x04, 0x00, 0x75, 0x3A, 0x81,
        0xE1, 0xFF, 0xFF, 0x01, 0x00, 0x0F, 0xAF, 0x0D, 0x69,
    ],
);

/// Offsets into an entity.
pub mod entity {
    /// Its model info's address.
    pub const MODEL_INFO: u64 = 0x20;
    /// Its type: [`VEHICLE`] for a vehicle.
    pub const TYPE: u64 = 0x30;
    pub const VEHICLE: u8 = 2;
    /// Its id (the handle the component functions take), and how a vehicle's id reads: these
    /// bits of it equal to [`ID_VEHICLE`].
    pub const ID: u64 = 0x9C;
    pub const ID_KIND_MASK: u32 = 0x003E_0000;
    pub const ID_VEHICLE: u32 = 0x0004_0000;
    /// A vehicle's class byte: 6 and below for the motor vehicles of the road.
    pub const CLASS: u64 = 0xFA;
    /// The model info's vehicle type byte.
    pub const MODEL_TYPE: u64 = 0x1DC;
}

/// Offsets into the control component: the writes waiting for its next update, how many and
/// where; each is [`WAITING_SIZE`] bytes: its key (u64), its value (f32), the value's type (u32,
/// 0 a float) and the write's flags (u32).
pub mod component {
    pub const WAITING_COUNT: u64 = 0x5C;
    pub const WAITING: u64 = 0x60;
    pub const WAITING_SIZE: usize = 0x18;
    /// Where in a waiting write its value, type and flags are.
    pub const VALUE_AT: usize = 8;
    pub const TYPE_AT: usize = 12;
    pub const FLAGS_AT: usize = 16;
    /// The most waiting writes looked through.
    pub const MOST_WAITING: u32 = 64;
}

/// A write that wins over the AI's, the player's, a modifier's and a script's.
pub const FORCED: u32 = 0x2_0000;

/// The controls' keys (JOAAT hashes of their names), in the order [`super::Controls`] has them.
pub const STEERING_KEY: u32 = 0x74D5_E091;
pub const THROTTLE_KEY: u32 = 0xEA01_51DC;
pub const BRAKE_KEY: u32 = 0x0E83_633C;
pub const HANDBRAKE_KEY: u32 = 0x281E_61A5;
pub const KEYS: [u32; 4] = [STEERING_KEY, THROTTLE_KEY, BRAKE_KEY, HANDBRAKE_KEY];

/// A key as the store and the waiting writes take it: the hash in the high 32 bits.
pub const fn key64(hash: u32) -> u64 {
    (hash as u64) << 32
}

/// A control's value as the store reads it: a float, its type (0), 16-byte aligned.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Value {
    pub value: f32,
    pub kind: u32,
    pub padding: [u32; 2],
}

impl Value {
    pub const fn float(value: f32) -> Self {
        Self {
            value,
            kind: 0,
            padding: [0; 2],
        }
    }
}

/// The model types of a car or quad bike (0, 2) and of a motorbike (7).
const CAR_TYPES: [u8; 2] = [0, 2];
const BIKE_TYPE: u8 = 7;
/// The highest class byte of a road vehicle.
const ROAD_CLASS_MOST: u8 = 6;

/// Whether a vehicle of model type `model_type` and class byte `class` is a motor vehicle of
/// the road (a car, a quad or a motorbike): the only ones whose controls are read or written.
/// Aircraft, boats, bicycles and trains are not.
pub const fn on_the_road(model_type: u8, class: u8) -> bool {
    (model_type == CAR_TYPES[0] || model_type == CAR_TYPES[1] || model_type == BIKE_TYPE)
        && class <= ROAD_CLASS_MOST
}
