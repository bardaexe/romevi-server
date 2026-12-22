// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A sample quantized once: what two ends compare and keep, and the bytes it is written in.

use super::part;
use crate::entity::{
    FULL_TURN_DEGREES, HALF_TURN_DEGREES, HUNDREDTHS, MAX_CENTI, MAX_CENTIDEGREES,
};
use crate::{Action, Combat, Error, Gait, Ride, Transform, action};

/// The steps of a whole turn in a heading's `u16`.
const TURN_STEPS: f32 = 65536.0;
/// The bits of a value one LEB128 byte carries.
pub(super) const VARINT_BITS: u32 = 7;
/// The value bits of a LEB128 byte.
const VARINT_VALUE: u64 = 0x7F;
/// The bit of a LEB128 byte that says another follows.
const VARINT_MORE: u8 = 0x80;

/// A vehicle as it travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedRide {
    pub model: u64,
    pub seat: i8,
    pub position: [u32; 3],
    pub rotation: [i16; 3],
    pub velocity: [i16; 3],
}

/// A fighting state as it travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedCombat {
    pub weapon: u32,
    pub health: u16,
    pub max_health: u16,
    pub aim: Option<[u32; 3]>,
}

/// A sample as it travels: what both ends compare and keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packed {
    pub position: [u32; 3],
    pub heading: u16,
    pub velocity: [i16; 3],
    pub gait: u8,
    pub flags: u16,
    pub model: u64,
    pub ride: Option<PackedRide>,
    pub combat: Option<PackedCombat>,
}

fn bits(values: [f32; 3]) -> [u32; 3] {
    values.map(f32::to_bits)
}

fn floats(values: [u32; 3]) -> [f32; 3] {
    values.map(f32::from_bits)
}

/// Centimetres a second, saturating at ±327 m/s.
fn centi(value: f32) -> i16 {
    (value * HUNDREDTHS).round().clamp(-MAX_CENTI, MAX_CENTI) as i16
}

fn uncenti(value: i16) -> f32 {
    f32::from(value) / HUNDREDTHS
}

fn turn(heading: f32) -> u16 {
    let turns = heading.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
    ((turns * TURN_STEPS).round() as u32 & 0xFFFF) as u16
}

fn unturn(value: u16) -> f32 {
    let angle = f32::from(value) / TURN_STEPS * std::f32::consts::TAU;
    // Back in (-π, π], as headings are read from the game.
    if angle > std::f32::consts::PI {
        angle - std::f32::consts::TAU
    } else {
        angle
    }
}

/// Hundredths of a degree, wrapped into ±180°.
fn centidegrees(value: f32) -> i16 {
    let wrapped = (value + HALF_TURN_DEGREES).rem_euclid(FULL_TURN_DEGREES) - HALF_TURN_DEGREES;
    (wrapped * HUNDREDTHS)
        .round()
        .clamp(-MAX_CENTIDEGREES, MAX_CENTIDEGREES) as i16
}

impl Packed {
    /// Quantize a sample.
    pub fn pack(pose: Transform) -> Self {
        let action = pose.action();
        Self {
            position: bits(pose.position()),
            heading: turn(pose.heading()),
            velocity: action.velocity.map(centi),
            gait: action.gait as u8,
            flags: action.flags & action::KNOWN,
            model: pose.model(),
            ride: pose.ride().map(|ride| PackedRide {
                model: ride.model,
                seat: ride.seat,
                position: bits(ride.position),
                rotation: ride.rotation.map(centidegrees),
                velocity: ride.velocity.map(centi),
            }),
            combat: pose.combat().map(|combat| PackedCombat {
                weapon: combat.weapon,
                health: combat.health,
                max_health: combat.max_health,
                aim: combat.aim.map(bits),
            }),
        }
    }

