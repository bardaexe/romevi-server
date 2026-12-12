//! Directory registrations are verified by querying the source IP's game port.
//! An announcer cannot supply metadata or register an unrelated IP address.
use crate::{Server, Shared};
use romevi_session::{
    Error, Wire,
    discovery::{self, Entry, Info, Page},
};
use std::{
    collections::BTreeMap,
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
const LIFE: Duration = Duration::from_secs(90);
const HEARTBEAT: Duration = Duration::from_secs(25);
#[derive(Default)]
pub(super) struct Listings(BTreeMap<SocketAddr, (Info, Instant)>);
impl Listings {
    fn expire(&mut self, now: Instant) {
        self.0
            .retain(|_, (_, seen)| now.saturating_duration_since(*seen) < LIFE);
    }
    fn insert(&mut self, address: SocketAddr, info: Info, now: Instant) -> Result<(), Error> {
        self.expire(now);
        if !self.0.contains_key(&address)
            && (self.0.len() >= discovery::MAX_SERVERS
                || self
                    .0
                    .keys()
                    .filter(|other| other.ip() == address.ip())
                    .count()
                    >= 8)
        {
            return Err(Error::Full);
        }
        self.0.insert(address, (info, now));
        Ok(())
    }
    fn page(&mut self, cursor: Option<SocketAddr>, now: Instant) -> Page {
        self.expire(now);
        let mut matching = self
            .0
            .iter()
            .filter(|(address, _)| cursor.is_none_or(|cursor| **address > cursor))
            .peekable();
        let mut page = Page {
            servers: Vec::new(),
            next: None,
        };
        while let Some((address, (info, _))) = matching.next() {
            page.servers.push(Entry {
                address: *address,
                info: info.clone(),
            });
            page.next = matching.peek().map(|_| *address);
            if discovery::encode(&page).is_err() {
                page.servers.pop();
                page.next = page.servers.last().map(|entry| entry.address);
                break;
            }
            if page.servers.len() >= discovery::PAGE {
                break;
            }
        }
        page
    }
}
pub struct Directory {
    listener: TcpListener,
    listings: Arc<Mutex<Listings>>,
    local: bool,
}
impl Directory {
    pub fn bind(address: SocketAddr, allow_local: bool) -> std::io::Result<Self> {
        Ok(Self {
            listener: TcpListener::bind(address)?,
            listings: Arc::default(),
            local: allow_local,
        })
    }
    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }
    pub fn run(self) -> std::io::Result<()> {
        let open = Arc::new(AtomicUsize::new(0));
        let mut rates = BTreeMap::<IpAddr, (Instant, u8)>::new();
        for incoming in self.listener.incoming() {
            let socket = match incoming {
                Ok(socket) => socket,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            let peer = socket.peer_addr()?;
            let now = Instant::now();
            rates.retain(|_, (seen, _)| {
                now.saturating_duration_since(*seen) < Duration::from_secs(2)
            });
            // A burst can fetch all pages. Both active sockets and IP buckets
            // stay bounded when a peer floods or leaves connections unfinished.
            if open.load(Ordering::Acquire) >= 32
                || (!rates.contains_key(&peer.ip()) && rates.len() >= 1024)
            {
                continue;
            }
            let rate = rates.entry(peer.ip()).or_insert((now, 0));
            if rate.1 >= 32 {
                continue;
            }
            rate.1 = rate.1.saturating_add(1);
            let listings = Arc::clone(&self.listings);
            let local = self.local;
            let slot = Slot(Arc::clone(&open));
            open.fetch_add(1, Ordering::AcqRel);
            if let Err(error) = thread::Builder::new()
                .name("romevi-directory-peer".into())
                .spawn(move || {
                    let _slot = slot;
                    if let Err(error) = answer(socket, &listings, local) {
                        if !matches!(error, Error::Io(_)) {
                            debug!(
                                "server",
                                "a directory request was refused: {}",
                                error.code()
                            );
                        }
                    }
                })
            {
                warn!("server", "the directory worker is unavailable: {error}");
            }
        }
        Ok(())
    }
}
struct Slot(Arc<AtomicUsize>);
impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
fn public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_unspecified()
                && !ip.is_multicast()
                && !ip.is_broadcast()
                && !ip.is_documentation()
                && ip.octets()[0] != 0
                && ip.octets()[0] < 240
        }
        IpAddr::V6(ip) => {
            !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.is_multicast()
                && !ip.is_unique_local()
                && !ip.is_unicast_link_local()
        }
    }
}
fn answer(socket: TcpStream, listings: &Mutex<Listings>, allow_local: bool) -> Result<(), Error> {
    let peer = socket.peer_addr()?;
    let mut wire = Wire::new(socket)?;
    let line = wire.read()?;
    answer_wire(wire, peer, &line, listings, allow_local)
}
pub(super) fn answer_wire(
    mut wire: Wire,
    peer: SocketAddr,
    line: &str,
    listings: &Mutex<Listings>,
    allow_local: bool,
) -> Result<(), Error> {
    let fields = line.split_whitespace().collect::<Vec<_>>();
    let response = match fields.as_slice() {
        ["ANNOUNCE", "1", port] => {
            let port = port
                .parse::<u16>()
                .ok()
                .filter(|port| *port >= 1024)
                .ok_or(Error::BadFrame)?;
            if !allow_local && !public(peer.ip()) {
                return Err(Error::BadFrame);
            }
            let address = SocketAddr::new(peer.ip().to_canonical(), port);
            let info = discovery::query(address)?;
            listings
                .lock()
                .map_err(|_| Error::BadFrame)?
                .insert(address, info, Instant::now())?;
            "ANNOUNCED 1 90".to_owned()
        }
        ["BROWSE", "1", cursor] => {
            let cursor = if *cursor == "-" {
                None
            } else {
                Some(cursor.parse::<SocketAddr>().map_err(|_| Error::BadFrame)?)
            };
            let page = listings
                .lock()
                .map_err(|_| Error::BadFrame)?
                .page(cursor, Instant::now());
            format!("SERVERS 1 {}", discovery::encode(&page)?)
        }
        _ => return Err(Error::BadFrame),
    };
    wire.write(&response)
}
impl Shared {
    /// The name players see.
    pub(crate) fn name(&self) -> String {
        self.public_name
            .read()
            .ok()
            .and_then(|name| name.clone())
            .unwrap_or_else(|| "ROME VI dedicated server".into())
    }
    pub(super) fn public_info(&self) -> Result<Info, Error> {
        let lobby = self.lobby.lock().map_err(|_| Error::BadFrame)?;
        let players = lobby
            .seats
            .values()
            .filter(|seat| seat.left.is_none() && seat.connection != 0)
            .count();
        Ok(Info {
            name: self.name(),
            protocol: romevi_session::VERSION.into(),
            mode: romevi_session::MODE.into(),
            players,
            capacity: self.capacity.load(Ordering::Acquire),
            password: !self.account_only.load(Ordering::Acquire) && !self.key.is_empty(),
            sign_in: self.accounts.get().is_some(),
            launcher: self.require_launcher.load(Ordering::Acquire),
            public_key: self.accounts.get().map(|accounts| accounts.public_key()),
        })
    }
}
impl Server {
    pub fn enable_directory(&self) -> std::io::Result<()> {
        self.shared
            .directory
            .set(Mutex::default())
            .map_err(|_| std::io::Error::other("directory already configured"))
    }
    pub fn set_name(&self, name: &str) -> Result<(), Error> {
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
            return Err(Error::BadFrame);
        }
        let mut slot = self
            .shared
            .public_name
            .write()
            .unwrap_or_else(|e| e.into_inner());
        *slot = Some(name.into());
        Ok(())
    }
    /// Registration runs until this server is dropped, without blocking players.
    pub fn advertise(&self, directory: SocketAddr, public_port: u16) -> std::io::Result<()> {
        if public_port < 1024 {
            return Err(std::io::Error::other(
                "public game port must be 1024 or higher",
            ));
        }
        let weak = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("romevi-directory-heartbeat".into())
            .spawn(move || {
                // run() starts accepting immediately after configuration completes.
                let mut next = Instant::now() + Duration::from_secs(1);
                loop {
                    if weak.strong_count() == 0 {
                        break;
                    }
                    if Instant::now() >= next {
                        match discovery::exchange(directory, &format!("ANNOUNCE 1 {public_port}")) {
                            Ok(reply) if reply == "ANNOUNCED 1 90" => {}
                            Ok(_) => {
                                warn!("server", "the directory refused this server's registration")
                            }
                            Err(error) => {
                                warn!("server", "the directory is unreachable: {}", error.code())
                            }
                        }
                        next = Instant::now() + HEARTBEAT;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            })?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn info() -> Info {
        Info {
            name: "Shared world".into(),
            protocol: romevi_session::VERSION.into(),
            mode: "free-roam".into(),
            players: 0,
            capacity: 8,
            password: false,
            sign_in: true,
            launcher: true,
            public_key: Some("a".repeat(64)),
        }
    }
    #[test]
    fn registration_expires_and_pagination_never_repeats_a_row() {
        let now = Instant::now();
        let mut listings = Listings::default();
        for port in 2000..2020 {
            listings
                .insert(SocketAddr::from(([127, 0, 0, 1], port)), info(), now)
                .unwrap_or_else(|_| ());
        }
        assert_eq!(listings.0.len(), 8);
        for last in 2..6 {
            for port in 2000..2008 {
                listings
                    .insert(SocketAddr::from(([127, 0, 0, last], port)), info(), now)
                    .unwrap();
            }
        }
        let page = listings.page(None, now);
        assert_eq!(page.servers.len(), discovery::PAGE);
        let page2 = listings.page(page.next, now);
        assert!(
            page2
                .servers
                .iter()
                .all(|row| row.address > page.next.unwrap())
        );
        assert!(listings.page(None, now + LIFE).servers.is_empty());
    }
    #[test]
    fn only_public_addresses_are_callback_targets_by_default() {
        for value in [
            "127.0.0.1",
            "10.0.0.1",
            "169.254.169.254",
            "::1",
            "fc00::1",
            "0.1.2.3",
            "224.0.0.1",
        ] {
            assert!(!public(value.parse().unwrap()), "{value}");
        }
        assert!(public("8.8.8.8".parse().unwrap()));
    }
}
