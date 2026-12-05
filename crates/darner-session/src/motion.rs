//! One versioned sample of a local player's avatar as seen by the title.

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

/// Position in title world units and an angle in radians about the world up
/// axis, with what the player is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    position: [f32; 3],
    heading: f32,
    action: Action,
}

impl Transform {
    pub fn new(position: [f32; 3], heading: f32) -> Result<Self, Error> {
        if position.iter().any(|coordinate| !coordinate.is_finite())
            || !heading.is_finite()
            || heading.abs() > std::f32::consts::TAU
        {
            return Err(Error::BadFrame);
        }
        Ok(Self { position, heading, action: Action::default() })
    }

    /// The same pose with `action` (non-finite velocity is refused).
    pub fn with_action(self, action: Action) -> Result<Self, Error> {
        if action.velocity.iter().any(|v| !v.is_finite()) {
            return Err(Error::BadFrame);
        }
        Ok(Self { action, ..self })
    }

    pub const fn action(self) -> Action {
        self.action
    }

    pub const fn position(self) -> [f32; 3] {
        self.position
    }

    pub const fn heading(self) -> f32 {
        self.heading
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
            Some(x) => {
                let mut next = || fields.next().ok_or(Error::BadFrame);
                let position = [decode(x)?, decode(next()?)?, decode(next()?)?];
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
                Some(Transform::new(position, heading)?.with_action(Action { velocity, gait, flags })?)
            }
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
        write!(output, "{separator}{}{separator}", self.sequence).map_err(|_| Error::BadFrame)?;
        if let Some(transform) = self.transform {
            let [x, y, z] = transform.position;
            let heading = transform.heading;
            let Action { velocity: [vx, vy, vz], gait, flags } = transform.action;
            write!(
                output,
                "{:08x}{separator}{:08x}{separator}{:08x}{separator}{:08x}{separator}{:08x}{separator}{:08x}{separator}{:08x}{separator}{}{separator}{:x}",
                x.to_bits(),
                y.to_bits(),
                z.to_bits(),
                heading.to_bits(),
                vx.to_bits(),
                vy.to_bits(),
                vz.to_bits(),
                gait as u8,
                flags,
            )
            .map_err(|_| Error::BadFrame)
        } else {
            output.push('-');
            Ok(())
        }
    }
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

    #[test]
    fn a_pose_carries_its_action_both_ways() {
        let action = Action { velocity: [4.2, -1.0, 0.5], gait: Gait::Sprint, flags: action::JUMPING | action::IN_AIR };
        let transform = Transform::new([1.0, 2.0, 3.0], 0.5).unwrap().with_action(action).unwrap();
        let motion = Motion { sequence: 9, transform: Some(transform) };
        for separator in [' ', ':'] {
            let mut out = String::new();
            motion.write(separator, &mut out).unwrap();
            let back = Motion::parse(&mut out.split(separator).skip(1)).unwrap();
            assert_eq!(back.sequence, 9);
            assert_eq!(back.transform, Some(transform));
            assert!(back.transform.unwrap().action().has(action::JUMPING));
        }
    }

    #[test]
    fn a_pose_without_action_fields_is_refused() {
        let mut out = String::new();
        let old = Motion { sequence: 1, transform: Some(Transform::new([0.0; 3], 0.0).unwrap()) };
        old.write(' ', &mut out).unwrap();
        let fields: Vec<&str> = out.split(' ').skip(1).take(5).collect();
        assert!(Motion::parse(&mut fields.into_iter()).is_err());
        assert!(Transform::new([0.0; 3], 0.0).unwrap().with_action(Action { velocity: [f32::NAN, 0.0, 0.0], ..Action::default() }).is_err());
    }
}
