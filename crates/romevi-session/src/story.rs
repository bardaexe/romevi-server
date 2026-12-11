//! The Story state the server sends in `STATE`: the cast, the checkpoint and
//! each role's character. The client only reads it; the server decides it.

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

impl StoryCharacter {
    /// The wire name, `-` for none.
    pub const fn wire(character: Option<Self>) -> &'static str {
        match character {
            Some(Self::Jason) => "jason",
            Some(Self::Lucia) => "lucia",
            None => "-",
        }
    }

    fn parse(field: Option<&str>) -> Result<Option<Self>, Error> {
        match field {
            Some("jason") => Ok(Some(Self::Jason)),
            Some("lucia") => Ok(Some(Self::Lucia)),
            Some("-") => Ok(None),
            _ => Err(Error::BadFrame),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoryState {
    pub cast: StoryCast,
    pub checkpoint: Option<StoryCheckpoint>,
    /// The host's and the guest's character, as the server sent them.
    pub characters: [Option<StoryCharacter>; 2],
}

impl StoryState {
    /// The character the server gave this role, if any.
    pub const fn character(&self, role: Role) -> Option<StoryCharacter> {
        match role {
            Role::Host => self.characters[0],
            Role::Guest => self.characters[1],
        }
    }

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
        let host = StoryCharacter::parse(fields.next())?;
        let guest = StoryCharacter::parse(fields.next())?;
        Ok(Self { cast, checkpoint, characters: [host, guest] })
    }
}
