// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reaching the server (`sv_reach`, `sv_upnp`, `sv_stun`): what the hub keeps of it, and the
//! workers a running server keeps for it.
//!
//! - Launchers on this PC and the home network are answered ([`crate::net::lan`]).
//! - With `sv_upnp on`, the router forwards the port ([`forward_port`], before the lease, so
//!   the portal hears the port players use), renewed while the server runs.
//! - Unless `sv_reach home`: every [`OUTSIDE_EVERY`] the server's own socket asks a STUN
//!   server where its router puts it outside (which also keeps that way open), and the
//!   heartbeat tells the portal the port; and the server waits on the portal for players
//!   joining by invite and knocks on each one's address ([`KNOCKS`] times), so its router
//!   lets them in.
use std::{
    net::SocketAddr,
    sync::{Arc, Mutex, OnceLock, RwLock, Weak},
    thread,
    time::{Duration, Instant},
};

use crate::{
    Server,
    app::Hub,
    net::{
        lan,
        reach::ReachSettings,
        upnp::{self, Mapping},
    },
    portal::{Invite, Portal, Reached},
};
use romevi_session::lan::Found;

/// The longest an invite code lasts, in hours, as the portal allows.
pub(crate) use crate::portal::MAX_INVITE_HOURS;

/// How often the server asks where its router puts it outside: inside the shortest time a
/// home router keeps an idle UDP way open (about half a minute).
pub(crate) const OUTSIDE_EVERY: Duration = Duration::from_secs(20);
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
    /// server.cfg's reach settings, once the workers started.
    pub(crate) settings: OnceLock<ReachSettings>,
    /// The UDP port launchers on the home network ask, once it answers; `None` inside when
    /// every LAN port was taken.
    pub(crate) lan_port: OnceLock<Option<u16>>,
    /// Where the server's router puts its socket outside, as STUN saw it last.
    pub(crate) outside: RwLock<Option<SocketAddr>>,
    /// The port the router forwards, with `sv_upnp on`.
    pub(crate) router: OnceLock<RouterPort>,
    /// The portal, for invites.
    pub(crate) portal: OnceLock<Arc<Portal>>,
}

impl Reachability {
    /// What each heartbeat tells the portal.
    pub(crate) fn reached(&self) -> Reached {
        let settings = self.settings.get().cloned().unwrap_or_default();
        let outside = *self.outside.read().unwrap_or_else(|e| e.into_inner());
        Reached {
            reach: settings.reach.word().to_owned(),
            outside_port: outside.map(|address| address.port()),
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
            Some(RouterPort(Arc::new(Mutex::new(mapping))))
        }
        Err(problem) => {
            warn!(
                "reach",
                "UPnP: {problem}; forward UDP port {port} in the router by hand, or invite friends with `invite`"
            );
            None
        }
    }
}

impl Server {
    /// Starts reaching the server as `settings` say: the home network's answers, the
    /// forward's renewal (`router`, from [`forward_port`]), and, unless `sv_reach home`, the
    /// outside address and the punches for players joining by invite (`portal`).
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
        let _ = hub.reach.portal.set(Arc::clone(&portal));
        if let Some(router) = router {
            let _ = hub.reach.router.set(router.clone());
            keep_forward(Arc::downgrade(hub), router)?;
        }
        let outside = settings.reach.from_outside();
        let stun = settings.stun.clone();
        let _ = hub.reach.settings.set(settings);
        if outside {
            keep_outside(Arc::downgrade(hub), stun)?;
            knock_for_punches(Arc::downgrade(hub), portal)?;
        }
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

/// Asks the STUN servers where the router puts the server's socket outside, every
/// [`OUTSIDE_EVERY`], until the server is gone.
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
                let servers = romevi_link::punch::resolve(&names);
                let seen = hub
                    .endpoint
                    .outside(&servers, Instant::now() + OUTSIDE_WITHIN);
                note_outside(&hub, seen, &mut failed_before);
                drop(hub);
                thread::sleep(OUTSIDE_EVERY);
            }
        })?;
    Ok(())
}

/// Keeps what STUN said, telling the log when it changes or first fails.
fn note_outside(hub: &Hub, seen: std::io::Result<SocketAddr>, failed_before: &mut bool) {
    match seen {
        Ok(address) => {
            *failed_before = false;
            let mut outside = hub.reach.outside.write().unwrap_or_else(|e| e.into_inner());
            if *outside != Some(address) {
                info!(
                    "reach",
                    "outside, players by invite reach this server at {address}"
                );
                *outside = Some(address);
            }
        }
        Err(error) => {
            if !*failed_before {
                warn!(
                    "reach",
                    "no STUN server answered ({error}); players by invite may not get through"
                );
            }
            *failed_before = true;
        }
    }
}

/// Waits on the portal for players joining by invite and knocks on each one's address, until
/// the server is gone.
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
        debug!("reach", "knocked for a player joining by invite");
    }
}

impl Hub {
    /// A new invite code for `hours`, from the portal; why not, in words for the console.
    pub(crate) fn invite(&self, hours: u32) -> Result<Invite, String> {
        self.invites_open()?
            .create_invite(hours)
            .map_err(|error| error.to_string())
    }

    /// Ends every invite code at once: how many were live.
    pub(crate) fn uninvite(&self) -> Result<u64, String> {
        self.invites_open()?
            .revoke_invites()
            .map_err(|error| error.to_string())
    }

    /// The portal, when invites are open on this server.
    fn invites_open(&self) -> Result<&Arc<Portal>, String> {
        let home = self
            .reach
            .settings
            .get()
            .is_some_and(|settings| !settings.reach.from_outside());
        if home {
            return Err(
                "sv_reach is home: invites are off. Set sv_reach friends (or everyone) in server.cfg and restart"
                    .into(),
            );
        }
        self.reach
            .portal
            .get()
            .ok_or_else(|| "the server is not on the portal yet".to_owned())
    }

    /// One line about reaching the server, for `status` and `reach`.
    pub(crate) fn reach_line(&self) -> String {
        let reach = self
            .reach
            .settings
            .get()
            .map_or("everyone", |settings| settings.reach.word());
        let lan = match self.reach.lan_port.get() {
            Some(Some(port)) => format!("home network on UDP {port}"),
            Some(None) => "home network: no free port".to_owned(),
            None => "home network off".to_owned(),
        };
        let router = self.reach.router.get().map_or_else(
            || "UPnP off".to_owned(),
            |router| format!("UPnP port {}", router.port()),
        );
        let outside = self
            .reach
            .outside
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .map_or_else(
                || "outside unknown".to_owned(),
                |address| format!("outside {address}"),
            );
        format!("{reach} · {lan} · {router} · {outside}")
    }
}

#[cfg(test)]
mod tests;
