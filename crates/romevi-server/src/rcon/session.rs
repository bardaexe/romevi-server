// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One RCON connection: the sign-in, then a tool's requests one after the other, with the log's
//! lines in between for who follows it.
use super::{
    listen::Place,
    messages::{First, Request, Says, VERSION, Wants, Why, bytes, text},
};
use crate::{
    app::operators::SIGNED_IN_FOR,
    console::operate::{Answer, Operator, Way},
    identity::{
        attempts::{Source, Verdict},
        rcon_password::{Exchange, random},
    },
    log::{Follower, follow},
};
use rustls::{ServerConnection, StreamOwned};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::TcpStream,
    sync::Arc,
    time::{Duration, Instant},
};

/// How long a tool has to sign in.
const SIGN_IN_WITHIN: Duration = Duration::from_secs(10);
/// How long a tool may ask nothing.
const IDLE_FOR: Duration = Duration::from_secs(60 * 60);
/// How long a line may take to be sent.
const SEND_WITHIN: Duration = Duration::from_secs(10);
/// How long a read waits before the time and the log are looked at.
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// The longest line taken before the sign-in, and after it, in bytes.
const LONGEST_FIRST: usize = 1024;
const LONGEST: usize = 8 * 1024;
/// How much is read at once.
const PIECE: usize = 1024;

/// The socket, which ends at a set time however slowly the other side sends.
struct Timed {
    stream: TcpStream,
    until: Instant,
}

impl Read for Timed {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if Instant::now() >= self.until {
            return Err(late());
        }
        self.stream.read(into)
    }
}

impl Write for Timed {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.stream.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// The end of a connection whose time is over.
fn late() -> io::Error {
    io::Error::new(ErrorKind::ConnectionAborted, "its time is over")
}

/// Why reading ends besides an error of the connection.
fn malformed(what: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, what)
}

/// The encrypted lines of a connection.
struct Wire {
    tls: StreamOwned<ServerConnection, Timed>,
    /// Read, and not a whole line yet.
    read: Vec<u8>,
    longest: usize,
}

