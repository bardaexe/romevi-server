//! One versioned sample of a local player's avatar as seen by the title.
//!
//! Protocol 8 adds two optional parts to the pose, each one field on the
//! wire (sub-fields separated by `,`, `-` for none): the vehicle the player
//! sits in ([`Ride`]) and their fighting state ([`Combat`]). Floats are the
//! 8 hex digits of their bits, as everywhere in this protocol.

use crate::{Error, parse_field};

/// How a player on foot moves, as their own game reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gait {
    #[default]
    Still,
    Walk,
    Run,
    Sprint,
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
    /// In combat with someone (a hostile report: with the reporting player).
    pub const IN_COMBAT: u16 = 1 << 8;
}

/// Movement and state beside the pose: world velocity in units per second,
/// the gait and [`action`] flags.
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

/// The vehicle a player (or a reported hostile) sits in, as their own game
/// has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ride {
    /// The title's model key of the vehicle.
    pub model: u64,
    /// [`DRIVER`], or a passenger seat from 0.
    pub seat: i8,
    pub position: [f32; 3],
    /// As the title's script commands give it (rotation order 2): pitch,
    /// roll, yaw. The receiving title takes it back in the same unit.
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

/// The highest wanted level a report may carry.
pub const MAX_WANTED: u8 = 10;

/// A player's fighting state, as their own game has it. Aiming, shooting,
/// death and ragdoll are [`action`] flags beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Combat {
    /// Wanted stars, 0 to [`MAX_WANTED`].
    pub wanted: u8,
    /// The title's hash of the weapon in hand; 0 for none or unknown.
    pub weapon: u32,
    /// The title's health of the character.
    pub health: u16,
    /// The world point aimed at, while aiming or shooting.
    pub aim: Option<[f32; 3]>,
}

impl Combat {
    fn valid(&self) -> bool {
        self.wanted <= MAX_WANTED && self.aim.is_none_or(|aim| aim.iter().all(|v| v.is_finite()))
    }
}

/// Position in title world units and an angle in radians about the world up
/// axis, with what the player is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    position: [f32; 3],
    heading: f32,
    action: Action,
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

    /// The same pose in `ride` (or on foot); a ride with no model, a seat
    /// out of range or a non-finite number is refused.
    pub fn with_ride(self, ride: Option<Ride>) -> Result<Self, Error> {
        if ride.is_some_and(|ride| !ride.valid()) {
            return Err(Error::BadFrame);
        }
        Ok(Self { ride, ..self })
    }

    /// The same pose with `combat`; a wanted level over [`MAX_WANTED`] or a
    /// non-finite aim point is refused.
    pub fn with_combat(self, combat: Option<Combat>) -> Result<Self, Error> {
        if combat.is_some_and(|combat| !combat.valid()) {
            return Err(Error::BadFrame);
        }
        Ok(Self { combat, ..self })
    }

    pub const fn action(self) -> Action {
        self.action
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

    /// Read the fields [`Transform::write`] writes, after `first` (the x).
    pub fn parse<'a>(
        first: &str,
        fields: &mut impl Iterator<Item = &'a str>,
    ) -> Result<Self, Error> {
        let mut next = || fields.next().ok_or(Error::BadFrame);
        let position = [decode(first)?, decode(next()?)?, decode(next()?)?];
        let heading = decode(next()?)?;
        let velocity = [decode(next()?)?, decode(next()?)?, decode(next()?)?];
        let gait = match next()? {
            "0" => Gait::Still,
            "1" => Gait::Walk,
            "2" => Gait::Run,
            "3" => Gait::Sprint,
            _ => return Err(Error::BadFrame),
        };
        let flags = u16::from_str_radix(next()?, 16).map_err(|_| Error::BadFrame)?;
        let ride = parse_ride(next()?)?;
        let combat = parse_combat(next()?)?;
        Transform::new(position, heading)?
            .with_action(Action {
                velocity,
                gait,
                flags,
            })?
            .with_ride(ride)?
            .with_combat(combat)
    }

    /// Write the pose's fields, each after `separator`.
    pub fn write(self, separator: char, output: &mut String) -> Result<(), Error> {
        use std::fmt::Write as _;
        let [x, y, z] = self.position;
        let Action {
            velocity: [vx, vy, vz],
            gait,
            flags,
        } = self.action;
        for value in [x, y, z, self.heading, vx, vy, vz] {
            write!(output, "{separator}{:08x}", value.to_bits()).map_err(|_| Error::BadFrame)?;
        }
        write!(
            output,
            "{separator}{}{separator}{flags:x}{separator}",
            gait as u8
        )
        .map_err(|_| Error::BadFrame)?;
        write_ride(self.ride, output)?;
        output.push(separator);
        write_combat(self.combat, output)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub sequence: u32,
    /// Absent when the local avatar is still loading or has left the world.
    pub transform: Option<Transform>,
}

