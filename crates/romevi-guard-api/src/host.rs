// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! The messages between a server and the process that runs the anti-cheat library for it, over
//! that process's standard input and output, and that process's side of it ([`serve`]). A fault
//! in the library ends that process alone.
//!
//! The server first says its [`INTERFACE_VERSION`] and the library's configuration
//! ([`ToHost::Start`]); the process answers [`FromHost::Ready`] or why not
//! ([`FromHost::Refused`], after which it ends). Then observations go one way and replies the
//! other. The process ends when its input does.
//!
//! A message is its length (`u32`), then its number and its bytes.

use std::io::{self, Read, Write};
use std::sync::mpsc;
use std::time::Duration;

use crate::codec::{Reader, Writer};
use crate::library::CallError;
use crate::{INTERFACE_VERSION, Library, Observation, RECORD_MAX, Reply};

/// The longest message: a record and its number.
const MESSAGE_MAX: usize = RECORD_MAX + 1;
/// The longest configuration and reason: what a message has room for after its own fields.
const TEXT_MAX: usize = RECORD_MAX - 4;
/// How often the library is asked for replies while nothing happens.
const POLL_EVERY: Duration = Duration::from_millis(100);
/// Messages read ahead of the library.
const AHEAD: usize = 1024;

/// What the server says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToHost {
    Start { version: u32, config: Vec<u8> },
    Observation(Observation),
}

/// What the process says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FromHost {
    Ready,
    /// There is no library to run here, for this reason: trying again gives the same.
    Refused(String),
    Reply(Reply),
}

// The server's messages' numbers.
const START: u8 = 1;
const OBSERVATION: u8 = 2;
// The process's.
const READY: u8 = 1;
const REFUSED: u8 = 2;
const REPLY: u8 = 3;

fn bad() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn send(to: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    let length = u32::try_from(bytes.len()).map_err(|_| bad())?;
    to.write_all(&length.to_le_bytes())?;
    to.write_all(bytes)
}

/// The next message's bytes; none at the end.
fn receive(from: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut length = [0; 4];
    match from.read_exact(&mut length) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        read => read?,
    }
    let length = u32::from_le_bytes(length) as usize;
    if length > MESSAGE_MAX {
        return Err(bad());
    }
    let mut bytes = vec![0; length];
    from.read_exact(&mut bytes)?;
    Ok(Some(bytes))
}

impl ToHost {
    /// Writes the message; the caller flushes when it has no more for now.
    pub fn send(&self, to: &mut impl Write) -> io::Result<()> {
        let mut out = Writer::default();
        match self {
            Self::Start { version, config } if config.len() <= TEXT_MAX => {
                out.u8(START).u32(*version).bytes(config);
            }
            Self::Start { .. } => return Err(bad()),
            Self::Observation(observation) => {
                let record = observation.encode().ok_or_else(bad)?;
                out.u8(OBSERVATION).bytes(&record);
            }
        }
        send(to, &out.finish())
    }

    /// Waits for the next message; none at the end.
    pub fn receive(from: &mut impl Read) -> io::Result<Option<Self>> {
        let Some(bytes) = receive(from)? else {
            return Ok(None);
        };
        let mut read = Reader::new(&bytes);
        let message = match read.u8().map_err(|_| bad())? {
            START => Self::Start {
                version: read.u32().map_err(|_| bad())?,
                config: read.rest(TEXT_MAX).map_err(|_| bad())?,
            },
            OBSERVATION => Self::Observation(Observation::decode(&bytes[1..]).map_err(|_| bad())?),
            _ => return Err(bad()),
        };
        Ok(Some(message))
    }
}

impl FromHost {
    /// Writes the message at once.
    pub fn send(&self, to: &mut impl Write) -> io::Result<()> {
        let mut out = Writer::default();
        match self {
            Self::Ready => {
                out.u8(READY);
            }
            Self::Refused(why) => {
                let why = why.as_bytes();
                out.u8(REFUSED).bytes(&why[..why.len().min(TEXT_MAX)]);
            }
            Self::Reply(reply) => {
                let record = reply.encode().ok_or_else(bad)?;
                out.u8(REPLY).bytes(&record);
            }
        }
        send(to, &out.finish())?;
        to.flush()
    }

    /// Waits for the next message; none at the end.
    pub fn receive(from: &mut impl Read) -> io::Result<Option<Self>> {
        let Some(bytes) = receive(from)? else {
            return Ok(None);
        };
        let (number, rest) = bytes.split_first().ok_or_else(bad)?;
        Ok(Some(match *number {
            READY if rest.is_empty() => Self::Ready,
            REFUSED => Self::Refused(String::from_utf8_lossy(rest).into_owned()),
            REPLY => Self::Reply(Reply::decode(rest).map_err(|_| bad())?),
            _ => return Err(bad()),
        }))
    }
}

