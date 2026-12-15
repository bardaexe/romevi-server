// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One sample of a player's character as their own game has it: where it is, how it moves, the
//! vehicle it sits in ([`Ride`]) and its fighting state ([`Combat`]).
//!
//! These are the values; how they travel is [`crate::state`] (packed binary, with deltas).

use crate::Error;

/// How a player on foot moves, as their own game reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gait {
    #[default]
    Still,
    Walk,
    Run,
    Sprint,
}

impl Gait {
    pub(crate) const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Still),
            1 => Some(Self::Walk),
            2 => Some(Self::Run),
            3 => Some(Self::Sprint),
            _ => None,
        }
    }
}

/// What a player is doing, as bits of [`Action::flags`].
pub mod action {
    pub const JUMPING: u16 = 1 << 0;
    /// Off the ground and not swimming: falling or thrown.
    pub const IN_AIR: u16 = 1 << 1;
    pub const SWIMMING: u16 = 1 << 2;
    pub const RAGDOLL: u16 = 1 << 3;
    pub const DEAD: u16 = 1 << 4;
    pub const AIMING: u16 = 1 << 5;
    pub const SHOOTING: u16 = 1 << 6;
    pub const IN_VEHICLE: u16 = 1 << 7;
    /// In melee: punching, kicking or swinging a melee weapon.
    pub const MELEE: u16 = 1 << 8;
    pub const RELOADING: u16 = 1 << 9;
    pub const CLIMBING: u16 = 1 << 10;
    /// Every flag this protocol knows; others are dropped when a sample is read.
    pub const KNOWN: u16 = (1 << 11) - 1;
}

/// Movement and state beside the pose: world velocity in metres per second, the gait and
/// [`action`] flags.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Action {
    pub velocity: [f32; 3],
    pub gait: Gait,
    pub flags: u16,
}

impl Action {
    pub const fn has(&self, flag: u16) -> bool {
        self.flags & flag != 0
    }
}

/// The driver's seat in [`Ride::seat`]; passengers are 0 and up.
pub const DRIVER: i8 = -1;
/// The highest seat number a ride may name.
pub const MAX_SEAT: i8 = 15;

/// The vehicle a player sits in, as their own game has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ride {
    /// The game's 64-bit model key of the vehicle.
    pub model: u64,
    /// [`DRIVER`], or a passenger seat from 0.
    pub seat: i8,
    pub position: [f32; 3],
    /// In degrees, as the game's script commands give it (rotation order 2): pitch, roll, yaw.
    pub rotation: [f32; 3],
    pub velocity: [f32; 3],
}

impl Ride {
    fn valid(&self) -> bool {
        self.model != 0
            && (DRIVER..=MAX_SEAT).contains(&self.seat)
            && self
                .position
                .iter()
                .chain(&self.rotation)
                .chain(&self.velocity)
                .all(|v| v.is_finite())
    }

    pub const fn drives(&self) -> bool {
        self.seat == DRIVER
    }
}

/// A player's fighting state, as their own game has it. Aiming, shooting, death and ragdoll are
/// [`action`] flags beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Combat {
    /// The game's 32-bit key of the weapon in hand; 0 for none or unknown.
    pub weapon: u32,
    /// The game's health of the character, and the most it can have.
    pub health: u16,
    pub max_health: u16,
    /// The world point aimed at, while aiming or shooting.
    pub aim: Option<[f32; 3]>,
}

impl Combat {
    fn valid(&self) -> bool {
        self.aim.is_none_or(|aim| aim.iter().all(|v| v.is_finite()))
    }
}

/// Position in the game's world units (metres) and a heading in radians about the world up axis,
/// with what the player is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    position: [f32; 3],
    heading: f32,
    action: Action,
    /// The character's 64-bit model key; 0 when the game did not say.
    model: u64,
    ride: Option<Ride>,
    combat: Option<Combat>,
}

