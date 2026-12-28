// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server list this server reports to (`sv_server_list`): the portal's unless the owner names
//! another address, or none.
//!
//! Another list gets a small JSON `POST` ([`Facts::body`]) on the rhythm of the portal's
//! heartbeat, and one when the server closes. It is a stranger's address: it hears only what any
//! launcher may ask the server itself, never the license key, a token, or anything of a player.
//! Redirects are not followed, its answer is read for its status alone, and a list that is down
//! costs the server one line in the log.
//!
//! The license, sign-in, join tickets, bans and players' data stay with the portal whatever this
//! says.
use std::{
    net::{IpAddr, SocketAddr},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Duration,
};

use anyhow::bail;
use romevi_session::discovery::Info;
use serde_json::{Value as Json, json};

use crate::config::{Setting, Takes, Value, place};

const SERVER_LIST: &str = "sv_server_list";
/// The portal's own address, which stands for its list.
pub(crate) const PORTAL: &str = "https://portal.romevi.net";

pub(crate) const SETTINGS: &[Setting] = &[Setting::start(
    SERVER_LIST,
    place("network", "server_list"),
    Takes::Text,
    Value::Text(PORTAL),
    module_path!(),
)];

/// The form of a report; a change an older list could not read raises it.
const FORMAT: u32 = 1;
/// The longest address taken, in bytes.
const MAX_URL: usize = 500;
/// How long one report may take, and its connection.
const REPORT_WITHIN: Duration = Duration::from_secs(5);
const CONNECT_WITHIN: Duration = Duration::from_secs(3);
/// How long the word that the server closes may take: a closing window gives it seconds.
const CLOSE_WITHIN: Duration = Duration::from_secs(2);
/// The statuses that say a report was taken.
const TAKEN: std::ops::RangeInclusive<u16> = 200..=299;
const REDIRECTED: std::ops::RangeInclusive<u16> = 300..=399;
/// The random bytes that name one run of the server.
const RUN_BYTES: usize = 16;

/// Which list shows this server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerList {
    /// The portal's: what the lease and its heartbeats say.
    Portal,
    /// None: players join by its address.
    Nowhere,
    /// The one at this address.
    At(String),
}

impl ServerList {
    /// Read from server.toml's variables; an address that is not taken stops the start.
    pub fn read(variables: &[(String, String)]) -> anyhow::Result<Self> {
        let value = variables
            .iter()
            .rev()
            .find(|(name, _)| name == SERVER_LIST)
            .map(|(_, value)| value.trim());
        match value {
            None => Ok(Self::Portal),
            Some("") => Ok(Self::Nowhere),
            Some(url) if url.trim_end_matches('/').eq_ignore_ascii_case(PORTAL) => Ok(Self::Portal),
            Some(url) if allowed(url) => Ok(Self::At(url.to_owned())),
            Some(_) => bail!(
                "server_list under [network] takes the https:// address of a server list (http:// only for this PC or a private address like 192.168.1.5, up to {MAX_URL} characters, without a name or a password in it), or \"\" for no list"
            ),
        }
    }

    /// Whether the portal is told to leave this server out of its public list.
    pub fn not_on_the_portal(&self) -> bool {
        *self != Self::Portal
    }
}

/// Whether reports may go to `url`: https anywhere, http only where nobody on the way can read
/// or change it.
fn allowed(url: &str) -> bool {
    if url.len() > MAX_URL || !url.bytes().all(|byte| byte.is_ascii_graphic()) || url.contains('#')
    {
        return false;
    }
    let (secure, rest) = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
        (Some(rest), _) => (true, rest),
        (None, Some(rest)) => (false, rest),
        (None, None) => return false,
    };
    let authority = rest.split(['/', '?']).next().unwrap_or_default();
    // No `user:password@`: it would be sent, and `portal@elsewhere` reads as another host.
    let Some(host) = host(authority).filter(|_| !authority.contains('@')) else {
        return false;
    };
    secure || host.eq_ignore_ascii_case("localhost") || host.parse().is_ok_and(near)
}

/// The host of `host`, `host:port`, `[v6]` or `[v6]:port`.
fn host(authority: &str) -> Option<&str> {
    let (host, port) = match authority.strip_prefix('[') {
        Some(rest) => rest.split_once(']')?,
        None => match authority.find(':') {
            Some(at) => authority.split_at(at),
            None => (authority, ""),
        },
    };
    let port_ok = port.is_empty()
        || port
            .strip_prefix(':')
            .is_some_and(|port| port.parse::<u16>().is_ok_and(|port| port != 0));
    (port_ok && !host.is_empty()).then_some(host)
}

/// Whether `address` is this PC or in a private network.
fn near(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local(),
    }
}

