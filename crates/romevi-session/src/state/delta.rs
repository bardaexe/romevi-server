// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's sample as a delta against its baseline, and the baselines an end keeps.

use super::packed::{Packed, PackedCombat, PackedRide, Reader, Writer};
use super::{BASELINES, part};
use crate::Error;
use std::collections::VecDeque;

/// Write `sample` as the parts that differ from `base` (all of them without one).
pub(super) fn write_sample(out: &mut Writer, sample: Option<&Packed>, base: Option<&Packed>) {
    let Some(sample) = sample else {
        out.u8(part::ABSENT);
        return;
    };
    let mask = sample.changed(base);
    out.u8(mask);
    if mask & part::POSITION != 0 {
        out.three_u32(sample.position);
    }
    if mask & part::HEADING != 0 {
        out.u16(sample.heading);
    }
    if mask & part::VELOCITY != 0 {
        out.three_i16(sample.velocity);
    }
    if mask & part::MOVE != 0 {
        out.u8(sample.gait);
        out.u16(sample.flags);
    }
    if mask & part::MODEL != 0 {
        out.u64(sample.model);
    }
    if mask & part::RIDE != 0 {
        match &sample.ride {
            None => out.u8(0),
            Some(ride) => {
                out.u8(1);
                out.u64(ride.model);
                out.u8(ride.seat as u8);
                out.three_u32(ride.position);
                out.three_i16(ride.rotation);
                out.three_i16(ride.velocity);
            }
        }
    }
    if mask & part::COMBAT != 0 {
        match &sample.combat {
            None => out.u8(0),
            Some(combat) => {
                out.u8(if combat.aim.is_some() { 2 } else { 1 });
                out.u32(combat.weapon);
                out.u16(combat.health);
                out.u16(combat.max_health);
                if let Some(aim) = combat.aim {
                    out.three_u32(aim);
                }
            }
        }
    }
}

/// Read a sample written against `base`. A delta (a mask without every part) needs a base.
pub(super) fn read_sample(
    input: &mut Reader<'_>,
    base: Option<&Packed>,
) -> Result<Option<Packed>, Error> {
    let mask = input.u8()?;
    if mask == part::ABSENT {
        return Ok(None);
    }
    if mask & part::ABSENT != 0 {
        return Err(Error::BadFrame);
    }
    let mut sample = match base {
        Some(base) => *base,
        None if mask == part::ALL => Packed {
            position: [0; 3],
            heading: 0,
            velocity: [0; 3],
            gait: 0,
            flags: 0,
            model: 0,
            ride: None,
            combat: None,
        },
        None => return Err(Error::BadFrame),
    };
    if mask & part::POSITION != 0 {
        sample.position = input.three_u32()?;
    }
    if mask & part::HEADING != 0 {
        sample.heading = input.u16()?;
    }
    if mask & part::VELOCITY != 0 {
        sample.velocity = input.three_i16()?;
    }
    if mask & part::MOVE != 0 {
        sample.gait = input.u8()?;
        sample.flags = input.u16()?;
    }
    if mask & part::MODEL != 0 {
        sample.model = input.u64()?;
    }
    if mask & part::RIDE != 0 {
        sample.ride = read_ride(input)?;
    }
    if mask & part::COMBAT != 0 {
        sample.combat = read_combat(input)?;
    }
    // Every sample must stand for a real pose.
    sample.unpack()?;
    Ok(Some(sample))
}

/// A sample's ride part: none, or the vehicle it rides.
fn read_ride(input: &mut Reader<'_>) -> Result<Option<PackedRide>, Error> {
    Ok(match input.u8()? {
        0 => None,
        1 => Some(PackedRide {
            model: input.u64()?,
            seat: input.u8()? as i8,
            position: input.three_u32()?,
            rotation: input.three_i16()?,
            velocity: input.three_i16()?,
        }),
        _ => return Err(Error::BadFrame),
    })
}

/// A sample's combat part: none, or the weapon and health, with the aim for kind 2.
fn read_combat(input: &mut Reader<'_>) -> Result<Option<PackedCombat>, Error> {
    Ok(match input.u8()? {
        0 => None,
        kind @ (1 | 2) => Some(PackedCombat {
            weapon: input.u32()?,
            health: input.u16()?,
            max_health: input.u16()?,
            aim: if kind == 2 {
                Some(input.three_u32()?)
            } else {
                None
            },
        }),
        _ => return Err(Error::BadFrame),
    })
}

/// The last [`BASELINES`] things an end sent or decoded, by number.
#[derive(Clone, Debug)]
pub struct Baselines<T> {
    kept: VecDeque<(u32, T)>,
}

impl<T> Default for Baselines<T> {
    fn default() -> Self {
        Self {
            kept: VecDeque::new(),
        }
    }
}

impl<T: Clone> Baselines<T> {
    pub fn keep(&mut self, number: u32, value: T) {
        if self.kept.len() == BASELINES {
            self.kept.pop_front();
        }
        self.kept.retain(|(kept, _)| *kept != number);
        self.kept.push_back((number, value));
    }

    pub fn get(&self, number: u32) -> Option<T> {
        self.kept
            .iter()
            .rev()
            .find(|(kept, _)| *kept == number)
            .map(|(_, value)| value.clone())
    }

    pub fn latest(&self) -> Option<&(u32, T)> {
        self.kept.back()
    }

    pub fn clear(&mut self) {
        self.kept.clear();
    }
}
