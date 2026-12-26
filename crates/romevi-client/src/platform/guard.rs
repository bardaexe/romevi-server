// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's end of the pipe to the anti-cheat, a program of its own that the launcher starts
//! beside an online game (`romevi_guard_api::pipe`), when it has one. The launcher names the pipe
//! in [`PIPE`]; without it there is none, nothing here runs, and nothing is kept.
//!
//! The anti-cheat asks and the game answers, on a thread of its own: a program that hangs or is
//! gone holds up nothing. The game knows two questions ([`topic`]): which seat it has, and words
//! it carries unread between the anti-cheat's side on the server (`guard.ask`, `guard.note`) and
//! the one on this PC. Words belong to one session: a switch to another server drops what waits.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use romevi_guard_api::pipe::{Greeting, Message, greet};
use romevi_guard_api::topic::{self, Pass, Seat};
use romevi_session::packet::ToServer;

use super::session::{self, Status};

/// The launcher's variable with the pipe's name.
const PIPE: &str = "ROMEVI_GUARD_PIPE";
/// How such a name begins; no other pipe is opened.
const PIPE_PREFIX: &str = r"\\.\pipe\romevi-guard-";
/// The longest name taken.
const PIPE_NAME_MAX: usize = 200;
/// How long after the pipe was not there, or closed, it is tried again: the launcher starts an
/// anti-cheat that ended again under the same name.
const AGAIN: Duration = Duration::from_secs(5);
/// The most words waiting for one direction; past it the oldest go.
const WAITING_MAX: usize = 16;
/// The least time between two notes to the server, which drops those past
/// [`romevi_session::guard::MAX_NOTES_PER_SECOND`]: a little more, as both count for themselves.
const NOTE_EVERY: Duration = Duration::from_millis(300);

/// Words on their way, all of one session.
struct Words {
    session: u64,
    /// From this PC to the server.
    notes: VecDeque<Vec<u8>>,
    /// From the server to this PC.
    asks: VecDeque<Vec<u8>>,
    noted: Option<Instant>,
}

impl Words {
    const fn new() -> Self {
        Self {
            session: 0,
            notes: VecDeque::new(),
            asks: VecDeque::new(),
            noted: None,
        }
    }

    /// The words of `session`: those of an earlier one are gone.
    fn of(&mut self, session: u64) -> &mut Self {
        if self.session != session {
            *self = Self {
                session,
                ..Self::new()
            };
        }
        self
    }

    /// The next note the server takes at `now`.
    fn next_note(&mut self, now: Instant) -> Option<Vec<u8>> {
        if self.noted.is_some_and(|at| now < at + NOTE_EVERY) {
            return None;
        }
        let note = self.notes.pop_front()?;
        self.noted = Some(now);
        Some(note)
    }

    /// The anti-cheat's words for the server come, and the server's for it go.
    fn pass(&mut self, brought: Pass) -> Pass {
        if let Some(words) = brought.words.filter(|_| brought.session == self.session) {
            keep(&mut self.notes, words);
        }
        Pass {
            session: self.session,
            words: self.asks.pop_front(),
        }
    }
}

fn keep(waiting: &mut VecDeque<Vec<u8>>, words: Vec<u8>) {
    if waiting.len() >= WAITING_MAX {
        waiting.pop_front();
    }
    waiting.push_back(words);
}

/// The launcher named a pipe: only then are words kept.
static ON: AtomicBool = AtomicBool::new(false);
static WORDS: Mutex<Words> = Mutex::new(Words::new());

fn words() -> MutexGuard<'static, Words> {
    WORDS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The server's `guard.ask`, from the session thread.
pub fn asked(data: &str) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    if let Some(ask) = romevi_session::guard::unwrap(data) {
        keep(&mut words().of(session::generation()).asks, ask);
    }
}

/// The `guard.note` that goes to the server now, for the session thread.
pub fn note() -> Option<ToServer> {
    if !ON.load(Ordering::Relaxed) {
        return None;
    }
    let note = words()
        .of(session::generation())
        .next_note(Instant::now())?;
    let data = romevi_session::guard::wrap(&note)?;
    Some(ToServer::GuardNote { data })
}

/// Forgets every word that waits.
pub fn clear() {
    *words() = Words::new();
}

/// Whether words of a server wait.
pub fn holds() -> bool {
    let words = words();
    !words.notes.is_empty() || !words.asks.is_empty()
}

fn seat() -> Seat {
    let status = session::current().map(|session| session.status());
    Seat {
        session: session::generation(),
        player: match status {
            Some(Status::Online { player }) => Some(player),
            _ => None,
        },
    }
}

/// The answer to a question; none to one this game does not know or can't read.
fn answer(topic: u32, body: &[u8]) -> Option<Vec<u8>> {
    match topic {
        topic::PASS => {
            let brought = Pass::decode(body).ok()?;
            words().of(session::generation()).pass(brought).encode()
        }
        topic::SEAT => Some(seat().encode()),
        _ => None,
    }
}

