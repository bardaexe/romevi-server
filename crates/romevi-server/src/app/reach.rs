// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reaching the server (`sv_upnp`, `sv_stun`): what the hub keeps of it, and the workers a
//! running server keeps for it.
//!
//! - Launchers on this PC and the home network are answered ([`crate::net::lan`]).
//! - With `sv_upnp on`, the router forwards the port ([`forward_port`], before the lease, so
//!   the portal hears the port players use), renewed while the server runs.
//! - Every [`OUTSIDE_EVERY`] the server's own socket asks two STUN servers, one after the other,
//!   where its router puts it outside (which also keeps that way open). When both see the same
//!   port, the router keeps one port for every address (it can be punched through), and the
//!   heartbeat tells the portal that port: the portal then lists the server even when its own
//!   probe cannot get in. A router that shows each address another port is not told.
//! - The server waits on the portal for players joining it from the server list who cannot get
//!   in directly, and knocks on each one's address ([`KNOCKS`] times), so its router lets them in.
//! - Behind the owner's relays (`sv_relay`) with `sv_relay_direct off`, players from the internet
//!   come through a relay only: the outside address and the punches are not needed and do not
//!   start, and the heartbeat names the relay instead.
use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, OnceLock, RwLock, Weak},
    thread,
    time::{Duration, Instant},
};

mod between;

use between::{Between, WHAT_WORKS};

use crate::{
    Server,
    app::Hub,
    net::{
        lan,
        reach::ReachSettings,
        upnp::{self, Mapping},
    },
    portal::{Portal, Reached},
};
use romevi_session::lan::Found;

/// How often the server asks where its router puts it outside: inside the shortest time a
/// home router keeps an idle UDP way open (about half a minute).
pub(crate) const OUTSIDE_EVERY: Duration = Duration::from_secs(20);
/// How many STUN servers are asked each time: two seeing the same port show the router keeps
/// one port for every address.
const STEADY_CHECKS: usize = 2;
/// How long one STUN question may take.
const OUTSIDE_WITHIN: Duration = Duration::from_secs(3);
/// Knocks sent for each player: one lost on the way is no loss.
pub(crate) const KNOCKS: usize = 3;
/// After a failed request for punches, the next is tried this much later.
const PUNCHES_RETRY: Duration = Duration::from_secs(10);
/// How often the forward's worker wakes to see whether the server is gone.
const RENEW_WAKE_EVERY: Duration = Duration::from_secs(1);

/// What the hub keeps of reaching the server.
#[derive(Default)]
pub(crate) struct Reachability {
    /// server.toml's reach settings, once the workers started.
    pub(crate) settings: OnceLock<ReachSettings>,
    /// The UDP port launchers on the home network ask, once it answers; `None` inside when
    /// every LAN port was taken.
    pub(crate) lan_port: OnceLock<Option<u16>>,
    /// Where the server's router puts its socket outside, as STUN saw it last.
    pub(crate) outside: RwLock<Option<Outside>>,
    /// The port the router forwards, with `sv_upnp on`.
    pub(crate) router: OnceLock<RouterPort>,
}

/// Where the router puts the server's socket outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Outside {
    /// The address the first STUN server saw.
    pub(crate) address: SocketAddr,
    /// Every STUN server asked answered and saw the same address: the router keeps one port
    /// for every address it talks to, so players can punch through it.
    pub(crate) steady: bool,
}

impl Outside {
    /// What the `asked` STUN servers, asked one after the other, saw; `None` when none answered.
    pub(crate) fn from_answers(seen: &[SocketAddr], asked: usize) -> Option<Self> {
        let address = *seen.first()?;
        Some(Self {
            address,
            steady: seen.len() == asked && seen.iter().all(|other| *other == address),
        })
    }
}

impl Reachability {
    /// What each heartbeat tells the portal: the port outside, only when players can punch
    /// through the router to it.
    pub(crate) fn reached(&self) -> Reached {
        let outside = *self.outside.read().unwrap_or_else(|e| e.into_inner());
        Reached {
            outside_port: outside
                .filter(|outside| outside.steady)
                .map(|outside| outside.address.port()),
            relay: None,
        }
    }
}

/// A port the home router forwards to this server: kept by the server's workers (renewed) and
/// by whoever closes the server (taken back).
#[derive(Clone)]
pub struct RouterPort(Arc<Mutex<Mapping>>);

impl RouterPort {
    /// The port players use from outside.
    pub fn port(&self) -> u16 {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).port
    }

    /// The router's own address outside, when it said it.
    fn outside(&self) -> Option<IpAddr> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).outside
    }

    /// Takes the forward back (unless it was there before the server).
    pub fn close(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).close();
    }

    fn renew(&self) -> Result<(), upnp::Problem> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).renew()
    }
}

