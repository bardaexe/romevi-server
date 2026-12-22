// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! The messages between the game and the anti-cheat program on a player's PC, over a private
//! pipe. The game speaks first and says its [`INTERFACE_VERSION`]; the other side answers
//! [`Message::Welcome`], or [`Message::Refused`] with its own version, and the game then runs as
//! without it. After that the anti-cheat asks and the game answers. Topics and bodies are its
//! own: a game that does not know a topic answers it with no body.
//!
//! On the pipe a message is its length (`u32`), then its bytes.

use std::io::{self, Read, Write};

use crate::codec::{Malformed, Reader, Writer};
use crate::{INTERFACE_VERSION, RECORD_MAX};

/// The most bytes before a body: the message's number, the id and the topic.
const HEAD: usize = 1 + 4 + 4;
/// The longest body, in bytes.
pub const BODY_MAX: usize = RECORD_MAX - HEAD;

// The messages' numbers on the pipe.
const HELLO: u8 = 1;
const WELCOME: u8 = 2;
const REFUSED: u8 = 3;
const ASK: u8 = 4;
const ANSWER: u8 = 5;
const BYE: u8 = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// The game's first message.
    Hello { version: u32 },
    /// The versions are equal.
    Welcome,
    /// They are not: the other side's version. Nothing follows.
    Refused { version: u32 },
    /// The anti-cheat asks the game something.
    Ask { id: u32, topic: u32, body: Vec<u8> },
    /// The game's answer to the question `id`; no body when the topic is not one it knows.
    Answer { id: u32, body: Option<Vec<u8>> },
    /// The side that sends it closes the pipe.
    Bye,
}

impl Message {
    fn body(&self) -> &[u8] {
        match self {
            Message::Ask { body, .. } => body,
            Message::Answer { body, .. } => body.as_deref().unwrap_or_default(),
            _ => &[],
        }
    }

    /// The message's bytes; none when its body is longer than [`BODY_MAX`].
    pub fn encode(&self) -> Option<Vec<u8>> {
        if self.body().len() > BODY_MAX {
            return None;
        }
        let mut out = Writer::default();
        match self {
            Message::Hello { version } => out.u8(HELLO).u32(*version),
            Message::Welcome => out.u8(WELCOME),
            Message::Refused { version } => out.u8(REFUSED).u32(*version),
            Message::Ask { id, topic, .. } => out.u8(ASK).u32(*id).u32(*topic),
            Message::Answer { id, body } => out.u8(ANSWER).u32(*id).u8(body.is_some().into()),
            Message::Bye => out.u8(BYE),
        };
        out.bytes(self.body());
        Some(out.finish())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let mut read = Reader::new(bytes);
        let message = match read.u8()? {
            HELLO => Message::Hello {
                version: read.u32()?,
            },
            WELCOME => Message::Welcome,
            REFUSED => Message::Refused {
                version: read.u32()?,
            },
            ASK => Message::Ask {
                id: read.u32()?,
                topic: read.u32()?,
                body: read.rest(BODY_MAX)?,
            },
            ANSWER => Message::Answer {
                id: read.u32()?,
                body: match read.bool()? {
                    true => Some(read.rest(BODY_MAX)?),
                    false => None,
                },
            },
            BYE => Message::Bye,
            _ => return Err(Malformed::Form),
        };
        read.end()?;
        Ok(message)
    }

    /// Writes the message to the pipe.
    pub fn send(&self, pipe: &mut impl Write) -> io::Result<()> {
        let bytes = self.encode().ok_or(io::ErrorKind::InvalidInput)?;
        let length = u32::try_from(bytes.len()).map_err(io::Error::other)?;
        pipe.write_all(&length.to_le_bytes())?;
        pipe.write_all(&bytes)?;
        pipe.flush()
    }