    /// The sample this stands for; one with a non-finite number or a bad seat is refused.
    pub fn unpack(&self) -> Result<Transform, Error> {
        Transform::new(floats(self.position), unturn(self.heading))?
            .with_action(Action {
                velocity: self.velocity.map(uncenti),
                gait: Gait::from_u8(self.gait).ok_or(Error::BadFrame)?,
                flags: self.flags & action::KNOWN,
            })?
            .with_model(self.model)
            .with_ride(self.ride.map(|ride| Ride {
                model: ride.model,
                seat: ride.seat,
                position: floats(ride.position),
                rotation: ride.rotation.map(|v| f32::from(v) / HUNDREDTHS),
                velocity: ride.velocity.map(uncenti),
            }))?
            .with_combat(self.combat.map(|combat| Combat {
                weapon: combat.weapon,
                health: combat.health,
                max_health: combat.max_health,
                aim: combat.aim.map(floats),
            }))
    }

    /// The parts that differ from `base`; all of them without one.
    pub fn changed(&self, base: Option<&Self>) -> u8 {
        let Some(base) = base else {
            return part::ALL;
        };
        let mut mask = 0;
        for (bit, differs) in [
            (part::POSITION, self.position != base.position),
            (part::HEADING, self.heading != base.heading),
            (part::VELOCITY, self.velocity != base.velocity),
            (
                part::MOVE,
                self.gait != base.gait || self.flags != base.flags,
            ),
            (part::MODEL, self.model != base.model),
            (part::RIDE, self.ride != base.ride),
            (part::COMBAT, self.combat != base.combat),
        ] {
            if differs {
                mask |= bit;
            }
        }
        mask
    }
}

/// Bytes being written.
#[derive(Default)]
pub(crate) struct Writer(pub Vec<u8>);

impl Writer {
    pub(crate) fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub(crate) fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(super) fn i16(&mut self, v: i16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(super) fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    /// LEB128.
    pub(super) fn varint(&mut self, mut v: u64) {
        loop {
            let byte = (v & VARINT_VALUE) as u8;
            v >>= VARINT_BITS;
            if v == 0 {
                self.0.push(byte);
                return;
            }
            self.0.push(byte | VARINT_MORE);
        }
    }
    pub(super) fn three_u32(&mut self, v: [u32; 3]) {
        v.into_iter().for_each(|v| self.u32(v));
    }
    pub(super) fn three_i16(&mut self, v: [i16; 3]) {
        v.into_iter().for_each(|v| self.i16(v));
    }
}

/// Bytes being read; running out is a bad frame.
pub(crate) struct Reader<'a>(pub(super) &'a [u8]);

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self(bytes)
    }
    pub(super) fn take<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let (head, rest) = self.0.split_at_checked(N).ok_or(Error::BadFrame)?;
        self.0 = rest;
        head.try_into().map_err(|_| Error::BadFrame)
    }
    pub(crate) fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take::<1>()?[0])
    }
    pub(crate) fn u16(&mut self) -> Result<u16, Error> {
        self.take().map(u16::from_le_bytes)
    }
    pub(super) fn i16(&mut self) -> Result<i16, Error> {
        self.take().map(i16::from_le_bytes)
    }
    pub(crate) fn u32(&mut self) -> Result<u32, Error> {
        self.take().map(u32::from_le_bytes)
    }
    pub(super) fn u64(&mut self) -> Result<u64, Error> {
        self.take().map(u64::from_le_bytes)
    }
    pub(super) fn varint(&mut self) -> Result<u64, Error> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.u8()?;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(Error::BadFrame)
    }
    pub(super) fn three_u32(&mut self) -> Result<[u32; 3], Error> {
        Ok([self.u32()?, self.u32()?, self.u32()?])
    }
    pub(super) fn three_i16(&mut self) -> Result<[i16; 3], Error> {
        Ok([self.i16()?, self.i16()?, self.i16()?])
    }
    pub(super) fn end(&self) -> Result<(), Error> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Error::BadFrame)
        }
    }
}