/// The process's side: starts the library `load` finds with the server's configuration, then
/// hands it what the server says and the server what it answers, until `from` ends. An error is
/// the library's or the pipe's, and the process should end with it.
pub fn serve(
    load: impl FnOnce(&[u8]) -> Result<Library, String>,
    mut from: impl Read + Send + 'static,
    mut to: impl Write,
) -> io::Result<()> {
    let config = match ToHost::receive(&mut from)? {
        Some(ToHost::Start { version, config }) if version == INTERFACE_VERSION => config,
        Some(ToHost::Start { version, .. }) => {
            let why = format!(
                "the server speaks interface version {version}, its anti-cheat {INTERFACE_VERSION}"
            );
            return FromHost::Refused(why).send(&mut to);
        }
        Some(ToHost::Observation(_)) => return Err(bad()),
        None => return Ok(()),
    };
    let mut library = match load(&config) {
        Ok(library) => library,
        Err(why) => return FromHost::Refused(why).send(&mut to),
    };
    FromHost::Ready.send(&mut to)?;
    let (ahead, messages) = mpsc::sync_channel(AHEAD);
    std::thread::spawn(move || {
        while let Ok(Some(message)) = ToHost::receive(&mut from) {
            if ahead.send(message).is_err() {
                return;
            }
        }
    });
    loop {
        match messages.recv_timeout(POLL_EVERY) {
            Ok(ToHost::Observation(observation)) => library.feed(&observation).map_err(failed)?,
            Ok(ToHost::Start { .. }) => return Err(bad()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
        while let Some(reply) = library.poll().map_err(failed)? {
            FromHost::Reply(reply).send(&mut to)?;
        }
    }
}

fn failed(error: CallError) -> io::Error {
    io::Error::other(match error {
        CallError::Code(code) => format!("the library failed (code {code})"),
        CallError::Reply(why) => format!("the library answered {why}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub;

    fn start(version: u32) -> ToHost {
        ToHost::Start {
            version,
            config: vec![1, 2, 3],
        }
    }

    fn observation() -> Observation {
        Observation {
            kind: 1,
            at: 2,
            player: 3,
            body: vec![4],
        }
    }

    /// What a process given `messages` answers until they end.
    fn answered(
        messages: &[ToHost],
        load: impl FnOnce(&[u8]) -> Result<Library, String>,
    ) -> Vec<FromHost> {
        let mut said = Vec::new();
        for message in messages {
            message.send(&mut said).unwrap();
        }
        let mut out = Vec::new();
        serve(load, io::Cursor::new(said), &mut out).unwrap();
        let mut out = out.as_slice();
        std::iter::from_fn(|| FromHost::receive(&mut out).unwrap()).collect()
    }

    #[test]
    fn messages_come_back_as_they_went() {
        let mut pipe = Vec::new();
        let said = [start(7), ToHost::Observation(observation())];
        said.iter().for_each(|m| m.send(&mut pipe).unwrap());
        let mut read = pipe.as_slice();
        for message in said {
            assert_eq!(ToHost::receive(&mut read).unwrap(), Some(message));
        }
        assert_eq!(ToHost::receive(&mut read).unwrap(), None);

        let mut pipe = Vec::new();
        let said = [
            FromHost::Ready,
            FromHost::Refused("no file".into()),
            FromHost::Reply(Reply::Watch {
                player: 1,
                full: true,
            }),
        ];
        said.iter().for_each(|m| m.send(&mut pipe).unwrap());
        let mut read = pipe.as_slice();
        for message in said {
            assert_eq!(FromHost::receive(&mut read).unwrap(), Some(message));
        }
    }

    #[test]
    fn a_long_message_is_refused_before_it_is_read() {
        let bytes = u32::MAX.to_le_bytes();
        assert!(ToHost::receive(&mut bytes.as_slice()).is_err());
        assert!(FromHost::receive(&mut bytes.as_slice()).is_err());
    }

    #[test]
    fn a_library_runs_until_the_server_is_gone() {
        let messages = [start(INTERFACE_VERSION), ToHost::Observation(observation())];
        let said = answered(&messages, |config| {
            assert_eq!(config, [1, 2, 3]);
            Ok(stub::library())
        });
        assert_eq!(said, [FromHost::Ready]);
    }

    #[test]
    fn another_version_and_a_missing_library_are_said() {
        let other = answered(&[start(INTERFACE_VERSION + 1)], |_| unreachable!());
        assert!(matches!(&other[..], [FromHost::Refused(why)] if why.contains("version")));
        let missing = answered(&[start(INTERFACE_VERSION)], |_| Err("no file".into()));
        assert_eq!(missing, [FromHost::Refused("no file".into())]);
    }

    #[test]
    fn a_library_that_fails_ends_the_process() {
        unsafe extern "C" fn fails(_: *const u8, _: usize) -> i32 {
            crate::library::FAILED
        }
        let functions = crate::library::Functions {
            feed: fails,
            ..stub::FUNCTIONS
        };
        let mut said = Vec::new();
        start(INTERFACE_VERSION).send(&mut said).unwrap();
        ToHost::Observation(observation()).send(&mut said).unwrap();
        // SAFETY: the stub's functions and the one above keep to what `Functions` says.
        let load = |_: &[u8]| Ok(unsafe { Library::start(functions, b"") }.unwrap());
        assert!(serve(load, io::Cursor::new(said), Vec::new()).is_err());
    }
}
