// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How far the server holds a door of the map open, and how it gets there (protocol 40).
//!
//! There is no clock the games share. A door on its way is said as where it is and how long it still
//! takes, again about once a second: each game goes on from where its own door is and arrives with
//! the others, and a game that comes in between starts where the door is by then.

use crate::Error;
use crate::state::packed::{Reader, Writer};

/// Wide open, in percent. Below 0 a hinged door is open the other way.
pub const WIDE: i8 = 100;
/// The longest a door may take, in milliseconds.
pub const LONGEST_MS: u16 = 60_000;

/// How a door gets to where it is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// It is there.
    Rest,
    /// As the game moves such a door itself.
    Own,
    /// Evenly: it was at `from` percent when this was said, and takes `left` milliseconds more.
    Timed { from: i8, left: u16 },
}

/// A door the server holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// How far open, in percent: 0 shut, ±[`WIDE`] wide open.
    pub open: i8,
    pub pace: Pace,
}

/// The byte before a held door: whether it is held, and its pace.
mod code {
    pub const FREE: u8 = 0;
    pub const REST: u8 = 1;
    pub const OWN: u8 = 2;
    pub const TIMED: u8 = 3;
}

fn within(open: i8) -> bool {
    (-WIDE..=WIDE).contains(&open)
}

impl Held {
    /// Whether every part is within its limits.
    pub fn valid(&self) -> bool {
        let pace = match self.pace {
            Pace::Rest | Pace::Own => true,
            Pace::Timed { from, left } => within(from) && left <= LONGEST_MS,
        };
        within(self.open) && pace
    }
}

/// A door's hash in the game's door system, and how it is held.
pub(crate) fn write(out: &mut Writer, door: u32, held: Option<Held>) {
    out.u32(door);
    let Some(held) = held else {
        out.u8(code::FREE);
        return;
    };
    out.u8(match held.pace {
        Pace::Rest => code::REST,
        Pace::Own => code::OWN,
        Pace::Timed { .. } => code::TIMED,
    });
    out.u8(held.open as u8);
    if let Pace::Timed { from, left } = held.pace {
        out.u8(from as u8);
        out.u16(left);
    }
}

/// [`write`]'s inverse; a door past its limits is a bad frame.
pub(crate) fn read(input: &mut Reader<'_>) -> Result<(u32, Option<Held>), Error> {
    let door = input.u32()?;
    let code = input.u8()?;
    if code == code::FREE {
        return Ok((door, None));
    }
    let open = input.u8()? as i8;
    let pace = match code {
        code::REST => Pace::Rest,
        code::OWN => Pace::Own,
        code::TIMED => Pace::Timed {
            from: input.u8()? as i8,
            left: input.u16()?,
        },
        _ => return Err(Error::BadFrame),
    };
    let held = Held { open, pace };
    if held.valid() {
        Ok((door, Some(held)))
    } else {
        Err(Error::BadFrame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_door_is_read_back_and_one_past_its_limits_is_refused() {
        let held = |open, pace| Some(Held { open, pace });
        let timed = |from, left| Pace::Timed { from, left };
        for door in [
            None,
            held(0, Pace::Rest),
            held(-WIDE, Pace::Own),
            held(WIDE, timed(-25, LONGEST_MS)),
        ] {
            let mut out = Writer(Vec::new());
            write(&mut out, 0xD00D, door);
            assert_eq!(read(&mut Reader::new(&out.0)).unwrap(), (0xD00D, door));
        }
        for bad in [
            &[4, 0][..],
            &[1],
            &[1, 101],
            &[3, 0, 0x80, 0, 0],
            &[3, 0, 0, 0xFF, 0xFF],
        ] {
            let bytes = [&[7, 0, 0, 0], bad].concat();
            assert!(read(&mut Reader::new(&bytes)).is_err(), "{bad:?}");
        }
    }
}
