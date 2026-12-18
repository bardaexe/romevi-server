// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Answering launchers on this PC and the home network ([`romevi_session::lan`]): a UDP socket
//! on the first free port of [`lan::PORTS`], on a thread of its own. Only questions from home
//! addresses are answered, at most [`ANSWERS_PER_SECOND`] a second, so the server cannot be
//! used to send datagrams anywhere else.
use romevi_session::lan::{self, Found};
use std::{
    io,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    sync::Arc,
    time::{Duration, Instant},
};

/// The most answers sent in a second.
const ANSWERS_PER_SECOND: u32 = 20;
/// How long the thread waits for a question before it checks the server is still there.
const LISTEN_FOR: Duration = Duration::from_secs(1);
/// A second.
const SECOND: Duration = Duration::from_secs(1);

/// What a question is answered with: `None` once the server is gone, which ends the thread.
pub(crate) type Answer = Arc<dyn Fn() -> Option<Found> + Send + Sync>;

/// How many answers may still go out this second.
#[derive(Debug)]
struct Budget {
    since: Instant,
    sent: u32,
}

impl Budget {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            sent: 0,
        }
    }

    /// Whether one more answer may go out at `now`.
    fn take(&mut self, now: Instant) -> bool {
        if now.duration_since(self.since) >= SECOND {
            self.since = now;
            self.sent = 0;
        }
        if self.sent >= ANSWERS_PER_SECOND {
            return false;
        }
        self.sent += 1;
        true
    }
}

/// Binds the first free port of [`lan::PORTS`] on every address and answers there until
/// `answer` says the server is gone: the port, or `None` when every one is taken.
pub(crate) fn start(answer: Answer) -> io::Result<Option<u16>> {
    let Some(socket) = lan::PORTS
        .clone()
        .find_map(|port| UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).ok())
    else {
        return Ok(None);
    };
    let port = socket.local_addr()?.port();
    socket.set_read_timeout(Some(LISTEN_FOR))?;
    std::thread::Builder::new()
        .name("romevi-lan".into())
        .spawn(move || serve(&socket, &answer))?;
    Ok(Some(port))
}

fn serve(socket: &UdpSocket, answer: &Answer) {
    let mut budget = Budget::new(Instant::now());
    let mut buffer = [0u8; lan::LARGEST];
    loop {
        let heard = socket.recv_from(&mut buffer);
        let Some(found) = answer() else { return };
        let Ok((read, from)) = heard else { continue };
        if let Some(reply) = reply(&buffer[..read], from, &found)
            && budget.take(Instant::now())
        {
            let _ = socket.send_to(&reply, from);
        }
    }
}

/// The answer to `datagram` from `from`: only a question, only from a home address.
fn reply(datagram: &[u8], from: SocketAddr, found: &Found) -> Option<Vec<u8>> {
    if !lan::is_home(from.ip()) {
        return None;
    }
    lan::answer(lan::read_question(datagram)?, found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::discovery::Info;

    fn found() -> Found {
        Found {
            port: 46060,
            key: "ab".repeat(32),
            info: Info {
                name: "Home".into(),
                protocol: romevi_session::VERSION.into(),
                mode: romevi_session::MODE.into(),
                players: 0,
                capacity: 8,
                password: false,
                sign_in: false,
                launcher: true,
                public_key: None,
                id: None,
            },
        }
    }

    #[test]
    fn only_questions_from_home_are_answered() {
        let question = lan::question("00112233445566778899aabb").unwrap();
        let home: SocketAddr = "192.168.1.7:50000".parse().unwrap();
        let away: SocketAddr = "8.8.8.8:50000".parse().unwrap();
        let answer = reply(&question, home, &found()).unwrap();
        assert_eq!(
            lan::read_answer(&answer, "00112233445566778899aabb"),
            Some(found())
        );
        assert!(reply(&question, away, &found()).is_none());
        assert!(reply(b"hello", home, &found()).is_none());
    }

    #[test]
    fn at_most_twenty_answers_go_out_a_second() {
        let start = Instant::now();
        let mut budget = Budget::new(start);
        assert!((0..ANSWERS_PER_SECOND).all(|_| budget.take(start)));
        assert!(!budget.take(start + Duration::from_millis(999)));
        assert!(budget.take(start + SECOND));
    }

    #[test]
    fn a_launcher_on_this_pc_hears_the_answer() {
        let Some(port) = start(Arc::new(|| Some(found()))).unwrap() else {
            // Every LAN port is taken on this machine: nothing to test.
            return;
        };
        let asker = UdpSocket::bind("127.0.0.1:0").unwrap();
        asker
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let nonce = "0123456789abcdef";
        asker
            .send_to(&lan::question(nonce).unwrap(), ("127.0.0.1", port))
            .unwrap();
        let mut buffer = [0u8; lan::LARGEST];
        let (read, _) = asker.recv_from(&mut buffer).unwrap();
        assert_eq!(lan::read_answer(&buffer[..read], nonce), Some(found()));
    }
}
