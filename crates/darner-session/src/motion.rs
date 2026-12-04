//! One versioned sample of a local player's avatar as seen by the title.

use crate::{Error, parse_field};

/// Position in title world units and an angle in radians about the world up axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    position: [f32; 3],
    heading: f32,
}

impl Transform {
    pub fn new(position: [f32; 3], heading: f32) -> Result<Self, Error> {
        if position.iter().any(|coordinate| !coordinate.is_finite())
            || !heading.is_finite()
            || heading.abs() > std::f32::consts::TAU
        {
            return Err(Error::BadFrame);
        }
        Ok(Self { position, heading })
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
            Some(x) => Some(Transform::new(
                [
                    decode(x)?,
                    decode(fields.next().ok_or(Error::BadFrame)?)?,
                    decode(fields.next().ok_or(Error::BadFrame)?)?,
                ],
                decode(fields.next().ok_or(Error::BadFrame)?)?,
            )?),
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
            write!(
                output,
                "{:08x}{separator}{:08x}{separator}{:08x}{separator}{:08x}",
                x.to_bits(),
                y.to_bits(),
                z.to_bits(),
                heading.to_bits(),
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