impl Transform {
    pub fn new(position: [f32; 3], heading: f32) -> Result<Self, Error> {
        if position.iter().any(|coordinate| !coordinate.is_finite())
            || !heading.is_finite()
            || heading.abs() > std::f32::consts::TAU
        {
            return Err(Error::BadFrame);
        }
        Ok(Self {
            position,
            heading,
            action: Action::default(),
            model: 0,
            ride: None,
            combat: None,
        })
    }

    /// The same pose with `action` (non-finite velocity is refused).
    pub fn with_action(self, action: Action) -> Result<Self, Error> {
        if action.velocity.iter().any(|v| !v.is_finite()) {
            return Err(Error::BadFrame);
        }
        Ok(Self { action, ..self })
    }

    /// The same pose with the character's model key.
    pub const fn with_model(self, model: u64) -> Self {
        Self { model, ..self }
    }

    /// The same pose in `ride` (or on foot); a ride with no model, a seat out of range or a
    /// non-finite number is refused.
    pub fn with_ride(self, ride: Option<Ride>) -> Result<Self, Error> {
        if ride.is_some_and(|ride| !ride.valid()) {
            return Err(Error::BadFrame);
        }
        Ok(Self { ride, ..self })
    }

    /// The same pose with `combat`; a non-finite aim point is refused.
    pub fn with_combat(self, combat: Option<Combat>) -> Result<Self, Error> {
        if combat.is_some_and(|combat| !combat.valid()) {
            return Err(Error::BadFrame);
        }
        Ok(Self { combat, ..self })
    }

    pub const fn action(self) -> Action {
        self.action
    }

    pub const fn model(self) -> u64 {
        self.model
    }

    pub const fn ride(self) -> Option<Ride> {
        self.ride
    }

    pub const fn combat(self) -> Option<Combat> {
        self.combat
    }

    pub const fn position(self) -> [f32; 3] {
        self.position
    }

    pub const fn heading(self) -> f32 {
        self.heading
    }
}

/// A player's latest sample, numbered by their game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub sequence: u32,
    /// Absent when the character is still loading or has left the world.
    pub transform: Option<Transform>,
}

impl Motion {
    /// Sequence numbers wrap; a sample is newer when it is less than half the range ahead.
    pub const fn is_newer_than(self, old: Self) -> bool {
        newer(self.sequence, old.sequence)
    }
}

/// Whether wrapping counter `a` is ahead of `b`.
pub(crate) const fn newer(a: u32, b: u32) -> bool {
    let distance = a.wrapping_sub(b);
    distance > 0 && distance < (1 << 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rides_and_combat_out_of_range_are_refused() {
        let pose = Transform::new([0.0; 3], 0.0).unwrap();
        let ride = Ride {
            model: 0xdead_beef_1234,
            seat: DRIVER,
            position: [1.0, 2.0, 3.5],
            rotation: [0.1, -0.2, 3.0],
            velocity: [20.0, 0.0, -1.0],
        };
        assert!(pose.with_ride(Some(ride)).is_ok());
        for bad in [
            Ride { seat: 16, ..ride },
            Ride { seat: -2, ..ride },
            Ride { model: 0, ..ride },
            Ride {
                velocity: [f32::INFINITY, 0.0, 0.0],
                ..ride
            },
        ] {
            assert!(pose.with_ride(Some(bad)).is_err(), "{bad:?}");
        }
        let combat = Combat {
            weapon: 9,
            health: 100,
            max_health: 200,
            aim: Some([f32::NAN, 0.0, 0.0]),
        };
        assert!(pose.with_combat(Some(combat)).is_err());
        assert!(Transform::new([f32::NAN, 0.0, 0.0], 0.0).is_err());
        assert!(Transform::new([0.0; 3], 7.0).is_err());
        assert!(
            pose.with_action(Action {
                velocity: [f32::NAN, 0.0, 0.0],
                ..Action::default()
            })
            .is_err()
        );
    }

    #[test]
    fn sequences_wrap() {
        assert!(newer(1, 0));
        assert!(newer(0, u32::MAX));
        assert!(!newer(0, 0));
        assert!(!newer(0, 1));
    }
}
