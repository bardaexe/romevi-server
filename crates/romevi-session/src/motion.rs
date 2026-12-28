// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One sample of a player's character as their own game has it: where it is, how it moves, the
//! vehicle it sits in ([`Ride`]) and its fighting state ([`Combat`]).
//! These are the values; how they travel is [`crate::state`] (packed binary, with deltas).
use crate::Error;
use std::f32::consts::TAU;

/// How a player on foot moves. The packed sample stores it as its number (`gait as u8`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gait {
    #[default]
    Still = 0,
    Walk = 1,
    Run = 2,
    Sprint = 3,
}

/// The ground speeds, in m/s, below which a character stands, walks and runs; it sprints above.
const STILL_BELOW: f32 = 0.3;
const WALK_BELOW: f32 = 2.5;
const RUN_BELOW: f32 = 5.0;

impl Gait {
    /// The gait of a character moving at `velocity` (metres a second), by its speed over the
    /// ground: how a copy of a ped walks, and how a headless player says it moves.
    pub fn of_velocity(velocity: [f32; 3]) -> Self {
        let speed = (velocity[0].powi(2) + velocity[1].powi(2)).sqrt();
        if speed < STILL_BELOW {
            Self::Still
        } else if speed < WALK_BELOW {
            Self::Walk
        } else if speed < RUN_BELOW {
            Self::Run
        } else {
            Self::Sprint
        }
    }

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

/// What a character is doing, as bits of [`Action::flags`]. The bits are part of the wire format.
pub mod action {
    pub const JUMPING: u16 = 1 << 0;
    /// Off the ground and not swimming: falling, or thrown.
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
    /// Crouched (protocol 20), as the player's own game reports it.
    pub const CROUCHING: u16 = 1 << 11;
    /// The phone in the character's hand, three bits from [`PHONE_SHIFT`]: 0 none, else 1 and
    /// up for the place of its state in [`PHONE_STATES`]. Only states a game shows travel, so no
    /// game can make the others' copies take a state no game showed.
    pub const PHONE: u16 = 0b111 << PHONE_SHIFT;
    /// The first bit of [`PHONE`], after [`CROUCHING`].
    pub const PHONE_SHIFT: u16 = 12;
    /// The phone states that travel, by the game's own numbers (`crate::phone`): calling, in a
    /// call, closing, the home screen, the camera, closing from the camera.
    pub const PHONE_STATES: [i32; 6] = [
        crate::phone::CALLING,
        crate::phone::CALL,
        crate::phone::CLOSING,
        crate::phone::HOME,
        crate::phone::CAMERA,
        crate::phone::CLOSING_FROM_CAMERA,
    ];
    /// On the game's own way into a vehicle's seat (without [`IN_VEHICLE`]) or out of it (with
    /// [`IN_VEHICLE`]), from when the way starts. The last free bit of the flags; an older game or server drops it.
    pub const BOARDING: u16 = 1 << 15;
    /// Every flag this protocol knows: all sixteen bits are taken.
    pub const KNOWN: u16 = u16::MAX;

    /// The [`PHONE`] bits for the game's phone state `state` (none for a state that does not
    /// travel, the phone away among them).
    pub fn phone_bits(state: i32) -> u16 {
        PHONE_STATES
            .iter()
            .position(|known| *known == state)
            .map_or(0, |at| ((at as u16) + 1) << PHONE_SHIFT)
    }

    /// The phone state `flags` carry: none when the phone is away.
    pub fn phone_state(flags: u16) -> Option<i32> {
        let place = usize::from((flags & PHONE) >> PHONE_SHIFT);
        PHONE_STATES.get(place.checked_sub(1)?).copied()
    }
}

/// How a character moves, beside where it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Action {
    /// World velocity, in metres a second.
    pub velocity: [f32; 3],
    pub gait: Gait,
    /// Bits of [`action`].
    pub flags: u16,
}

impl Action {
    /// Whether any bit of `flag` is set.
    pub const fn has(&self, flag: u16) -> bool {
        self.flags & flag != 0
    }
}