    /// Waits for the next message on the pipe. A length past [`RECORD_MAX`] is an error before
    /// anything of that size is made.
    pub fn receive(pipe: &mut impl Read) -> io::Result<Self> {
        let mut length = [0; 4];
        pipe.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length) as usize;
        if length > RECORD_MAX {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = vec![0; length];
        pipe.read_exact(&mut bytes)?;
        Self::decode(&bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

/// How the first two messages went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Greeting {
    /// The versions are equal: questions may follow.
    Agreed,
    /// The other side speaks this version. The pipe is of no more use.
    OtherVersion(u32),
}

/// The game's side of the greeting.
pub fn greet(pipe: &mut (impl Read + Write)) -> io::Result<Greeting> {
    Message::Hello {
        version: INTERFACE_VERSION,
    }
    .send(pipe)?;
    match Message::receive(pipe)? {
        Message::Welcome => Ok(Greeting::Agreed),
        Message::Refused { version } => Ok(Greeting::OtherVersion(version)),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// The other side's: it refuses a game of another version.
pub fn welcome(pipe: &mut (impl Read + Write)) -> io::Result<Greeting> {
    let Message::Hello { version } = Message::receive(pipe)? else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    if version == INTERFACE_VERSION {
        Message::Welcome.send(pipe)?;
        return Ok(Greeting::Agreed);
    }
    Message::Refused {
        version: INTERFACE_VERSION,
    }
    .send(pipe)?;
    Ok(Greeting::OtherVersion(version))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pipe whose other side already wrote `incoming`.
    struct Pipe {
        incoming: io::Cursor<Vec<u8>>,
        sent: Vec<u8>,
    }

    impl Pipe {
        fn holding(messages: &[Message]) -> Self {
            let mut incoming = Vec::new();
            for message in messages {
                message.send(&mut incoming).unwrap();
            }
            Self {
                incoming: io::Cursor::new(incoming),
                sent: Vec::new(),
            }
        }

        fn first_sent(&self) -> Message {
            Message::receive(&mut self.sent.as_slice()).unwrap()
        }
    }

    impl Read for Pipe {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            self.incoming.read(out)
        }
    }

    impl Write for Pipe {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.sent.write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn samples() -> Vec<Message> {
        vec![
            Message::Hello { version: 1 },
            Message::Welcome,
            Message::Refused { version: 2 },
            Message::Ask {
                id: 3,
                topic: 4,
                body: vec![5; BODY_MAX],
            },
            Message::Answer { id: 6, body: None },
            Message::Answer {
                id: 7,
                body: Some(Vec::new()),
            },
            Message::Bye,
        ]
    }

    #[test]
    fn messages_come_back_as_they_went() {
        let mut pipe = Pipe::holding(&samples());
        for sent in samples() {
            assert_eq!(Message::receive(&mut pipe).unwrap(), sent);
        }
        let end = Message::receive(&mut pipe).unwrap_err();
        assert_eq!(end.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn a_message_that_does_not_read_is_an_error() {
        for wrong in [vec![], vec![0], vec![99], vec![WELCOME, 0], vec![HELLO, 1]] {
            assert_eq!(Message::decode(&wrong), Err(Malformed::Form), "{wrong:?}");
        }
        let long = Message::Ask {
            id: 1,
            topic: 1,
            body: vec![0; BODY_MAX + 1],
        };
        assert!(long.send(&mut Vec::new()).is_err());
        let huge = u32::MAX.to_le_bytes();
        let error = Message::receive(&mut huge.as_slice()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn equal_versions_agree() {
        let hello = Message::Hello {
            version: INTERFACE_VERSION,
        };
        let mut game = Pipe::holding(&[Message::Welcome]);
        assert_eq!(greet(&mut game).unwrap(), Greeting::Agreed);
        assert_eq!(game.first_sent(), hello);
        let mut other = Pipe::holding(&[hello]);
        assert_eq!(welcome(&mut other).unwrap(), Greeting::Agreed);
        assert_eq!(other.first_sent(), Message::Welcome);
    }

    #[test]
    fn another_version_is_refused_with_ours() {
        let theirs = INTERFACE_VERSION + 1;
        let mut other = Pipe::holding(&[Message::Hello { version: theirs }]);
        assert_eq!(welcome(&mut other).unwrap(), Greeting::OtherVersion(theirs));
        let refusal = Message::Refused {
            version: INTERFACE_VERSION,
        };
        assert_eq!(other.first_sent(), refusal);
        let mut game = Pipe::holding(&[Message::Refused { version: theirs }]);
        assert_eq!(greet(&mut game).unwrap(), Greeting::OtherVersion(theirs));
        // Anything else is not a greeting.
        assert!(greet(&mut Pipe::holding(&[Message::Bye])).is_err());
        assert!(welcome(&mut Pipe::holding(&[Message::Welcome])).is_err());
    }
}
