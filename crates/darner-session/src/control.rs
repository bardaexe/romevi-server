//! What the Story host's title reports about the protagonist it controls.
//!
//! The host reports only its observation: which protagonist model its local
//! avatar uses, and a counter that changes whenever that avatar is replaced.
//! The server combines the report with the motion it already receives and
//! decides the cast (`darner-session-server`). Nothing in this message says
//! which cast follows from it.

use std::fmt::Write as _;

use crate::{Error, StoryCharacter, parse_field};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Control {
    /// Changes whenever the local avatar entity or its protagonist changes,
    /// including after a period with no avatar. It wraps, and the server only
    /// compares it for equality.
    pub sequence: u32,
    /// None while the avatar is loading, absent, or not a protagonist.
    pub character: Option<StoryCharacter>,
}

impl Control {
    pub fn parse<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Result<Self, Error> {
        let sequence = parse_field(fields.next())?;
        let character = match fields.next() {
            Some("jason") => Some(StoryCharacter::Jason),
            Some("lucia") => Some(StoryCharacter::Lucia),
            Some("-") => None,
            _ => return Err(Error::BadFrame),
        };
        Ok(Self {
            sequence,
            character,
        })
    }

    pub fn write(self, frame: &mut String) -> Result<(), Error> {
        let character = match self.character {
            Some(StoryCharacter::Jason) => "jason",
            Some(StoryCharacter::Lucia) => "lucia",
            None => "-",
        };
        write!(frame, " {} {character}", self.sequence).map_err(|_| Error::BadFrame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_round_trips_every_character() {
        for character in [None, Some(StoryCharacter::Jason), Some(StoryCharacter::Lucia)] {
            let control = Control {
                sequence: u32::MAX,
                character,
            };
            let mut frame = String::new();
            control.write(&mut frame).expect("ascii frame");
            let parsed = Control::parse(&mut frame.split_whitespace()).expect("valid control");
            assert_eq!(parsed, control);
        }
    }

    #[test]
    fn control_rejects_unknown_characters_and_missing_fields() {
        for frame in ["1 trevor", "1", "", "x jason"] {
            assert!(Control::parse(&mut frame.split_whitespace()).is_err());
        }
    }
}
