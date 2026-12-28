// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which socket a game connects on, and when it tries a second one.
//!
//! A connection is first tried on the tuned UDP socket. Some networks (a driver, a VPN
//! adapter, a router) lose every packet of that socket without any error, and the try just
//! runs out of time. When it heard nothing at all, the game tries once more on a plain UDP
//! socket; once that worked, later connections of the same game (a resume after a lost
//! connection) start on the plain one and skip the silent wait. A refusal, a wrong key, a
//! version answer or any failure after something was heard is the answer, with no second try.
//! A server on this PC never gets a second try: one that is not running is the common case
//! there, and its wait is not doubled.

use std::{io, net::SocketAddr, sync::atomic::AtomicBool, sync::atomic::Ordering};

use romevi_quic::Reason;

/// The UDP socket a try runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Socket {
    /// The usual socket: batched sends, ECN marks, packet info, path MTU discovery.
    Tuned,
    /// An ordinary socket without any of that.
    Plain,
}

/// How a connection came about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// On the tuned socket, the usual way.
    Tuned,
    /// On the plain socket, after the tuned one heard nothing.
    PlainAfterSilence,
    /// On the plain socket at once: an earlier connection of this game needed it.
    PlainRemembered,
}

impl Route {
    /// What the game's log says of it.
    pub(crate) fn said(self) -> &'static str {
        match self {
            Self::Tuned => "connected over tuned UDP",
            Self::PlainAfterSilence => "connected over plain UDP after tuned UDP heard nothing",
            Self::PlainRemembered => {
                "connected over plain UDP, as tuned UDP heard nothing earlier in this game"
            }
        }
    }
}

/// How a try failed.
#[derive(Debug)]
pub(crate) enum Missed {
    /// Its socket could not be opened.
    Open(io::Error),
    /// The handshake failed for `reason`, after `heard` datagrams had come in.
    Connect { reason: Reason, heard: u64 },
}

/// Whether a try that failed for `reason` toward `address`, having heard `heard` datagrams,
/// is tried once more on the plain socket: only one that ran out of time in silence, toward
/// another PC.
pub(crate) fn second_try(address: SocketAddr, reason: &Reason, heard: u64) -> bool {
    *reason == Reason::TimedOut && heard == 0 && !on_this_pc(address)
}

/// Connects with `attempt` on the socket this game should use toward `address`, trying the
/// plain one after a silent tuned try. `plain_needed` is the game's memory that the plain one
/// was needed: read first, set when the second try worked.
pub(crate) fn two_tries<C>(
    address: SocketAddr,
    plain_needed: &AtomicBool,
    mut attempt: impl FnMut(Socket) -> Result<C, Missed>,
) -> Result<(C, Route), Missed> {
    if !on_this_pc(address) && plain_needed.load(Ordering::Relaxed) {
        return attempt(Socket::Plain).map(|connection| (connection, Route::PlainRemembered));
    }
    match attempt(Socket::Tuned) {
        Ok(connection) => Ok((connection, Route::Tuned)),
        Err(Missed::Connect { reason, heard }) if second_try(address, &reason, heard) => {
            let connection = attempt(Socket::Plain)?;
            plain_needed.store(true, Ordering::Relaxed);
            Ok((connection, Route::PlainAfterSilence))
        }
        Err(missed) => Err(missed),
    }
}

