// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One relay's link, on a thread of its own: resolve the relay, dial it from the game socket,
//! open its tunnel, check the path carries a full packet, then ping it and read its counts until
//! the link is lost; then dial again after 1, 2, 4 ... 30 seconds, resolving the name each time.
use super::State;
use crate::app::Hub;
use romevi_quic::{Endpoint, Reason, tunnel::OVERHEAD_V6};
use romevi_relay::{
    Secret,
    link::{self, Dialled, Line, close},
};
use std::{
    io,
    net::{SocketAddr, ToSocketAddrs},
    sync::Weak,
    thread,
    time::{Duration, Instant},
};

/// The packet every path carries (QUIC's first packet size).
const FULL_PACKET: usize = romevi_quic::config::INITIAL_MTU as usize;
/// The first ping's frame: as large as a full packet of an IPv6 player makes it.
pub(crate) const LINK_PING: usize = FULL_PACKET + OVERHEAD_V6;
/// The pings after the first: small, for the round trip.
const PING_BYTES: usize = 64;
/// How long a pong may take.
const PONG_WITHIN: Duration = Duration::from_secs(3);
/// How often the link is pinged.
const PING_EVERY: Duration = Duration::from_secs(5);
/// Missed pongs in a row that take the link down.
const MISSED_PINGS: u32 = 3;
/// The first wait before dialling again, doubled each failure up to [`LAST_RETRY`].
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(30);
/// How often a waiting thread looks whether the server is gone.
const WAKE_EVERY: Duration = Duration::from_millis(250);

/// How one attempt ended.
enum Ended {
    /// It never linked, and why.
    Failed(String),
    /// It was linked and the link was lost, and why.
    Lost(String),
    /// The server is gone.
    Gone,
}

/// Starts relay `index`'s thread.
pub(super) fn start(
    weak: Weak<Hub>,
    index: usize,
    named: String,
    secret: Secret,
) -> io::Result<()> {
    thread::Builder::new()
        .name("romevi-relay-link".into())
        .spawn(move || keep_linked(&weak, index, &named, &secret))?;
    Ok(())
}

/// Links, and links again, until the server is gone. A reason is logged once, until it changes.
fn keep_linked(weak: &Weak<Hub>, index: usize, named: &str, secret: &Secret) {
    let mut retry = FIRST_RETRY;
    let mut said = String::new();
    loop {
        let reason = match attempt(weak, index, named, secret) {
            Ended::Gone => return,
            Ended::Lost(reason) => {
                retry = FIRST_RETRY;
                warn!("relay", "relay {named} lost: {reason}; linking again");
                reason
            }
            Ended::Failed(reason) => {
                if reason != said {
                    warn!("relay", "{reason}; trying again");
                }
                retry = (retry * 2).min(LAST_RETRY);
                reason
            }
        };
        if let Some(hub) = weak.upgrade() {
            let shown = reason.clone();
            hub.owner_relays.update(index, move |relay| {
                relay.state = State::Down(shown);
                relay.answering = false;
            });
        }
        said = reason;
        if !wait(weak, retry) {
            return;
        }
    }
}

/// Sleeps `time` in steps; false when the server is gone.
fn wait(weak: &Weak<Hub>, time: Duration) -> bool {
    let until = Instant::now() + time;
    while Instant::now() < until {
        if weak.strong_count() == 0 {
            return false;
        }
        thread::sleep(WAKE_EVERY.min(until.saturating_duration_since(Instant::now())));
    }
    weak.strong_count() > 0
}

