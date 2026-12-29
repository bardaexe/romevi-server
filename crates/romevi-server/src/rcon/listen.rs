// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The RCON port: takes connections, a thread each, and few of them. Those that have not signed
//! in are counted apart, so nobody who only connects keeps the owner's tools out for long.
use super::{session, tls};
use crate::{app::Hub, console::operate::Operate, identity::rcon_password::RconPassword};
use std::{
    collections::HashMap,
    io::ErrorKind,
    net::{IpAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

/// The most connections that have not signed in yet, in all and from one address.
const MOST_NEW: usize = 16;
const MOST_NEW_PER_ADDRESS: usize = 4;
/// The most tools signed in at once.
const MOST_SIGNED_IN: usize = 16;
/// How often the port is looked at.
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// The connections open now.
#[derive(Default)]
struct Count {
    /// Not signed in yet, by address.
    new: HashMap<IpAddr, usize>,
    signed_in: usize,
}

/// What every connection's thread shares.
pub(super) struct Door {
    pub(super) hub: Weak<Hub>,
    pub(super) operate: Operate,
    pub(super) password: Arc<RconPassword>,
    pub(super) identity: tls::Identity,
    count: Mutex<Count>,
}

/// A connection's place among those open; given back when it ends.
pub(super) struct Place {
    door: Arc<Door>,
    address: IpAddr,
    signed_in: bool,
}

impl Door {
    pub(super) fn new(shared: &Arc<Hub>, password: Arc<RconPassword>) -> anyhow::Result<Self> {
        Ok(Self {
            hub: Arc::downgrade(shared),
            operate: Operate::on(shared),
            password,
            identity: tls::identity()?,
            count: Mutex::default(),
        })
    }

    fn count(&self) -> MutexGuard<'_, Count> {
        self.count.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes connections until the server is gone.
    pub(super) fn serve(self, socket: &TcpListener) {
        // Drawn before the first sign-in, which would wait for it.
        let _ = self.password.key();
        if let Err(error) = socket.set_nonblocking(true) {
            error!("rcon", "the port cannot be used: {error}");
            return;
        }
        let door = Arc::new(self);
        while door.hub.strong_count() > 0 {
            match socket.accept() {
                Ok((stream, from)) => door.take(stream, from.ip().to_canonical()),
                Err(error) => {
                    if error.kind() != ErrorKind::WouldBlock {
                        debug!("rcon", "a connection was not taken: {error}");
                    }
                    std::thread::sleep(LOOK_EVERY);
                }
            }
        }
    }

    /// Serves `stream` on a thread of its own, when there is a place for it.
    fn take(self: &Arc<Self>, stream: TcpStream, address: IpAddr) {
        let Some(place) = self.place(address) else {
            debug!(
                "rcon",
                "too many connections; one from {address} was closed"
            );
            return;
        };
        let served = std::thread::Builder::new()
            .name("romevi-rcon-tool".into())
            .spawn(move || {
                if let Err(error) = session::serve(place, stream) {
                    debug!("rcon", "the connection from {address} ended: {error}");
                }
            });
        if let Err(error) = served {
            warn!("rcon", "no thread for a connection: {error}");
        }
    }

    fn place(self: &Arc<Self>, address: IpAddr) -> Option<Place> {
        let mut count = self.count();
        let here = count.new.get(&address).copied().unwrap_or_default();
        if here >= MOST_NEW_PER_ADDRESS || count.new.values().sum::<usize>() >= MOST_NEW {
            return None;
        }
        *count.new.entry(address).or_default() += 1;
        Some(Place {
            door: Arc::clone(self),
            address,
            signed_in: false,
        })
    }
}

impl Place {
    pub(super) fn door(&self) -> &Door {
        &self.door
    }

    pub(super) fn address(&self) -> IpAddr {
        self.address
    }

    /// Counts the connection as signed in. False when too many are.
    pub(super) fn sign_in(&mut self) -> bool {
        let mut count = self.door.count();
        if count.signed_in >= MOST_SIGNED_IN {
            return false;
        }
        count.signed_in += 1;
        count.no_longer_new(self.address);
        self.signed_in = true;
        true
    }
}

impl Count {
    fn no_longer_new(&mut self, address: IpAddr) {
        if let Some(open) = self.new.get_mut(&address) {
            *open -= 1;
            if *open == 0 {
                self.new.remove(&address);
            }
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut count = self.door.count();
        if self.signed_in {
            count.signed_in -= 1;
        } else {
            count.no_longer_new(self.address);
        }
    }
}
