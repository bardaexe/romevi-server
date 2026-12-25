// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A shared vehicle's broken parts in a view (protocol 34): the doors (four bytes, protocol 42), the
//! tyres, the windows (two bytes) and the count of repairs.
use super::packed::{Reader, Writer};
use crate::Error;
use crate::condition::VehicleCondition;

pub(super) fn write(out: &mut Writer, condition: &VehicleCondition) {
    out.u32(condition.doors_off);
    out.u8(condition.tyres_burst);
    out.u16(condition.windows_gone);
    out.u8(condition.repairs);
}

/// [`write`]'s inverse, or an untouched car's when none is there (`written`); a bit that names no
/// part is a bad frame.
pub(super) fn read(input: &mut Reader<'_>, written: bool) -> Result<VehicleCondition, Error> {
    if !written {
        return Ok(VehicleCondition::default());
    }
    let condition = VehicleCondition {
        doors_off: input.u32()?,
        tyres_burst: input.u8()?,
        windows_gone: input.u16()?,
        repairs: input.u8()?,
    };
    if !condition.valid() {
        return Err(Error::BadFrame);
    }
    Ok(condition)
}