/// One dial, and the link it makes until it is lost.
fn attempt(weak: &Weak<Hub>, index: usize, named: &str, secret: &Secret) -> Ended {
    let Some(hub) = weak.upgrade() else {
        return Ended::Gone;
    };
    let endpoint = hub.endpoint.clone();
    let Some(address) = resolve(named) else {
        return Ended::Failed(format!("the relay {named} does not resolve to an address"));
    };
    hub.owner_relays.update(index, |relay| {
        relay.link = Some(address);
        relay.state = State::Dialling;
    });
    drop(hub);
    let dialled = match link::dial(&endpoint, address, secret) {
        Ok(dialled) => dialled,
        Err(error) => return Ended::Failed(format!("the relay at {address} {error}")),
    };
    // Only a relay on this PC can see a player on this PC.
    let loopback_players = address.ip().to_canonical().is_loopback();
    endpoint.tunnel_open(address, dialled.keys.clone(), loopback_players);
    let Ok(round_trip) = endpoint.tunnel_ping(address, LINK_PING, Instant::now() + PONG_WITHIN)
    else {
        endpoint.tunnel_close(address);
        dialled
            .connection
            .close(close::UNLINKED, "the path is too small");
        return Ended::Failed(format!(
            "the path to the relay at {address} does not carry {LINK_PING}-byte datagrams"
        ));
    };
    let players = players_address(address, &dialled);
    let Some(hub) = weak.upgrade() else {
        return Ended::Gone;
    };
    hub.owner_relays.update(index, |relay| {
        relay.state = State::Linked;
        relay.players = Some(players);
        relay.round_trip = Some(round_trip);
        relay.answering = true;
    });
    info!(
        "relay",
        "relay {address} linked · players connect to {players} · {} ms",
        round_trip.as_millis()
    );
    drop(hub);
    let reason = keep(weak, index, &endpoint, address, dialled);
    endpoint.tunnel_close(address);
    match weak.strong_count() {
        0 => Ended::Gone,
        _ => Ended::Lost(reason),
    }
}

/// The relay's address: the first a name resolves to.
fn resolve(named: &str) -> Option<SocketAddr> {
    named.to_socket_addrs().ok()?.next()
}

/// Where players connect to the relay: relay.toml's `relay_public` when it names one (resolved
/// here), else the relay's own address at its players' port.
fn players_address(link: SocketAddr, dialled: &Dialled) -> SocketAddr {
    dialled
        .public
        .as_deref()
        .and_then(resolve)
        .unwrap_or_else(|| SocketAddr::new(link.ip(), dialled.players_port))
}

/// Reads the relay's counts and pings it until the link is lost; why it was.
fn keep(
    weak: &Weak<Hub>,
    index: usize,
    endpoint: &Endpoint,
    address: SocketAddr,
    mut dialled: Dialled,
) -> String {
    let mut missed = 0u32;
    let mut next_ping = Instant::now() + PING_EVERY;
    loop {
        if let Some(reason) = dialled.connection.closed() {
            return lost(&reason);
        }
        let Some(hub) = weak.upgrade() else {
            dialled
                .connection
                .close(close::UNLINKED, "the server stopped");
            return "the server stopped".to_owned();
        };
        let until = next_ping.min(Instant::now() + WAKE_EVERY);
        match dialled.lines.next(Some(until)) {
            Ok(Line::Stats(stats)) => hub.owner_relays.update(index, |relay| relay.stats = stats),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {}
            Err(error) => {
                dialled.connection.close(close::UNLINKED, "the link broke");
                return dialled
                    .connection
                    .closed()
                    .map_or_else(|| error.to_string(), |reason| lost(&reason));
            }
        }
        if Instant::now() < next_ping {
            continue;
        }
        next_ping = Instant::now() + PING_EVERY;
        drop(hub);
        let answer = endpoint.tunnel_ping(address, PING_BYTES, Instant::now() + PONG_WITHIN);
        missed = if answer.is_ok() { 0 } else { missed + 1 };
        if missed >= MISSED_PINGS {
            dialled
                .connection
                .close(close::UNLINKED, "pings went unanswered");
            return format!("{MISSED_PINGS} pings in a row went unanswered");
        }
        if let (Ok(round_trip), Some(hub)) = (answer, weak.upgrade()) {
            hub.owner_relays
                .update(index, |relay| relay.round_trip = Some(round_trip));
        }
    }
}

/// Why a link's connection ended, for the log.
fn lost(reason: &Reason) -> String {
    match reason {
        Reason::Closed { code, .. } if *code == u64::from(close::STOPPING) => {
            "the relay stopped".to_owned()
        }
        Reason::Closed { code, .. } if *code == u64::from(close::REPLACED) => {
            "another link to the relay took its place (is a second server using this relay?)"
                .to_owned()
        }
        Reason::TimedOut => "nothing was heard from it".to_owned(),
        Reason::Stopped | Reason::Local { .. } => "the server stopped".to_owned(),
        other => format!("{other:?}"),
    }
}
