//! The Story state the server sends in `STATE`: the cast it decided and the
//! checkpoint it accepted. The client only reads it; the server writes it
//! (`darner-session-server`).
//!
//! shortcut: the client still maps the cast to each role's character
//! (`StoryCast::character`). Moving that to the server needs `STATE` to carry
//! each player's character (docs/coop-server-authority.md, 2.2 B).

use crate::{Error, Role, StoryCheckpoint, parse_field};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoryCast {
    #[default]
    Prologue,
    LuciaSolo,
    Duo,
    DuoLuciaHost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoryCharacter {
    Jason,
    Lucia,
}

impl StoryCast {
    pub const fn character(self, role: Role) -> Option<StoryCharacter> {
        match (self, role) {
            (Self::LuciaSolo, Role::Guest) => None,
            (Self::LuciaSolo | Self::DuoLuciaHost, Role::Host) | (Self::Duo, Role::Guest) => {
                Some(StoryCharacter::Lucia)
            }
            _ => Some(StoryCharacter::Jason),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoryState {
    pub cast: StoryCast,
    pub checkpoint: Option<StoryCheckpoint>,
}

impl StoryState {
    pub fn parse<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Result<Self, Error> {
        let cast = match fields.next() {
            Some("prologue") => StoryCast::Prologue,
            Some("lucia-solo") => StoryCast::LuciaSolo,
            Some("duo") => StoryCast::Duo,
            Some("duo-lucia-host") => StoryCast::DuoLuciaHost,
            _ => return Err(Error::BadFrame),
        };
        let checkpoint = match fields.next() {
            Some("-") => None,
            Some(mission) => Some(StoryCheckpoint {
                mission: parse_field(Some(mission))?,
                checkpoint: parse_field(fields.next())?,
            }),
            None => return Err(Error::BadFrame),
        };
        Ok(Self { cast, checkpoint })
    }
}
