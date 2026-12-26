// Copyright (c) 2026 Mesyme, traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://git.gtahub.st/FasterMP/FasterMP, pull request 212, commit
// ad5be080, by Mesyme: `mods/sixm/src/car_handling_read.rs` (the gearbox component's live fields
// `C10_RPM`, `C10_CURRENT_GEAR`, `C10_NEXT_GEAR` and `C10_GEAR_COUNT`, `MAX_GEARS`, `Drivetrain`,
// `parse_drivetrain` and `drivetrain`; their tests are in `drivetrain_tests.rs`). Changed by the
// ROME VI contributors, 2026: the vehicle is found with ROME VI's own lookup, only for motor
// vehicles of the road, and the component's fields are read with the runtime's guarded read; the
// title's lookup is called through ROME VI's guard under the game's native lock, a fault ending
// the game as any native's does; the gear ratio, the top engine speed and the clutch are not
// taken, nor its build check (this folder's entry checks stand for it) or its getters for
// another platform's scripts.

//! A car's engine speed and gears as the game has them this frame, read from its gearbox
//! component: what a speedometer shows. Read only; nothing is written.
//!
//! Used only when every function this folder calls starts with this build's bytes
//! ([`available`]), for motor vehicles of the road; a vehicle without a gearbox gives none.

use std::sync::OnceLock;

use crate::image::Image;

use super::{calls, sites};

/// A car's engine and gears, as its gearbox component has them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drivetrain {
    /// The engine's speed, a share of its top speed: 0 to 1.
    pub rpm: f32,
    /// The gear it is in: 0 reverse, 1 to `gears` forward.
    pub gear: u32,
    /// The gear it is shifting into (the same as `gear` when it is not shifting).
    pub next_gear: u32,
    /// How many forward gears it has.
    pub gears: u32,
}

/// Offsets into the gearbox component. The gear count is the one the gearbox natives read
/// (`guards/gearbox.rs`); the others were read in the game by the pull request's author.
pub mod field {
    /// The engine's speed (f32, a share of its top speed).
    pub const RPM: usize = 0xA8;
    /// The gear it is in (u32).
    pub const GEAR: usize = 0xD4;
    /// The gear it is shifting into (u32).
    pub const NEXT_GEAR: usize = 0xDC;
    /// How many forward gears it has (u32).
    pub const GEARS: usize = 0xE4;
    /// The bytes read: up to the end of the last field.
    pub const READ: usize = GEARS + 4;
}

/// The most gears a gearbox is believed to have: more means the bytes are not a gearbox's.
pub const MOST_GEARS: u32 = 20;

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let raw: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(raw))
}

/// The drivetrain in a gearbox component's first bytes; none when a gear is past
/// [`MOST_GEARS`], the engine speed is not a number, or there are too few bytes.
pub fn parse(bytes: &[u8]) -> Option<Drivetrain> {
    let gear_number = |at| word(bytes, at).filter(|gear| *gear <= MOST_GEARS);
    let gears = gear_number(field::GEARS)?;
    let gear = gear_number(field::GEAR)?;
    let next_gear = gear_number(field::NEXT_GEAR)?;
    let rpm = word(bytes, field::RPM)
        .map(f32::from_bits)
        .filter(|rpm| rpm.is_finite())?
        .clamp(0.0, 1.0);
    Some(Drivetrain {
        rpm,
        gear,
        next_gear,
        gears,
    })
}

/// Whether the gearbox's lookup and every function the controls use start with this build's
/// bytes. Checked once.
pub fn available(image: &Image) -> bool {
    static GEARBOX: OnceLock<bool> = OnceLock::new();
    let (offset, bytes) = sites::GEARBOX_OF;
    super::available(image)
        && *GEARBOX.get_or_init(|| image.read::<24>(image.at(offset)).as_ref() == Some(&bytes))
}

/// The drivetrain of the vehicle whose script value is `vehicle` this frame; none when it is
/// not a motor vehicle of the road, has no gearbox, or this build's functions are not there.
///
/// # Safety
/// On the game's main thread, from the frame tick (the lookups take the game's entity lock).
pub unsafe fn read(image: &Image, vehicle: u128) -> Option<Drivetrain> {
    if !available(image) {
        return None;
    }
    // SAFETY: the caller's promise.
    let id = unsafe { super::road_vehicle(image, vehicle) }?;
    // SAFETY: the caller's promise; the lookup was checked by `available`.
    let gearbox = unsafe { calls::gearbox(image, id) }?;
    let mut bytes = [0u8; field::READ];
    image.read_into(gearbox, &mut bytes).then_some(())?;
    parse(&bytes)
}
