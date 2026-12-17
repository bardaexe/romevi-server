// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A driver's controls as a vehicle's body carries them ([`crate::entity::Body::inputs`]):
//! steering, throttle, brake and handbrake, read where the vehicle is driven so the copies in
//! other games steer and spin their wheels as the driver's do. Four bytes on the wire, with the
//! velocity.

/// The steps of a full steering lock or a full throttle, each way: a control of -1 to 1 travels
/// as a signed byte of ± this.
pub const SIGNED_STEPS: f32 = 127.0;
/// The steps of a full brake: 0 to 1 travels as a byte of 0 to this.
pub const BRAKE_STEPS: f32 = 255.0;
/// The bit of [`PackedInputs::flags`] that says the handbrake is pulled.
pub const HANDBRAKE: u8 = 1;
/// Every flag this protocol knows; others are dropped when a body is read.
pub const KNOWN: u8 = HANDBRAKE;

/// A driver's controls; all 0 for peds, objects and vehicles no one drives.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inputs {
    /// -1 to 1, a share of full lock, left positive.
    pub steering: f32,
    /// -1 (full reverse) to 1.
    pub throttle: f32,
    /// 0 to 1.
    pub brake: f32,
    pub handbrake: bool,
}

/// Controls as they travel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PackedInputs {
    pub steering: i8,
    pub throttle: i8,
    pub brake: u8,
    pub flags: u8,
}

/// `value` within `low..=high`, times `steps`, to the nearest step; what is not a number is 0.
fn steps(value: f32, low: f32, high: f32, steps: f32) -> f32 {
    if value.is_finite() {
        (value.clamp(low, high) * steps).round()
    } else {
        0.0
    }
}

impl PackedInputs {
    /// Quantize controls; out of range they are clamped, not a number they are 0.
    pub fn pack(inputs: &Inputs) -> Self {
        Self {
            steering: steps(inputs.steering, -1.0, 1.0, SIGNED_STEPS) as i8,
            throttle: steps(inputs.throttle, -1.0, 1.0, SIGNED_STEPS) as i8,
            brake: steps(inputs.brake, 0.0, 1.0, BRAKE_STEPS) as u8,
            flags: if inputs.handbrake { HANDBRAKE } else { 0 },
        }
    }

    /// The controls this stands for. A byte below -127 reads as full lock.
    pub fn unpack(&self) -> Inputs {
        let signed = |value: i8| (f32::from(value) / SIGNED_STEPS).max(-1.0);
        Inputs {
            steering: signed(self.steering),
            throttle: signed(self.throttle),
            brake: f32::from(self.brake) / BRAKE_STEPS,
            handbrake: self.flags & HANDBRAKE != 0,
        }
    }

    /// The four bytes on the wire.
    pub fn to_bytes(self) -> [u8; 4] {
        [
            self.steering.to_le_bytes()[0],
            self.throttle.to_le_bytes()[0],
            self.brake,
            self.flags,
        ]
    }

    /// From the four bytes on the wire; unknown flags are dropped.
    pub fn from_bytes(bytes: [u8; 4]) -> Self {
        Self {
            steering: i8::from_le_bytes([bytes[0]]),
            throttle: i8::from_le_bytes([bytes[1]]),
            brake: bytes[2],
            flags: bytes[3] & KNOWN,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_round_trip_to_the_nearest_step() {
        let inputs = Inputs {
            steering: -0.5,
            throttle: 1.0,
            brake: 0.25,
            handbrake: true,
        };
        let packed = PackedInputs::pack(&inputs);
        assert_eq!(
            packed,
            PackedInputs {
                steering: -64,
                throttle: 127,
                brake: 64,
                flags: HANDBRAKE,
            }
        );
        assert_eq!(PackedInputs::from_bytes(packed.to_bytes()), packed);
        let back = packed.unpack();
        assert!((back.steering + 0.5).abs() <= 0.5 / SIGNED_STEPS);
        assert_eq!(back.throttle, 1.0);
        assert!((back.brake - 0.25).abs() <= 0.5 / BRAKE_STEPS);
        assert!(back.handbrake);
    }

    #[test]
    fn wild_controls_are_clamped_and_unknown_flags_dropped() {
        let wild = Inputs {
            steering: 9.0,
            throttle: f32::NAN,
            brake: -1.0,
            handbrake: false,
        };
        let packed = PackedInputs::pack(&wild);
        assert_eq!(packed.to_bytes(), [127, 0, 0, 0]);
        let odd = PackedInputs::from_bytes([0x80, 0x81, 255, 0xFE]);
        assert_eq!(odd.flags, 0);
        assert_eq!(odd.unpack().steering, -1.0);
        assert_eq!(odd.unpack().throttle, -1.0);
        assert_eq!(odd.unpack().brake, 1.0);
        assert_eq!(PackedInputs::default().unpack(), Inputs::default());
    }
}