/// Whether `address` is a loopback address: a server on this PC.
fn on_this_pc(address: SocketAddr) -> bool {
    address.ip().to_canonical().is_loopback()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    /// A port for the test addresses.
    const PORT: u16 = 30120;

    fn remote() -> SocketAddr {
        SocketAddr::from((Ipv4Addr::new(203, 0, 113, 7), PORT))
    }

    fn silent() -> Missed {
        Missed::Connect {
            reason: Reason::TimedOut,
            heard: 0,
        }
    }

    #[test]
    fn only_a_silent_timeout_toward_another_pc_is_tried_again() {
        assert!(second_try(remote(), &Reason::TimedOut, 0));
        assert!(
            !second_try(remote(), &Reason::TimedOut, 1),
            "something was heard"
        );
        assert!(!second_try(remote(), &Reason::Refused, 0));
        assert!(!second_try(remote(), &Reason::Identity, 0));
        assert!(!second_try(remote(), &Reason::Version, 0));
        let here = SocketAddr::from((Ipv4Addr::LOCALHOST, PORT));
        let here_v6 = SocketAddr::from((Ipv6Addr::LOCALHOST, PORT));
        assert!(!second_try(here, &Reason::TimedOut, 0));
        assert!(!second_try(here_v6, &Reason::TimedOut, 0));
    }

    #[test]
    fn a_silent_tuned_try_is_followed_by_a_plain_one_which_is_remembered() {
        let plain_needed = AtomicBool::new(false);
        let mut asked = Vec::new();
        let result = two_tries(remote(), &plain_needed, |socket| {
            asked.push(socket);
            match socket {
                Socket::Tuned => Err(silent()),
                Socket::Plain => Ok("plain connection"),
            }
        });
        let (connection, route) = result.unwrap();
        assert_eq!(connection, "plain connection");
        assert_eq!(route, Route::PlainAfterSilence);
        assert_eq!(asked, [Socket::Tuned, Socket::Plain]);
        assert!(plain_needed.load(Ordering::Relaxed));
    }

    #[test]
    fn a_tuned_connection_never_opens_the_plain_socket() {
        let plain_needed = AtomicBool::new(false);
        let mut asked = Vec::new();
        let result = two_tries(remote(), &plain_needed, |socket| {
            asked.push(socket);
            Ok::<_, Missed>(())
        });
        assert_eq!(result.unwrap().1, Route::Tuned);
        assert_eq!(asked, [Socket::Tuned]);
        assert!(!plain_needed.load(Ordering::Relaxed));
    }

    #[test]
    fn once_plain_was_needed_it_is_tried_first() {
        let plain_needed = AtomicBool::new(true);
        let mut asked = Vec::new();
        let result = two_tries(remote(), &plain_needed, |socket| {
            asked.push(socket);
            Ok::<_, Missed>(())
        });
        assert_eq!(result.unwrap().1, Route::PlainRemembered);
        assert_eq!(asked, [Socket::Plain]);
    }

    #[test]
    fn a_failure_that_heard_something_is_the_answer() {
        let plain_needed = AtomicBool::new(false);
        let mut asked = Vec::new();
        let result = two_tries(remote(), &plain_needed, |socket| {
            asked.push(socket);
            Err::<(), _>(Missed::Connect {
                reason: Reason::Refused,
                heard: 1,
            })
        });
        assert!(matches!(
            result,
            Err(Missed::Connect {
                reason: Reason::Refused,
                ..
            })
        ));
        assert_eq!(asked, [Socket::Tuned]);
        assert!(!plain_needed.load(Ordering::Relaxed));
    }

    #[test]
    fn a_server_on_this_pc_gets_one_try_whatever_was_remembered() {
        let plain_needed = AtomicBool::new(true);
        let here = SocketAddr::from((Ipv4Addr::LOCALHOST, PORT));
        let mut asked = Vec::new();
        let result = two_tries(here, &plain_needed, |socket| {
            asked.push(socket);
            Err::<(), _>(silent())
        });
        assert!(result.is_err());
        assert_eq!(asked, [Socket::Tuned]);
    }

    #[test]
    fn a_plain_try_that_fails_too_is_the_answer_and_not_remembered() {
        let plain_needed = AtomicBool::new(false);
        let result = two_tries(remote(), &plain_needed, |_| Err::<(), _>(silent()));
        assert!(matches!(result, Err(Missed::Connect { heard: 0, .. })));
        assert!(!plain_needed.load(Ordering::Relaxed));
    }
}