/// Asks the home router to forward UDP `port` (`sv_upnp on`); `None`, with the reason in the
/// log, when it would not. Blocks for some seconds.
pub fn forward_port(port: u16) -> Option<RouterPort> {
    match upnp::open(port, upnp::SEARCH_ADDRESS, upnp::SEARCH_WAIT) {
        Ok(mapping) => {
            let outside = mapping
                .outside
                .map_or_else(String::new, |ip| format!(" at {ip}"));
            info!(
                "reach",
                "the router forwards UDP port {}{outside} to this server (UPnP)", mapping.port
            );
            if let Some(between) = Between::of(mapping.outside, None) {
                warn!(
                    "reach",
                    "that does not open the port to the internet: {between}"
                );
            }
            Some(RouterPort(Arc::new(Mutex::new(mapping))))
        }
        Err(problem) => {
            warn!(
                "reach",
                "UPnP: {problem}; forward UDP port {port} in the router by hand"
            );
            None
        }
    }
}

impl Server {
    /// Starts reaching the server as `settings` say: the home network's answers, the
    /// forward's renewal (`router`, from [`forward_port`]), the outside address, and the punches
    /// for players joining from the server list through the router (`portal`).
    pub fn start_reach(
        &self,
        settings: ReachSettings,
        router: Option<RouterPort>,
        portal: Arc<Portal>,
    ) -> std::io::Result<()> {
        let hub = &self.shared;
        let lan_port = lan::start(lan_answer(Arc::downgrade(hub)))?;
        match lan_port {
            Some(port) => info!(
                "reach",
                "answering launchers on the home network on UDP {port}"
            ),
            None => warn!(
                "reach",
                "every home-network port is taken; launchers nearby will not find this server"
            ),
        }
        let _ = hub.reach.lan_port.set(lan_port);
        if let Some(router) = router {
            let _ = hub.reach.router.set(router.clone());
            keep_forward(Arc::downgrade(hub), router)?;
        }
        let stun = settings.stun.clone();
        let _ = hub.reach.settings.set(settings);
        if hub.owner_relays.on() && !hub.owner_relays.direct() {
            info!(
                "reach",
                "behind a relay: players from the internet connect through it; no outside address or punches needed"
            );
            return Ok(());
        }
        keep_outside(Arc::downgrade(hub), stun)?;
        knock_for_punches(Arc::downgrade(hub), portal)?;
        Ok(())
    }
}

/// What the home network is told: this server's facts, port and key; `None` once it is gone.
fn lan_answer(weak: Weak<Hub>) -> lan::Answer {
    Arc::new(move || {
        let hub = weak.upgrade()?;
        let info = hub.public_info().ok()?;
        Some(Found {
            port: hub.address.port(),
            key: hub.server_key.to_string(),
            info,
        })
    })
}

/// Renews the router's forward until the server is gone.
fn keep_forward(weak: Weak<Hub>, router: RouterPort) -> std::io::Result<()> {
    thread::Builder::new()
        .name("romevi-upnp".into())
        .spawn(move || {
            let mut next = Instant::now() + upnp::RENEW_EVERY;
            while weak.strong_count() > 0 {
                thread::sleep(RENEW_WAKE_EVERY);
                if Instant::now() < next {
                    continue;
                }
                next = Instant::now() + upnp::RENEW_EVERY;
                if let Err(problem) = router.renew() {
                    warn!("reach", "UPnP: renewing the forward failed: {problem}");
                }
            }
        })?;
    Ok(())
}

/// Asks the STUN servers (the first [`STEADY_CHECKS`], one after the other) where the router
/// puts the server's socket outside, every [`OUTSIDE_EVERY`], until the server is gone.
fn keep_outside(weak: Weak<Hub>, stun: Vec<String>) -> std::io::Result<()> {
    let names: Vec<String> = if stun.is_empty() {
        romevi_link::punch::DEFAULT_STUN
            .iter()
            .map(|name| (*name).to_owned())
            .collect()
    } else {
        stun
    };
    thread::Builder::new()
        .name("romevi-outside".into())
        .spawn(move || {
            let mut failed_before = false;
            loop {
                let Some(hub) = weak.upgrade() else { break };
                let asked = names.len().min(STEADY_CHECKS);
                let seen: Vec<SocketAddr> = names
                    .iter()
                    .take(asked)
                    .filter_map(|name| {
                        let servers = romevi_link::punch::resolve(std::slice::from_ref(name));
                        let deadline = Instant::now() + OUTSIDE_WITHIN;
                        hub.endpoint.outside(&servers, deadline).ok()
                    })
                    .collect();
                note_outside(
                    &hub,
                    Outside::from_answers(&seen, asked),
                    &mut failed_before,
                );
                drop(hub);
                thread::sleep(OUTSIDE_EVERY);
            }
        })?;
    Ok(())
}