impl Motion {
    pub fn parse<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Result<Self, Error> {
        let sequence = parse_field(fields.next())?;
        let transform = match fields.next() {
            Some("-") => None,
            Some(x) => Some(Transform::parse(x, fields)?),
            None => return Err(Error::BadFrame),
        };
        Ok(Self {
            sequence,
            transform,
        })
    }

    /// Sequence numbers wrap; a sample is newer when it is less than half the
    /// range ahead.
    pub const fn is_newer_than(self, old: Self) -> bool {
        let distance = self.sequence.wrapping_sub(old.sequence);
        distance > 0 && distance < (1 << 31)
    }

    pub fn write(self, separator: char, output: &mut String) -> Result<(), Error> {
        use std::fmt::Write as _;
        write!(output, "{separator}{}", self.sequence).map_err(|_| Error::BadFrame)?;
        match self.transform {
            Some(transform) => transform.write(separator, output),
            None => {
                output.push(separator);
                output.push('-');
                Ok(())
            }
        }
    }
}

/// The most hostiles one player reports, and the most a player is sent.
pub const MAX_HOSTILES: usize = 8;
pub const MAX_HOSTILES_SHOWN: usize = 16;

/// Someone in the reporting player's world who fights that player (police,
/// an attacker), as that player's game sees them. Other players are shown a
/// stand-in of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hostile {
    /// The reporting game's own number for them, stable while they live
    /// there; it only tells reports of the same one apart.
    pub id: u32,
    /// The title's model key of the character.
    pub model: u64,
    /// Where they are and what they do; a [`Ride`] when in a vehicle, a
    /// [`Combat`] with what they aim at.
    pub transform: Transform,
}

impl Hostile {
    /// `id:model:` and the pose, with `:` between every field.
    pub fn write(self, output: &mut String) -> Result<(), Error> {
        use std::fmt::Write as _;
        write!(output, "{}:{:x}", self.id, self.model).map_err(|_| Error::BadFrame)?;
        self.transform.write(':', output)
    }

    /// Read one token [`Hostile::write`] wrote.
    pub fn parse(token: &str) -> Result<Self, Error> {
        let mut fields = token.split(':');
        let id = parse_field(fields.next())?;
        let model = u64::from_str_radix(fields.next().ok_or(Error::BadFrame)?, 16)
            .map_err(|_| Error::BadFrame)?;
        let first = fields.next().ok_or(Error::BadFrame)?;
        let transform = Transform::parse(first, &mut fields)?;
        if model == 0 || fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        Ok(Self {
            id,
            model,
            transform,
        })
    }
}

fn write_ride(ride: Option<Ride>, output: &mut String) -> Result<(), Error> {
    use std::fmt::Write as _;
    let Some(ride) = ride else {
        output.push('-');
        return Ok(());
    };
    write!(output, "{:x},{}", ride.model, ride.seat).map_err(|_| Error::BadFrame)?;
    for value in ride
        .position
        .iter()
        .chain(&ride.rotation)
        .chain(&ride.velocity)
    {
        write!(output, ",{:08x}", value.to_bits()).map_err(|_| Error::BadFrame)?;
    }
    Ok(())
}

fn parse_ride(field: &str) -> Result<Option<Ride>, Error> {
    if field == "-" {
        return Ok(None);
    }
    let parts: Vec<&str> = field.split(',').collect();
    let [model, seat, numbers @ ..] = parts.as_slice() else {
        return Err(Error::BadFrame);
    };
    if numbers.len() != 9 {
        return Err(Error::BadFrame);
    }
    let model = u64::from_str_radix(model, 16).map_err(|_| Error::BadFrame)?;
    let seat = parse_field(Some(*seat))?;
    let mut values = [0.0_f32; 9];
    for (value, field) in values.iter_mut().zip(numbers) {
        *value = decode(field)?;
    }
    let three = |at: usize| [values[at], values[at + 1], values[at + 2]];
    Ok(Some(Ride {
        model,
        seat,
        position: three(0),
        rotation: three(3),
        velocity: three(6),
    }))
}

fn write_combat(combat: Option<Combat>, output: &mut String) -> Result<(), Error> {
    use std::fmt::Write as _;
    let Some(combat) = combat else {
        output.push('-');
        return Ok(());
    };
    write!(
        output,
        "{},{:x},{}",
        combat.wanted, combat.weapon, combat.health
    )
    .map_err(|_| Error::BadFrame)?;
    match combat.aim {
        Some([x, y, z]) => write!(
            output,
            ",{:08x},{:08x},{:08x}",
            x.to_bits(),
            y.to_bits(),
            z.to_bits()
        ),
        None => write!(output, ",-"),
    }
    .map_err(|_| Error::BadFrame)
}

