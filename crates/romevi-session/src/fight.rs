//! Fights between the players' worlds (protocol 9).
//!
//! A game reports what it saw hit, as [`Hit`]s; the server decides what each
//! hit does, keeps every player's health and wanted level, and tells each
//! game the outcome in its `STATE`: the server's health and wanted level in
//! the player's own pose, a [`Wound`] for each hit on a character that
//! game owns, and [`Snapshot::police_by`](crate::Snapshot) when another
//! player's game runs the police in the area.

use crate::{Error, PlayerId, parse_field};

/// The most hits one `HITS` request carries.
pub const MAX_HITS: usize = 8;
/// The most damage one reported hit may name.
pub const MAX_HIT: u16 = 1000;
/// The most wounds one `STATE` carries.
pub const MAX_WOUNDS: usize = 16;

/// What a game saw hit, with the health the hit took there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The local player hit `0`'s stand-in.
    Player(PlayerId, u16),
    /// The local player hit hostile `id` that `owner`'s game reported.
    Hostile {
        owner: PlayerId,
        id: u32,
        amount: u16,
    },
    /// Someone of the local world (a police officer, an attacker) hit `0`'s
    /// stand-in.
    Local(PlayerId, u16),
}

impl Hit {
    pub const fn amount(self) -> u16 {
        match self {
            Self::Player(_, amount) | Self::Local(_, amount) | Self::Hostile { amount, .. } => {
                amount
            }
        }
    }

    /// `p<id>:<amount>`, `h<owner>:<id>:<amount>` or `l<id>:<amount>`.
    pub fn write(self, output: &mut String) -> Result<(), Error> {
        use std::fmt::Write as _;
        match self {
            Self::Player(id, amount) => write!(output, "p{id}:{amount}"),
            Self::Hostile { owner, id, amount } => write!(output, "h{owner}:{id}:{amount}"),
            Self::Local(id, amount) => write!(output, "l{id}:{amount}"),
        }
        .map_err(|_| Error::BadFrame)
    }

    /// Read one token [`Hit::write`] wrote; no damage and too much are refused.
    pub fn parse(token: &str) -> Result<Self, Error> {
        let mut kind = token.chars();
        let first = kind.next().ok_or(Error::BadFrame)?;
        let mut fields = kind.as_str().split(':');
        let player = PlayerId::new(parse_field(fields.next())?);
        let hit = match first {
            'p' => Self::Player(player, parse_field(fields.next())?),
            'l' => Self::Local(player, parse_field(fields.next())?),
            'h' => Self::Hostile {
                owner: player,
                id: parse_field(fields.next())?,
                amount: parse_field(fields.next())?,
            },
            _ => return Err(Error::BadFrame),
        };
        if fields.next().is_some() || !(1..=MAX_HIT).contains(&hit.amount()) {
            return Err(Error::BadFrame);
        }
        Ok(hit)
    }
}

/// Damage the server orders on a hostile the receiving game reported, from
/// another player's hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wound {
    pub id: u32,
    pub amount: u16,
}

impl Wound {
    /// The `STATE` token: ` *<id>:<amount>`.
    pub fn write(self, output: &mut String) -> Result<(), Error> {
        use std::fmt::Write as _;
        write!(output, " *{}:{}", self.id, self.amount).map_err(|_| Error::BadFrame)
    }

    pub(crate) fn parse(token: &str) -> Result<Self, Error> {
        let (id, amount) = token
            .strip_prefix('*')
            .and_then(|t| t.split_once(':'))
            .ok_or(Error::BadFrame)?;
        let wound = Self {
            id: parse_field(Some(id))?,
            amount: parse_field(Some(amount))?,
        };
        if !(1..=MAX_HIT).contains(&wound.amount) {
            return Err(Error::BadFrame);
        }
        Ok(wound)
    }
}

/// The `STATE` token that names whose game runs the viewer's police: ` ^<id>`.
pub fn write_police_by(id: PlayerId, output: &mut String) -> Result<(), Error> {
    use std::fmt::Write as _;
    write!(output, " ^{id}").map_err(|_| Error::BadFrame)
}

pub(crate) fn parse_police_by(token: &str) -> Result<PlayerId, Error> {
    Ok(PlayerId::new(parse_field(token.strip_prefix('^'))?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_and_wounds_are_tokens_both_ways() {
        let id = PlayerId::new(4);
        for hit in [
            Hit::Player(id, 30),
            Hit::Hostile {
                owner: id,
                id: 0x4_0012,
                amount: 1000,
            },
            Hit::Local(id, 1),
        ] {
            let mut out = String::new();
            hit.write(&mut out).unwrap();
            assert!(!out.contains(' '));
            assert_eq!(Hit::parse(&out).unwrap(), hit);
        }
        for bad in ["p4:0", "p4:1001", "x4:3", "h4:3", "p4:3:1", "p:3", ""] {
            assert!(Hit::parse(bad).is_err(), "{bad}");
        }
        let wound = Wound { id: 7, amount: 25 };
        let mut out = String::new();
        wound.write(&mut out).unwrap();
        assert_eq!(Wound::parse(out.trim_start()).unwrap(), wound);
        assert!(Wound::parse("*7:0").is_err());
        let mut out = String::new();
        write_police_by(id, &mut out).unwrap();
        assert_eq!(parse_police_by(out.trim_start()).unwrap(), id);
    }
}