/// Keeps what STUN said, telling the log when it changes or first fails.
fn note_outside(hub: &Hub, seen: Option<Outside>, failed_before: &mut bool) {
    let Some(seen) = seen else {
        if !*failed_before {
            warn!(
                "reach",
                "no STUN server answered; players get in only if the port is forwarded"
            );
        }
        *failed_before = true;
        return;
    };
    *failed_before = false;
    let mut outside = hub.reach.outside.write().unwrap_or_else(|e| e.into_inner());
    if *outside == Some(seen) {
        return;
    }
    *outside = Some(seen);
    let router = hub.reach.router.get().and_then(RouterPort::outside);
    let between = Between::of(router, Some(seen.address.ip()));
    if seen.steady {
        info!(
            "reach",
            "outside at {}: players from the server list get through the router", seen.address
        );
        // Told at the start already when the router's own address said it.
        if let Some(between @ Between::Elsewhere { .. }) = between {
            warn!(
                "reach",
                "players who join by the address do not get in: {between}"
            );
        }
    } else if let Some(between) = between {
        warn!(
            "reach",
            "players from the internet do not get in: the router shows this server at another port to each address ({}), and {between}",
            seen.address
        );
    } else {
        warn!(
            "reach",
            "the router shows this server at another port to each address ({}): players get in only if the port is forwarded (by hand, or with upnp = true under [network]); where the internet provider shares one address among customers no port can be forwarded, and {WHAT_WORKS}",
            seen.address
        );
    }
}

/// Waits on the portal for players joining through the router and knocks on each one's
/// address, until the server is gone.
fn knock_for_punches(weak: Weak<Hub>, portal: Arc<Portal>) -> std::io::Result<()> {
    thread::Builder::new()
        .name("romevi-punches".into())
        .spawn(move || {
            while weak.strong_count() > 0 {
                match portal.punches() {
                    Ok(addresses) => {
                        let Some(hub) = weak.upgrade() else { break };
                        knock(&hub, &addresses);
                    }
                    Err(error) => {
                        debug!("reach", "asking the portal for punches failed: {error}");
                        thread::sleep(PUNCHES_RETRY);
                    }
                }
            }
        })?;
    Ok(())
}

/// Knocks [`KNOCKS`] times on each address.
pub(crate) fn knock(hub: &Hub, addresses: &[SocketAddr]) {
    for address in addresses {
        for _ in 0..KNOCKS {
            let _ = hub.endpoint.knock(*address);
        }
        debug!("reach", "knocked for a player joining through the router");
    }
}

impl Hub {
    /// What each heartbeat tells the portal: behind relays, the relay players connect to (and no
    /// port outside, which the portal would ignore); else the port outside when it is punchable.
    pub(crate) fn reached(&self) -> Reached {
        match self.owner_relays.on() {
            true => Reached {
                outside_port: None,
                relay: self.owner_relays.primary(),
            },
            false => self.reach.reached(),
        }
    }

    /// One line about reaching the server, for `status` and `reach`.
    pub(crate) fn reach_line(&self) -> String {
        let lan = match self.reach.lan_port.get() {
            Some(Some(port)) => format!("home network on UDP {port}"),
            Some(None) => "home network: no free port".to_owned(),
            None => "home network off".to_owned(),
        };
        let seen = *self.reach.outside.read().unwrap_or_else(|e| e.into_inner());
        let router = self.reach.router.get().map_or_else(
            || "UPnP off".to_owned(),
            |router| {
                let between = Between::of(router.outside(), seen.map(|seen| seen.address.ip()));
                let between = between.map_or_else(String::new, |it| format!(" ({})", it.short()));
                format!("UPnP port {}{between}", router.port())
            },
        );
        let outside = seen.map_or_else(
            || "outside unknown".to_owned(),
            |outside| match outside.steady {
                true => format!("outside {} (punchable)", outside.address),
                false => format!("outside {} (the port changes)", outside.address),
            },
        );
        match self.relays_line() {
            Some(relays) => format!("{lan} · {router} · {relays}"),
            None => format!("{lan} · {router} · {outside}"),
        }
    }
}

#[cfg(test)]
mod tests;