fn parse_combat(field: &str) -> Result<Option<Combat>, Error> {
    if field == "-" {
        return Ok(None);
    }
    let parts: Vec<&str> = field.split(',').collect();
    let (head, aim) = match parts.as_slice() {
        [wanted, weapon, health, "-"] => ([*wanted, *weapon, *health], None),
        [wanted, weapon, health, x, y, z] => (
            [*wanted, *weapon, *health],
            Some([decode(x)?, decode(y)?, decode(z)?]),
        ),
        _ => return Err(Error::BadFrame),
    };
    Ok(Some(Combat {
        wanted: parse_field(Some(head[0]))?,
        weapon: u32::from_str_radix(head[1], 16).map_err(|_| Error::BadFrame)?,
        health: parse_field(Some(head[2]))?,
        aim,
    }))
}

fn decode(field: &str) -> Result<f32, Error> {
    if field.len() != 8 {
        return Err(Error::BadFrame);
    }
    let bits = u32::from_str_radix(field, 16).map_err(|_| Error::BadFrame)?;
    Ok(f32::from_bits(bits))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Transform {
        let action = Action {
            velocity: [4.2, -1.0, 0.5],
            gait: Gait::Sprint,
            flags: action::JUMPING | action::IN_VEHICLE,
        };
        let ride = Ride {
            model: 0xdead_beef_1234,
            seat: DRIVER,
            position: [1.0, 2.0, 3.5],
            rotation: [0.1, -0.2, 3.0],
            velocity: [20.0, 0.0, -1.0],
        };
        let combat = Combat {
            wanted: 3,
            weapon: 0x1b06_d571,
            health: 175,
            aim: Some([10.0, 20.0, 1.5]),
        };
        Transform::new([1.0, 2.0, 3.0], 0.5)
            .unwrap()
            .with_action(action)
            .unwrap()
            .with_ride(Some(ride))
            .unwrap()
            .with_combat(Some(combat))
            .unwrap()
    }

    #[test]
    fn a_pose_carries_its_action_ride_and_combat_both_ways() {
        let unarmed = full()
            .with_combat(Some(Combat {
                aim: None,
                ..full().combat().unwrap()
            }))
            .unwrap();
        let on_foot = full().with_ride(None).unwrap().with_combat(None).unwrap();
        for transform in [full(), unarmed, on_foot] {
            let motion = Motion {
                sequence: 9,
                transform: Some(transform),
            };
            for separator in [' ', ':'] {
                let mut out = String::new();
                motion.write(separator, &mut out).unwrap();
                assert!(!out.contains(' ') || separator == ' ', "{out}");
                let back = Motion::parse(&mut out.split(separator).skip(1)).unwrap();
                assert_eq!(back.sequence, 9);
                assert_eq!(back.transform, Some(transform));
            }
        }
        let gone = Motion {
            sequence: 3,
            transform: None,
        };
        let mut out = String::new();
        gone.write(' ', &mut out).unwrap();
        assert_eq!(out, " 3 -");
        assert_eq!(Motion::parse(&mut out.split(' ').skip(1)).unwrap(), gone);
    }

    #[test]
    fn a_pose_without_the_protocol_8_fields_is_refused() {
        let mut out = String::new();
        let old = Motion {
            sequence: 1,
            transform: Some(Transform::new([0.0; 3], 0.0).unwrap()),
        };
        old.write(' ', &mut out).unwrap();
        // Protocol 7 ended after the flags: two fields fewer.
        let fields: Vec<&str> = out.split(' ').skip(1).collect();
        assert!(Motion::parse(&mut fields[..fields.len() - 2].iter().copied()).is_err());
        assert!(Motion::parse(&mut fields[..5].iter().copied()).is_err());
        assert!(
            Transform::new([0.0; 3], 0.0)
                .unwrap()
                .with_action(Action {
                    velocity: [f32::NAN, 0.0, 0.0],
                    ..Action::default()
                })
                .is_err()
        );
    }

    #[test]
    fn rides_and_combat_out_of_range_are_refused() {
        let pose = Transform::new([0.0; 3], 0.0).unwrap();
        let ride = full().ride().unwrap();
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
        let combat = full().combat().unwrap();
        for bad in [
            Combat {
                wanted: MAX_WANTED + 1,
                ..combat
            },
            Combat {
                aim: Some([f32::NAN, 0.0, 0.0]),
                ..combat
            },
        ] {
            assert!(pose.with_combat(Some(bad)).is_err(), "{bad:?}");
        }
        for field in ["", "1,2", "x,0,0,-", "1,0,0,00000000", "1,0,0,-,-"] {
            assert!(parse_combat(field).is_err(), "{field}");
        }
        for field in ["", "5", "5,-1,00000000"] {
            assert!(parse_ride(field).is_err(), "{field}");
        }
    }

    #[test]
    fn a_hostile_is_one_token() {
        let hostile = Hostile {
            id: 0x4_0012,
            model: 0x9a3f_11,
            transform: full(),
        };
        let mut out = String::new();
        hostile.write(&mut out).unwrap();
        assert!(!out.contains(' '));
        assert_eq!(Hostile::parse(&out).unwrap(), hostile);
        assert!(Hostile::parse(&format!("{out}:extra")).is_err());
        assert!(Hostile::parse(&out.replacen("9a3f11", "0", 1)).is_err());
    }
}