impl Wire {
    fn new(config: Arc<rustls::ServerConfig>, stream: TcpStream) -> io::Result<Self> {
        // On some systems it is as the port it came through.
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(LOOK_EVERY))?;
        stream.set_write_timeout(Some(SEND_WITHIN))?;
        let connection = ServerConnection::new(config).map_err(io::Error::other)?;
        let until = Instant::now() + SIGN_IN_WITHIN;
        Ok(Self {
            tls: StreamOwned::new(connection, Timed { stream, until }),
            read: Vec::new(),
            longest: LONGEST_FIRST,
        })
    }

    /// The next line, or none when none is whole yet.
    fn line(&mut self) -> io::Result<Option<Vec<u8>>> {
        if let Some(end) = self.read.iter().position(|byte| *byte == b'\n') {
            let mut line: Vec<u8> = self.read.drain(..=end).collect();
            line.pop();
            if line.len() > self.longest {
                return Err(malformed("a line is too long"));
            }
            return Ok(Some(line));
        }
        if self.read.len() > self.longest {
            return Err(malformed("a line is too long"));
        }
        let mut piece = [0; PIECE];
        match self.tls.read(&mut piece) {
            Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
            Ok(count) => {
                self.read.extend_from_slice(&piece[..count]);
                Ok(None)
            }
            Err(error) if waits(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The next line, waited for as long as the connection has.
    fn wait_line(&mut self) -> io::Result<Vec<u8>> {
        loop {
            if let Some(line) = self.line()? {
                return Ok(line);
            }
        }
    }

    fn say(&mut self, says: &Says) -> io::Result<()> {
        let mut line = serde_json::to_vec(says)?;
        line.push(b'\n');
        self.tls.write_all(&line)?;
        self.tls.flush()
    }

    /// Tells why the connection ends, if it still can be told.
    fn refuse(&mut self, why: Why, retry: Option<Duration>) -> io::Result<()> {
        let retry = retry.map(|left| left.as_secs());
        self.say(&Says::Refused { why, retry })?;
        self.end()
    }

    fn end(&mut self) -> io::Result<()> {
        self.tls.conn.send_close_notify();
        self.tls.flush()
    }
}

/// Nothing came in the time a read waits.
fn waits(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
    )
}

/// Serves the connection at `place` until it ends.
pub(super) fn serve(mut place: Place, stream: TcpStream) -> io::Result<()> {
    let config = Arc::clone(&place.door().identity.config);
    let mut wire = Wire::new(config, stream)?;
    let Some(by) = sign_in(&mut place, &mut wire)? else {
        return Ok(());
    };
    wire.longest = LONGEST;
    wire.tls.sock.until = Instant::now() + SIGNED_IN_FOR;
    let mut tool = Tool {
        by,
        asked: Instant::now(),
        follower: None,
    };
    while tool.asked.elapsed() < IDLE_FOR {
        if let Some(line) = wire.line()? {
            tool.asked = Instant::now();
            let Ok(request) = serde_json::from_slice::<Request>(&line) else {
                return wire.refuse(Why::Form, None);
            };
            if !tool.request(&place, &mut wire, request)? {
                return Ok(());
            }
            // The next look at the clock counts from the answer.
            tool.asked = Instant::now();
        }
        tool.pass_on_log(&mut wire)?;
        if place.door().hub.strong_count() == 0 {
            return wire.end();
        }
    }
    wire.refuse(Why::Late, None)
}

/// Lets a tool in that proves the password: who it is. None when it was refused.
fn sign_in(place: &mut Place, wire: &mut Wire) -> io::Result<Option<Operator>> {
    let Some(shared) = place.door().hub.upgrade() else {
        return Ok(None);
    };
    let address = place.address();
    let source = [Source::address(address)];
    let locked = shared.operators.attempts().locked(&source, Instant::now());
    if let Some(left) = locked {
        return wire.refuse(Why::Locked, Some(left)).map(|()| None);
    }
    let password = Arc::clone(&place.door().password);
    let server_nonce = random();
    wire.say(&Says::Hello {
        v: VERSION,
        salt: text(&password.salt),
        rounds: password.rounds,
        nonce: text(&server_nonce),
    })?;
    let line = wire.wait_line()?;
    let read = serde_json::from_slice::<First>(&line).ok();
    let read = read.and_then(|First::Login { nonce, proof, name }| {
        Some((bytes(&nonce)?, bytes(&proof)?, name))
    });
    let Some((client_nonce, proof, name)) = read else {
        return wire.refuse(Why::Form, None).map(|()| None);
    };
    let certificate = place.door().identity.certificate;
    let exchange = Exchange {
        client_nonce: &client_nonce,
        server_nonce: &server_nonce,
        certificate: &certificate,
    };
    let proves = || password.proves(&exchange, &proof);
    let verdict = shared
        .operators
        .attempts()
        .judge(&source, Instant::now(), proves);
    let name = if name.trim().is_empty() {
        "a tool"
    } else {
        name.trim()
    };
    let by = Operator::new(&format!("{address} ({name})"), Way::Rcon);
    match verdict {
        Verdict::Right => {}
        Verdict::Wrong(_) => {
            let said = format!("{} gave a wrong password over RCON", by.who());
            shared.operators.note(&said);
            return wire.refuse(Why::Password, None).map(|()| None);
        }
        Verdict::Locked(left) => {
            let said = format!("{} is locked out: too many wrong passwords", by.who());
            shared.operators.note(&said);
            return wire.refuse(Why::Locked, Some(left)).map(|()| None);
        }
    }
    if !place.sign_in() {
        return wire.refuse(Why::Busy, None).map(|()| None);
    }
    let said = format!("{} signed in over RCON", by.who());
    shared.operators.note(&said);
    wire.say(&Says::Welcome {
        proof: text(&exchange.of_server(password.key())),
        server: shared.name(),
        protocol: romevi_session::VERSION,
        seconds: SIGNED_IN_FOR.as_secs(),
    })?;
    Ok(Some(by))
}

/// A tool that signed in.
struct Tool {
    by: Operator,
    /// When it last asked something.
    asked: Instant,
    /// The log, while it follows it.
    follower: Option<Follower>,
}

impl Tool {
    /// Answers `request`. False when the connection ends with it.
    fn request(&mut self, place: &Place, wire: &mut Wire, request: Request) -> io::Result<bool> {
        let (id, operate) = (request.id, &place.door().operate);
        let says = match request.wants {
            Wants::Run { line } => return self.run(place, wire, (id, &line)),
            Wants::Resource { what, name } => {
                if name.is_empty() || name.contains(char::is_whitespace) {
                    let why = "a resource's name has no white space".to_owned();
                    Says::answer(id, answer(false, vec![why]))
                } else {
                    let line = format!("{} {name}", what.command());
                    return self.run(place, wire, (id, &line));
                }
            }
            Wants::Resources => Says::resources(id, operate.resources()),
            Wants::Status => match operate.status() {
                Some(status) => Says::status(id, status),
                None => Says::answer(id, answer(false, Vec::new())),
            },
            Wants::Log { on, after } => {
                self.follower = on.then(|| follow(after));
                Says::answer(id, answer(true, Vec::new()))
            }
            Wants::Bye => return wire.end().map(|()| false),
        };
        wire.say(&says).map(|()| true)
    }

    /// Runs a line. False when the server closes with it.
    fn run(&self, place: &Place, wire: &mut Wire, (id, line): (u64, &str)) -> io::Result<bool> {
        let operate = &place.door().operate;
        let answer = operate.run(&self.by, line);
        let closes = answer.closes;
        let said = wire.say(&Says::answer(id, answer));
        if closes {
            // Also for a tool that is gone by now.
            operate.close();
            return said.and_then(|()| wire.end()).map(|()| false);
        }
        said.map(|()| true)
    }

    /// The log's new lines, for a tool that follows it.
    fn pass_on_log(&mut self, wire: &mut Wire) -> io::Result<()> {
        let Some(follower) = &mut self.follower else {
            return Ok(());
        };
        let batch = follower.next(Duration::ZERO);
        if batch.entries.is_empty() && batch.missed == 0 {
            return Ok(());
        }
        wire.say(&Says::log(&batch))
    }
}

fn answer(ok: bool, lines: Vec<String>) -> Answer {
    Answer {
        ok,
        lines,
        closes: false,
    }
}