/// Answers questions until the other side closes the pipe.
fn serve(
    pipe: &mut (impl Read + Write),
    answer: impl Fn(u32, &[u8]) -> Option<Vec<u8>>,
) -> io::Result<Greeting> {
    let greeting = greet(pipe)?;
    if greeting != Greeting::Agreed {
        return Ok(greeting);
    }
    loop {
        match Message::receive(pipe)? {
            Message::Ask { id, topic, body } => Message::Answer {
                id,
                body: answer(topic, &body),
            }
            .send(pipe)?,
            Message::Bye => return Ok(greeting),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

/// The pipe's name, when it is one of ours.
fn ours(name: String) -> Option<String> {
    let rest = name.strip_prefix(PIPE_PREFIX)?;
    let plain = !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_alphanumeric());
    (plain && name.len() <= PIPE_NAME_MAX).then_some(name)
}

/// Starts the thread that answers the anti-cheat, for the whole game run, if the launcher named a
/// pipe.
pub fn start() {
    start_on(super::settings::text(PIPE));
}

/// The same with the launcher's `name`: whether a thread runs.
fn start_on(name: Option<String>) -> bool {
    let Some(name) = name.and_then(ours) else {
        return false;
    };
    ON.store(true, Ordering::Relaxed);
    let spawned = std::thread::Builder::new()
        .name("romevi-guard-pipe".into())
        .spawn(move || {
            loop {
                // A named pipe opens like a file.
                let opened = std::fs::OpenOptions::new().read(true).write(true).open(&name);
                let served = opened.and_then(|mut pipe| serve(&mut pipe, answer));
                if let Ok(Greeting::OtherVersion(version)) = served {
                    tracing::warn!("the anti-cheat speaks another version ({version}); the game runs without it");
                    return;
                }
                std::thread::sleep(AGAIN);
            }
        });
    if let Err(error) = &spawned {
        tracing::warn!("the anti-cheat's pipe could not be served: {error}");
    }
    spawned.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pipe whose other side already said `incoming`.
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

        fn said(&self) -> Vec<Message> {
            let mut sent = self.sent.as_slice();
            std::iter::from_fn(|| Message::receive(&mut sent).ok()).collect()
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

    fn ask(id: u32, topic: u32) -> Message {
        Message::Ask {
            id,
            topic,
            body: vec![1],
        }
    }

    #[test]
    fn questions_are_answered_and_unknown_ones_with_nothing() {
        let known = |topic, body: &[u8]| (topic == 5).then(|| body.to_vec());
        let mut pipe = Pipe::holding(&[Message::Welcome, ask(1, 5), ask(2, 6), Message::Bye]);
        assert_eq!(serve(&mut pipe, known).unwrap(), Greeting::Agreed);
        let answers = [(1, Some(vec![1])), (2, None)];
        let answers = answers.map(|(id, body)| Message::Answer { id, body });
        assert_eq!(pipe.said()[1..], answers);

        // Closed without a word, and a message that is no question.
        assert!(serve(&mut Pipe::holding(&[Message::Welcome]), known).is_err());
        let mut wrong = Pipe::holding(&[Message::Welcome, Message::Welcome]);
        assert!(serve(&mut wrong, known).is_err());
        let mut other = Pipe::holding(&[Message::Refused { version: 9 }]);
        let refused = serve(&mut other, known).unwrap();
        assert_eq!(refused, Greeting::OtherVersion(9));
        assert_eq!(answer(99, &[]), None);
    }

    fn pass(session: u64, words: Option<&[u8]>) -> Pass {
        Pass {
            session,
            words: words.map(<[u8]>::to_vec),
        }
    }

    #[test]
    fn words_go_both_ways_and_none_reach_another_server() {
        let now = Instant::now();
        let mut words = Words::new();
        keep(&mut words.of(1).asks, b"from the server".to_vec());
        let back = words.pass(pass(1, Some(b"to the server")));
        assert_eq!(back, pass(1, Some(b"from the server")));
        assert_eq!(words.pass(pass(1, None)), pass(1, None));

        // The player went on to another server.
        keep(&mut words.asks, b"late".to_vec());
        assert_eq!(words.of(2).next_note(now), None);
        assert_eq!(words.pass(pass(1, Some(b"for the first"))), pass(2, None));
        assert_eq!(words.next_note(now), None);
        words.pass(pass(2, Some(b"for the second")));
        assert_eq!(words.next_note(now).unwrap(), b"for the second");
    }

    #[test]
    fn notes_keep_to_what_the_server_takes_and_the_oldest_go() {
        let now = Instant::now();
        let mut words = Words::new();
        for number in 0..=WAITING_MAX {
            words.pass(pass(0, Some(&[number as u8])));
        }
        assert_eq!(words.next_note(now), Some(vec![1]));
        assert_eq!(words.next_note(now), None);
        assert_eq!(words.next_note(now + NOTE_EVERY), Some(vec![2]));
        let most = romevi_session::guard::MAX_NOTES_PER_SECOND as u32;
        assert!(NOTE_EVERY * most > Duration::from_secs(1));
    }

    #[test]
    fn without_a_pipe_nothing_runs_and_nothing_is_kept() {
        assert!(!start_on(None));
        assert!(!start_on(Some(r"\\.\pipe\other".into())));
        let ask = romevi_session::guard::wrap(b"from a server").unwrap();
        asked(&ask);
        assert!(!holds(), "a server's words go nowhere");
        assert_eq!(note(), None);
    }

    #[test]
    fn only_a_pipe_of_the_launchers_is_opened() {
        let name = |rest: &str| ours(format!("{PIPE_PREFIX}{rest}"));
        assert!(name("4f3a9c").is_some());
        for wrong in ["", "a\\b", "a b", &"a".repeat(PIPE_NAME_MAX)] {
            assert_eq!(name(wrong), None, "{wrong}");
        }
        assert_eq!(ours(r"\\.\pipe\other".into()), None);
        assert_eq!(ours(r"\\server\pipe\romevi-guard-1".into()), None);
    }
}
