// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Joining a server whose home router forwards no port: hole punching, with an introducer.
//!
//! A router lets a datagram in only from an address and port it has seen a datagram go out to
//! (most home routers; not those of some mobile networks). So both sides send first:
//!
//! 1. The game's new socket asks a STUN server which address and port its router gives it
//!    outside ([`romevi_quic::Endpoint::outside`]).
//! 2. The [`Introducer`] (the portal, reached through the launcher) tells the server that
//!    address; the server knocks on it from its own socket, so its router now lets that address
//!    and port in.
//! 3. The game connects to the address and port the server's router gives the server outside
//!    (which the server learned the same way). QUIC sends its first packet again until the
//!    handshake finishes, so it gets through once the knock has opened the way.
//!
//! If a router changes the port for every address it talks to, this fails like any connection
//! that times out: the server's owner forwards the port instead.

use crate::error::{closed, transport};
use romevi_quic::Trust;
use romevi_session::Error;
use std::{
    net::{SocketAddr, ToSocketAddrs},
    time::{Duration, Instant},
};

/// STUN servers asked when nobody names others: two operators, so one being down is no loss.
pub const DEFAULT_STUN: &[&str] = &["stun.cloudflare.com:3478", "stun.l.google.com:19302"];
/// The most STUN servers asked at once.
pub const MAX_STUN: usize = 4;
/// How long asking the STUN servers may take.
const STUN_WITHIN: Duration = Duration::from_secs(3);

/// Who tells the server where a game's socket is seen from outside (the portal).
pub trait Introducer: Send + Sync {
    /// Ask the server to knock on `outside`; returns once it has been asked.
    fn introduce(&self, outside: SocketAddr) -> Result<(), Error>;
}

/// How a game gets to a server behind a router: the STUN servers to ask, and its introducer.
pub struct Punch {
    stun: Vec<String>,
    introducer: Box<dyn Introducer>,
}

impl std::fmt::Debug for Punch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Punch").field("stun", &self.stun).finish()
    }
}

impl Punch {
    /// A punch asking `stun` (`host:port` each; [`DEFAULT_STUN`] when empty; at most
    /// [`MAX_STUN`] are asked) and introduced by `introducer`.
    pub fn new(stun: Vec<String>, introducer: Box<dyn Introducer>) -> Self {
        let mut stun: Vec<String> = stun.into_iter().take(MAX_STUN).collect();
        if stun.is_empty() {
            stun = DEFAULT_STUN
                .iter()
                .map(|server| (*server).to_owned())
                .collect();
        }
        Self { stun, introducer }
    }

    /// A new connection to `address` through the server's router, trusted as `trust` says.
    pub fn connect(
        &self,
        address: SocketAddr,
        trust: Trust,
    ) -> Result<romevi_quic::Connection, Error> {
        let endpoint = romevi_quic::Endpoint::client_for(address, romevi_quic::Config::game())
            .map_err(transport)?;
        let servers = resolve(&self.stun);
        let outside = endpoint
            .outside(&servers, Instant::now() + STUN_WITHIN)
            .map_err(transport)?;
        self.introducer.introduce(outside)?;
        endpoint.connect(address, trust).map_err(closed)
    }
}

/// The addresses of `names` (`host:port`), each name's first few.
pub fn resolve(names: &[String]) -> Vec<SocketAddr> {
    names
        .iter()
        .take(MAX_STUN)
        .filter_map(|name| name.to_socket_addrs().ok())
        .flat_map(|addresses| addresses.take(MAX_STUN))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_quic::{Config, Endpoint, Identity, stun};
    use std::{
        net::UdpSocket,
        sync::{Arc, Mutex},
    };

    /// A STUN server on 127.0.0.1 answering every Binding request with the sender's address.
    fn stun_server() -> String {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = socket.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut buffer = [0u8; 1500];
            while let Ok((read, from)) = socket.recv_from(&mut buffer) {
                if let Some(transaction) = stun::requested(&buffer[..read]) {
                    let _ = socket.send_to(&stun::answer(&transaction, from), from);
                }
            }
        });
        address.to_string()
    }

    /// The portal and the server in one: records where it was told to knock, and knocks.
    struct Knocker {
        server: Endpoint,
        told: Arc<Mutex<Vec<SocketAddr>>>,
    }

    impl Introducer for Knocker {
        fn introduce(&self, outside: SocketAddr) -> Result<(), Error> {
            self.told.lock().unwrap().push(outside);
            self.server.knock(outside).map_err(Error::from)
        }
    }

    #[test]
    fn a_punch_asks_stun_has_the_server_knock_and_connects() {
        let identity = Identity::from_seed(&[3; 32]).unwrap();
        let server =
            Endpoint::server("127.0.0.1:0".parse().unwrap(), &identity, Config::server()).unwrap();
        let address = server.local_addr().unwrap();
        let accepting = server.clone();
        std::thread::spawn(move || while accepting.accept(None).is_ok() {});
        let told = Arc::new(Mutex::new(Vec::new()));
        let punch = Punch::new(
            vec![stun_server()],
            Box::new(Knocker {
                server: server.clone(),
                told: told.clone(),
            }),
        );
        let connection = punch
            .connect(address, Trust::Key(identity.fingerprint()))
            .unwrap();
        let told = told.lock().unwrap().clone();
        // On loopback the outside address is the game's socket itself: the one that connected.
        assert_eq!(told.len(), 1);
        assert!(told[0].ip().is_loopback());
        assert_eq!(connection.server_key(), Some(identity.fingerprint()));
    }

    #[test]
    fn no_stun_servers_named_means_the_default_ones() {
        struct Nobody;
        impl Introducer for Nobody {
            fn introduce(&self, _: SocketAddr) -> Result<(), Error> {
                Ok(())
            }
        }
        let punch = Punch::new(Vec::new(), Box::new(Nobody));
        assert_eq!(punch.stun, DEFAULT_STUN);
        let many = (0..9).map(|port| format!("127.0.0.1:{port}")).collect();
        assert_eq!(Punch::new(many, Box::new(Nobody)).stun.len(), MAX_STUN);
        assert!(resolve(&["not an address".into()]).is_empty());
    }
}