/// What a report says of the server at one moment.
pub(crate) struct Facts {
    pub(crate) info: Info,
    /// The server key (64 hex digits), which a game needs to join.
    pub(crate) key: String,
    /// The release's number; none for a build made by hand.
    pub(crate) build: Option<u64>,
    /// Where players connect, as far as the server knows: its relay's address, or its own from
    /// outside. None: the list takes the address the report came from, unless `relayed`.
    pub(crate) address: Option<SocketAddr>,
    /// The game port (UDP), which counts while `address` is none.
    pub(crate) port: u16,
    /// Behind the owner's relays: the address the report comes from is not to be shown.
    pub(crate) relayed: bool,
    /// What the server asks of the anti-cheat.
    pub(crate) guard: Option<&'static str>,
    /// How often a report comes.
    pub(crate) every: Duration,
}

impl Facts {
    fn body(&self, run: &str, number: u64) -> Json {
        json!({
            "format": FORMAT,
            "state": "running",
            "run": run,
            "number": number,
            "next_seconds": self.every.as_secs(),
            "id": self.info.id,
            "name": self.info.name,
            "address": self.address.map(|address| address.ip().to_string()),
            "port": self.address.map_or(self.port, |address| address.port()),
            "relayed": self.relayed,
            "key": self.key,
            "protocol": self.info.protocol,
            "build": self.build,
            "mode": self.info.mode,
            "players": self.info.players,
            "max_players": self.info.capacity,
            "password": self.info.password,
            "sign_in": self.info.sign_in,
            "launcher": self.info.launcher,
            "guard": self.guard.unwrap_or("none"),
        })
    }
}

/// The reports of one run of the server to the list at one address.
pub struct Reports {
    agent: ureq::Agent,
    url: String,
    /// Names this run, so a list knows a restart from a late report.
    run: String,
    /// The reports sent.
    sent: AtomicU64,
    /// The server closes: nothing more is sent.
    closed: AtomicBool,
    /// Whether the last report was taken; the log says when that changes.
    taken: std::sync::Mutex<Option<bool>>,
}

impl Reports {
    /// Reports to the list at `url`, an address [`ServerList::read`] took.
    pub fn to(url: String) -> anyhow::Result<Self> {
        let mut run = [0; RUN_BYTES];
        getrandom::fill(&mut run)
            .map_err(|error| anyhow::anyhow!("no random number from the system: {error}"))?;
        Ok(Self {
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(REPORT_WITHIN))
                .timeout_connect(Some(CONNECT_WITHIN))
                .http_status_as_error(false)
                .max_redirects(0)
                .user_agent("romevi-server")
                .build()
                .into(),
            url,
            run: run.iter().map(|byte| format!("{byte:02x}")).collect(),
            sent: 0.into(),
            closed: false.into(),
            taken: None.into(),
        })
    }

    /// Sends one report, and says in the log when the list began or stopped to take them.
    pub(crate) fn report(&self, facts: &Facts) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let body = facts.body(&self.run, self.number());
        let answer = self.post(&body, REPORT_WITHIN);
        let mut taken = self.taken.lock().unwrap_or_else(|e| e.into_inner());
        if self.closed.load(Ordering::Acquire) || *taken == Some(answer.is_ok()) {
            return;
        }
        *taken = Some(answer.is_ok());
        match answer {
            Ok(()) => info!(
                "reach",
                "the server list at {} takes this server's reports",
                self.shown()
            ),
            Err(why) => warn!(
                "reach",
                "the server list at {} does not take this server's reports ({why}); they go on, and players can join by address",
                self.shown()
            ),
        }
    }

    /// Tells the list that the server closes, once.
    pub fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let body = json!({
            "format": FORMAT,
            "state": "closed",
            "run": self.run,
            "number": self.number(),
        });
        // A list that does not hear it sees the reports end.
        let _ = self.post(&body, CLOSE_WITHIN);
    }

    fn number(&self) -> u64 {
        self.sent.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn post(&self, body: &Json, within: Duration) -> Result<(), String> {
        let answer = self
            .agent
            .post(&self.url)
            .config()
            .timeout_global(Some(within))
            .build()
            .content_type("application/json")
            .send(body.to_string().as_bytes())
            .map_err(|error| error.to_string())?;
        // What else it answers is not read.
        match answer.status().as_u16() {
            status if TAKEN.contains(&status) => Ok(()),
            status if REDIRECTED.contains(&status) => Err(format!(
                "it sends them on to another address, HTTP {status}"
            )),
            status => Err(format!("HTTP {status}")),
        }
    }

    /// The address as the log shows it: what follows a `?` may be the owner's secret.
    fn shown(&self) -> &str {
        self.url.split('?').next().unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "server_list_tests.rs"]
mod tests;