/// The driver's seat. Passengers sit in seats 0 and up.
pub const DRIVER: i8 = -1;
/// The highest seat a ride may name.
pub const MAX_SEAT: i8 = 15;

/// The vehicle a player sits in, as their game has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ride {
    /// The game's 64-bit model key.
    pub model: u64,
    /// [`DRIVER`] or a passenger seat.
    pub seat: i8,
    pub position: [f32; 3],
    /// Degrees: pitch, roll and yaw, in the rotation order 2 the game's script commands use.
    pub rotation: [f32; 3],
    /// In metres a second.
    pub velocity: [f32; 3],
}

impl Ride {
    /// Whether the player drives.
    pub const fn drives(&self) -> bool {
        self.seat == DRIVER
    }

    /// A model, a seat that exists and finite numbers.
    fn valid(&self) -> bool {
        self.model != 0
            && (DRIVER..=MAX_SEAT).contains(&self.seat)
            && finite(&self.position)
            && finite(&self.rotation)
            && finite(&self.velocity)
    }
}

/// A player's fighting state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Combat {
    /// The game's 32-bit weapon key; 0 for none or unknown.
    pub weapon: u32,
    /// The game's own values; neither is limited here.
    pub health: u16,
    pub max_health: u16,
    /// The world point aimed at, while aiming or shooting.
    pub aim: Option<[f32; 3]>,
}

impl Combat {
    fn valid(&self) -> bool {
        self.aim.is_none_or(|aim| finite(&aim))
    }
}

fn finite(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite())
}

/// A character's pose: where it is (metres, the game's world), which way it faces (radians about
/// the world's up axis), how it moves, its model key (0 when the game did not say), and the
/// vehicle and fight it is in, if any. Built with [`Transform::new`] and the `with_*` methods,
/// which refuse what is not finite or out of range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    position: [f32; 3],
    heading: f32,
    action: Action,
    model: u64,
    ride: Option<Ride>,
    combat: Option<Combat>,
}

