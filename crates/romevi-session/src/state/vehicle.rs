// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server decided of a vehicle ([`crate::entity::VehicleDetail`]), as a view carries it.

use super::packed::{Reader, Writer};
use crate::Error;
use crate::entity::FUEL_STEPS;

/// What the server decided of a vehicle, after its seats: the radio's station, a byte of
/// [`vehicle_part`] bits and one of [`vehicle_more`]'s, then the dirt and the plate when known (protocol 29) and the condition
/// when it is not whole and never repaired (protocol 34), and how it drives when a resource changed
/// it (protocol 40); the second byte also says whether its alarm sounds and whether what is in its
/// tank follows, last of all (protocol 42).
pub(super) fn write_vehicle(out: &mut Writer, vehicle: &crate::entity::VehicleDetail) {
    out.u32(vehicle.radio);
    let mut parts = vehicle_part::EMERGENCY * u8::from(vehicle.emergency);
    parts |= vehicle_part::ENGINE_LOCKED * u8::from(vehicle.engine_locked);
    parts |= vehicle_part::FIREPROOF * u8::from(vehicle.fireproof);
    parts |= vehicle_part::FROZEN * u8::from(vehicle.frozen);
    parts |= vehicle_part::INVINCIBLE * u8::from(vehicle.invincible);
    if vehicle.dirt.is_some() {
        parts |= vehicle_part::DIRT;
    }
    if vehicle.plate.is_some() {
        parts |= vehicle_part::PLATE;
    }
    if vehicle.condition != Default::default() {
        parts |= vehicle_part::CONDITION;
    }
    out.u8(parts);
    let changed = vehicle.handling != Default::default();
    let mut more = vehicle_more::HANDLING * u8::from(changed);
    more |= vehicle_more::ALARM * u8::from(vehicle.alarm);
    more |= vehicle_more::FUEL * u8::from(vehicle.fuel.is_some());
    out.u8(more);
    if let Some(dirt) = vehicle.dirt {
        out.u8(dirt.min(crate::entity::DIRT_STEPS));
    }
    if let Some(plate) = vehicle.plate {
        out.u8(plate.len() as u8);
        out.0.extend_from_slice(plate.as_str().as_bytes());
    }
    if parts & vehicle_part::CONDITION != 0 {
        super::condition::write(out, &vehicle.condition);
    }
    if changed {
        let handling = &vehicle.handling;
        out.u8(handling.power);
        out.u8(handling.top_speed as u8);
        out.u8(handling.grip as u8);
    }
    if let Some(fuel) = vehicle.fuel {
        out.u8(fuel.min(FUEL_STEPS));
    }
}

/// [`write_vehicle`]'s inverse; a bit, a dirt, a plate, a condition, a handling or a level that
/// is not one is a bad frame.
pub(super) fn read_vehicle(input: &mut Reader<'_>) -> Result<crate::entity::VehicleDetail, Error> {
    let radio = input.u32()?;
    let parts = input.u8()?;
    let more = input.u8()?;
    if more & !vehicle_more::KNOWN != 0 {
        return Err(Error::BadFrame);
    }
    let dirt = if parts & vehicle_part::DIRT != 0 {
        let dirt = input.u8()?;
        if dirt > crate::entity::DIRT_STEPS {
            return Err(Error::BadFrame);
        }
        Some(dirt)
    } else {
        None
    };
    let plate = if parts & vehicle_part::PLATE != 0 {
        let length = usize::from(input.u8()?);
        if !(1..=crate::plate::MAX_PLATE).contains(&length) {
            return Err(Error::BadFrame);
        }
        let mut bytes = [0u8; crate::plate::MAX_PLATE];
        for byte in &mut bytes[..length] {
            *byte = input.u8()?;
        }
        let plate = crate::plate::Plate::from_bytes(bytes)?;
        // A NUL inside the length would make a shorter text than was said.
        if plate.len() != length {
            return Err(Error::BadFrame);
        }
        Some(plate)
    } else {
        None
    };
    let condition = super::condition::read(input, parts & vehicle_part::CONDITION != 0)?;
    let handling = read_handling(input, more & vehicle_more::HANDLING != 0)?;
    let fuel = read_fuel(input, more & vehicle_more::FUEL != 0)?;
    Ok(crate::entity::VehicleDetail {
        radio,
        emergency: parts & vehicle_part::EMERGENCY != 0,
        engine_locked: parts & vehicle_part::ENGINE_LOCKED != 0,
        fireproof: parts & vehicle_part::FIREPROOF != 0,
        frozen: parts & vehicle_part::FROZEN != 0,
        invincible: parts & vehicle_part::INVINCIBLE != 0,
        alarm: more & vehicle_more::ALARM != 0,
        handling,
        dirt,
        fuel,
        plate,
        condition,
    })
}

/// What is in a vehicle's tank, when it is there.
fn read_fuel(input: &mut Reader<'_>, there: bool) -> Result<Option<u8>, Error> {
    if !there {
        return Ok(None);
    }
    let fuel = input.u8()?;
    if fuel > FUEL_STEPS {
        return Err(Error::BadFrame);
    }
    Ok(Some(fuel))
}

/// How a vehicle drives, when it is there.
fn read_handling(input: &mut Reader<'_>, there: bool) -> Result<crate::handling::Handling, Error> {
    if !there {
        return Ok(Default::default());
    }
    let handling = crate::handling::Handling {
        power: input.u8()?,
        top_speed: input.u8()? as i8,
        grip: input.u8()? as i8,
    };
    if handling.valid() {
        Ok(handling)
    } else {
        Err(Error::BadFrame)
    }
}

/// The bits of a vehicle's second detail byte (protocol 40).
mod vehicle_more {
    /// How it drives follows.
    pub const HANDLING: u8 = 1 << 0;
    /// Its alarm sounds (protocol 42).
    pub const ALARM: u8 = 1 << 1;
    /// What is in its tank follows, last of all (protocol 42).
    pub const FUEL: u8 = 1 << 2;
    pub const KNOWN: u8 = HANDLING | ALARM | FUEL;
}

/// The bits of a vehicle's detail byte (protocol 29): what follows the radio's station.
mod vehicle_part {
    /// It is an emergency vehicle (protocol 27).
    pub const EMERGENCY: u8 = 1 << 0;
    /// The engine is locked.
    pub const ENGINE_LOCKED: u8 = 1 << 1;
    /// A dirt byte follows.
    pub const DIRT: u8 = 1 << 2;
    /// A plate follows: its length (1 to 8), then its bytes.
    pub const PLATE: u8 = 1 << 3;
    /// The broken parts follow (protocol 34, [`super::condition`]).
    pub const CONDITION: u8 = 1 << 4;
    /// It is fireproof (protocol 36).
    pub const FIREPROOF: u8 = 1 << 5;
    /// It is held in place (protocol 39).
    pub const FROZEN: u8 = 1 << 6;
    /// It is invincible (protocol 39). Every bit is taken: more are in [`super::vehicle_more`].
    pub const INVINCIBLE: u8 = 1 << 7;
}