impl Transform {
    /// Standing still at `position`, turned `heading` (within ±2π), on foot and out of any fight.
    pub fn new(position: [f32; 3], heading: f32) -> Result<Self, Error> {
        if !finite(&position) || !heading.is_finite() || heading.abs() > TAU {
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

    /// The same pose at `position`, turned `heading` (within ±2π).
    pub fn moved_to(self, position: [f32; 3], heading: f32) -> Result<Self, Error> {
        let moved = Self::new(position, heading)?;
        Ok(Self {
            position: moved.position,
            heading: moved.heading,
            ..self
        })
    }

    /// The same pose moving as `action` says. Unknown flags are kept; [`crate::state`] drops
    /// them when it packs the sample.
    pub fn with_action(self, action: Action) -> Result<Self, Error> {
        if !finite(&action.velocity) {
            return Err(Error::BadFrame);
        }
        Ok(Self { action, ..self })
    }

    /// The same pose with the character's model key.
    pub const fn with_model(self, model: u64) -> Self {
        Self { model, ..self }
    }

    /// The same pose in `ride` (`None`: on foot).
    pub fn with_ride(self, ride: Option<Ride>) -> Result<Self, Error> {
        if ride.is_some_and(|ride| !ride.valid()) {
            return Err(Error::BadFrame);
        }
        Ok(Self { ride, ..self })
    }

    /// The same pose in `combat` (`None`: none).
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

/// A player's latest sample, numbered by their own game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub sequence: u32,
    /// `None` while the character is still loading, or after it left the world.
    pub transform: Option<Transform>,
}

impl Motion {
    /// Whether this sample came after `old` (`newer` of their numbers).
    pub const fn is_newer_than(self, old: Self) -> bool {
        newer(self.sequence, old.sequence)
    }
}

/// Whether the wrapping counter `a` is ahead of `b`: less than half the counter's range ahead.
pub(crate) const fn newer(a: u32, b: u32) -> bool {
    let ahead = a.wrapping_sub(b);
    ahead != 0 && ahead < 1 << 31
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_velocity_gives_the_gait_of_its_speed_over_the_ground() {
        assert_eq!(
            Gait::of_velocity([0.1, 0.0, -3.0]),
            Gait::Still,
            "falling is not walking"
        );
        assert_eq!(Gait::of_velocity([1.2, 0.5, 0.0]), Gait::Walk);
        assert_eq!(Gait::of_velocity([0.0, 4.0, 0.0]), Gait::Run);
        assert_eq!(Gait::of_velocity([6.0, 0.0, 0.0]), Gait::Sprint);
    }

    #[test]
    fn sequences_wrap() {
        assert!(newer(1, 0));
        assert!(newer(0, u32::MAX));
        assert!(!newer(0, 0));
        assert!(!newer(0, 1));
    }

    #[test]
    fn rides_and_combat_out_of_range_are_refused() {
        let pose = Transform::new([1.0, 2.0, 3.0], 0.5).unwrap();
        let ride = Ride {
            model: 0xABCD,
            seat: DRIVER,
            position: [1.0, 2.0, 3.0],
            rotation: [0.0, 0.0, 90.0],
            velocity: [0.0; 3],
        };
        for seat in [DRIVER, 0, MAX_SEAT] {
            let ride = Ride { seat, ..ride };
            assert_eq!(pose.with_ride(Some(ride)).unwrap().ride(), Some(ride));
        }
        for bad in [
            Ride { seat: 16, ..ride },
            Ride { seat: -2, ..ride },
            Ride { model: 0, ..ride },
            Ride {
                velocity: [f32::INFINITY, 0.0, 0.0],
                ..ride
            },
            Ride {
                rotation: [0.0, f32::NAN, 0.0],
                ..ride
            },
        ] {
            assert!(pose.with_ride(Some(bad)).is_err(), "{bad:?}");
        }
        assert_eq!(pose.with_ride(None).unwrap().ride(), None);

        let combat = Combat {
            weapon: 7,
            health: 900,
            max_health: 200,
            aim: None,
        };
        assert_eq!(
            pose.with_combat(Some(combat)).unwrap().combat(),
            Some(combat)
        );
        let aimed = Combat {
            aim: Some([1.0, f32::NAN, 0.0]),
            ..combat
        };
        assert!(pose.with_combat(Some(aimed)).is_err());

        assert!(Transform::new([f32::NAN, 0.0, 0.0], 0.0).is_err());
        assert!(Transform::new([0.0; 3], 7.0).is_err());
        assert!(Transform::new([0.0; 3], f32::INFINITY).is_err());
        assert_eq!(Transform::new([0.0; 3], TAU).unwrap().heading(), TAU);
        assert!(Transform::new([0.0; 3], -TAU).is_ok());
        let moving = Action {
            velocity: [f32::NAN, 0.0, 0.0],
            ..Action::default()
        };
        assert!(pose.with_action(moving).is_err());
    }

    #[test]
    fn flags_and_seats_read_as_they_say() {
        let action = Action {
            flags: action::AIMING | action::IN_VEHICLE,
            ..Action::default()
        };
        assert!(action.has(action::AIMING));
        assert!(action.has(action::AIMING | action::DEAD));
        assert!(!action.has(action::DEAD));
        let ride = Ride {
            model: 1,
            seat: DRIVER,
            position: [0.0; 3],
            rotation: [0.0; 3],
            velocity: [0.0; 3],
        };
        assert!(ride.drives());
        assert!(!Ride { seat: 0, ..ride }.drives());
        let pose = Transform::new([1.0, 2.0, 3.0], 1.0).unwrap();
        let older = Motion {
            sequence: u32::MAX,
            transform: Some(pose),
        };
        let newer_one = Motion {
            sequence: 0,
            transform: None,
        };
        assert!(newer_one.is_newer_than(older));
        assert!(!older.is_newer_than(newer_one));
    }
}
