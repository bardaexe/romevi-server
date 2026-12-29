// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portal's HTTP client: the license's requests and the portal's answers and refusals.
use std::{collections::BTreeMap, net::IpAddr, time::Duration};

use anyhow::{Context, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::assets::unpack;
use super::lease::{Lease, lease};
use crate::config::LICENSE_PREFIX;

/// Responses other than packages are small; packages are capped like portal uploads.
const MAX_REPLY: u64 = 1 << 20;
pub(super) const MAX_PACKAGE: u64 = 64 << 20;
/// The longest license key taken, in bytes.
const MAX_LICENSE_KEY: usize = 96;
/// How long a call to the portal may take, and its connection.
const CALL_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// How long releasing the lease may take: a closing window gives the process seconds.
const RELEASE_TIMEOUT: Duration = Duration::from_secs(4);
/// A version id: a UUID, in characters.
const VERSION_ID_LEN: usize = 36;

/// The HTTP statuses the portal's answers are read by.
mod status {
    pub(super) const OK: u16 = 200;
    pub(super) const NO_CONTENT: u16 = 204;
    pub(super) const LAST_SUCCESS: u16 = 299;
    pub(super) const FIRST_REDIRECT: u16 = 300;
    pub(super) const FIRST_CLIENT_ERROR: u16 = 400;
    pub(super) const REQUEST_TIMEOUT: u16 = 408;
    pub(super) const TOO_MANY_REQUESTS: u16 = 429;
    pub(super) const FIRST_SERVER_ERROR: u16 = 500;
}

/// What marks a random UUID: the version (4) in the high half of byte 6, the variant (RFC 4122)
/// in the top bits of byte 8.
const UUID_VERSION_BYTE: usize = 6;
const UUID_VERSION: u8 = 0x40;
const UUID_VERSION_KEEP: u8 = 0x0f;
const UUID_VARIANT_BYTE: usize = 8;
const UUID_VARIANT: u8 = 0x80;
const UUID_VARIANT_KEEP: u8 = 0x3f;

/// What the portal said no to, when it answered.
#[derive(Debug)]
pub enum PortalError {
    /// Another server holds this license's lease.
    InUse,
    /// This server's lease expired or was taken over: open a new one.
    LeaseLost,
    /// Any other refusal: the license is unknown, rotated, the owner is disabled, ...
    Refused {
        status: u16,
        code: String,
        message: String,
    },
    /// No answer: network, TLS or a portal outage. Worth retrying.
    Unavailable(String),
    /// The server is behind relays and the portal's lease does not say `relayed`: an older
    /// portal, which would list the server's own address.
    RelaysUnsupported,
}

impl std::fmt::Display for PortalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InUse => f.write_str("this license key is already running another server"),
            Self::LeaseLost => f.write_str("the license lease was lost"),
            Self::Refused { message, code, .. } => {
                write!(f, "the portal refused: {message} ({code})")
            }
            Self::Unavailable(why) => write!(f, "the portal is unreachable: {why}"),
            Self::RelaysUnsupported => f.write_str("the portal does not support relays yet"),
        }
    }
}

impl std::error::Error for PortalError {}

/// What the server tells the portal when it opens its lease.
#[derive(Debug, Clone)]
pub struct Report {
    pub hostname: String,
    pub game_mode: String,
    pub version: String,
    /// The game port players connect to (UDP).
    pub port: u16,
    pub max_players: usize,
    /// The server key (64 lowercase hex): the fingerprint of the certificate the server
    /// presents. The portal lists it, probes with it pinned, and gives it to the launchers that
    /// join.
    pub key: String,
    /// Behind the owner's relays (`sv_relay`): the portal stores no address from the request and
    /// lists the relay a heartbeat names.
    pub relayed: bool,
    /// The server reports to another list, or to none (`sv_server_list`): the portal leaves it out
    /// of its own.
    pub unlisted: bool,
}

/// What each heartbeat says about reaching the server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reached {
    /// The port the server's router gives its socket outside, as STUN saw it, when the router
    /// keeps that port for every address (players can punch through it); `None` otherwise. The
    /// portal lists a server with one even when its probe cannot get in.
    pub outside_port: Option<u16>,
    /// Behind relays: where players connect to the relay the portal should list; `None` while
    /// no relay is linked (the server is not listed then).
    pub relay: Option<std::net::SocketAddr>,
}

/// What opening the lease says: the server, and whether it is behind relays.
pub(super) fn session_body(instance: &str, report: &Report, players: usize) -> Value {
    let mut body = json!({
        "instance_id": instance,
        "port": report.port,
        "hostname": report.hostname,
        "game_mode": report.game_mode,
        "version": report.version,
        "players": players,
        "max_players": report.max_players,
        "key": report.key,
        "relayed": report.relayed,
    });
    // Left out for a server on the portal's list, as ever.
    if report.unlisted {
        body["unlisted"] = true.into();
    }
    // Left out while the server asks for nothing.
    if let Some(level) = crate::identity::auth::door::Door::asked() {
        body["guard"] = level.into();
    }
    body
}

/// What a heartbeat says: the players (now, and the slots), who plays, and how the server is
/// reached (the port outside, or the relay to list).
pub(super) fn heartbeat_body(
    instance: &str,
    (players, max_players): (usize, usize),
    accounts: &[String],
    reached: &Reached,
) -> Value {
    json!({
        "instance_id": instance,
        "players": players,
        "max_players": max_players,
        "accounts": accounts,
        "outside_port": reached.outside_port,
        "relay": reached.relay.map(|relay| relay.to_string()),
    })
}

#[derive(Debug, Clone)]
pub struct AssignedAsset {
    pub name: String,
    pub version_id: String,
    pub version: i64,
    pub sha256: String,
}

pub struct Portal {
    agent: ureq::Agent,
    base: String,
    authorization: Zeroizing<String>,
    instance: String,
}

impl Portal {
    /// `url` is the portal's origin (https; http only for a loopback address in development).
    pub fn new(url: &str, license_key: &str) -> anyhow::Result<Self> {
        let base = url.trim().trim_end_matches('/').to_owned();
        let host = base
            .strip_prefix("https://")
            .or_else(|| base.strip_prefix("http://"))
            .context("portal_url must start with https://")?;
        let host = host.split('/').next().unwrap_or_default();
        if host.is_empty() || base.contains(['?', '#', ' ']) {
            bail!("portal_url must be the portal's address, like https://portal.romevi.net");
        }
        if base.starts_with("http://") && !loopback(host) {
            bail!("portal_url must use https:// (http:// only for a local portal)");
        }
        let key = license_key.trim();
        if !key.starts_with(LICENSE_PREFIX)
            || key.len() > MAX_LICENSE_KEY
            || !key.bytes().all(|b| b.is_ascii_graphic())
        {
            bail!("license_key is not a ROME VI license key (it starts with {LICENSE_PREFIX})");
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(CALL_TIMEOUT))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .http_status_as_error(false)
            // Package downloads redirect to storage; that hop must not carry the license.
            .max_redirects(0)
            .user_agent(concat!("romevi-server/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Ok(Self {
            agent,
            base,
            authorization: Zeroizing::new(format!("License {key}")),
            instance: instance_id(),
        })
    }

    /// Opens this server's lease. `InUse` while another server runs on the key.
    pub fn start(&self, report: &Report, players: usize) -> Result<Lease, PortalError> {
        let body = session_body(&self.instance, report, players);
        lease(&self.post("/api/v1/game/session", &body)?)
    }

    /// Renews the lease. `LeaseLost` means it expired or another server took it. `accounts`:
    /// the portal accounts playing now, so their friends see which server they are on;
    /// `reached`: the port its router gives it outside, when players can punch through to it.
    pub fn heartbeat(
        &self,
        players: usize,
        max_players: usize,
        accounts: &[String],
        reached: &Reached,
    ) -> Result<Lease, PortalError> {
        let body = heartbeat_body(&self.instance, (players, max_players), accounts, reached);
        lease(&self.post("/api/v1/game/heartbeat", &body)?)
    }

    /// Ends the lease so the key is free at once; otherwise it expires on its own.
    pub fn release(&self) {
        // Quick or not at all: a closing window gives the process seconds.
        let body = json!({ "instance_id": self.instance }).to_string();
        let response = self
            .agent
            .post(format!("{}/api/v1/game/release", self.base))
            .config()
            .timeout_global(Some(RELEASE_TIMEOUT))
            .build()
            .header("authorization", self.authorization.as_str())
            .content_type("application/json")
            .send(body.as_bytes());
        match reply(response) {
            Ok(_) => info!(
                "portal",
                "released the license · the portal shows this server offline now"
            ),
            Err(error) => warn!(
                "portal",
                "could not release the license ({error}); the portal frees it within 90 s"
            ),
        }
    }

    /// The newest version of each asset assigned to this server.
    pub fn assets(&self) -> Result<Vec<AssignedAsset>, PortalError> {
        let reply = self.get_json("/api/v1/game/assets")?;
        let rows = reply.as_array().ok_or_else(|| unexpected("asset list"))?;
        rows.iter()
            .map(|row| {
                let text = |key: &str| {
                    row.get(key)
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .ok_or_else(|| unexpected(key))
                };
                Ok(AssignedAsset {
                    name: text("name")?,
                    version_id: text("version_id")?,
                    version: row
                        .get("version")
                        .and_then(Value::as_i64)
                        .unwrap_or_default(),
                    sha256: text("sha256")?,
                })
            })
            .collect()
    }

    /// Fetches, checks and unpacks one asset: its files, by path.
    pub fn fetch(&self, asset: &AssignedAsset) -> anyhow::Result<BTreeMap<String, Vec<u8>>> {
        if !asset
            .version_id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'-')
            || asset.version_id.len() != VERSION_ID_LEN
        {
            bail!("the portal sent an invalid version id");
        }
        let zip = self.package(&asset.version_id)?;
        let digest = hex(&Sha256::digest(&zip[..]));
        if !digest.eq_ignore_ascii_case(&asset.sha256) {
            bail!("the asset does not match its checksum");
        }
        unpack(&zip)
    }

    fn package(&self, version_id: &str) -> anyhow::Result<Vec<u8>> {
        self.download(
            &format!("/api/v1/game/assets/{version_id}/package"),
            MAX_PACKAGE,
        )
    }

    /// The file at the portal's `path`, at most `limit` bytes; a redirect to storage is
    /// followed without the license.
    pub(super) fn download(&self, path: &str, limit: u64) -> anyhow::Result<Vec<u8>> {
        let url = format!("{}{path}", self.base);
        let mut response = self
            .agent
            .get(&url)
            .header("authorization", self.authorization.as_str())
            .header("x-romevi-instance", &self.instance)
            .call()
            .map_err(|e| PortalError::Unavailable(e.to_string()))?;
        let status = response.status().as_u16();
        if (status::FIRST_REDIRECT..status::FIRST_CLIENT_ERROR).contains(&status) {
            // A short-lived storage link: fetched without the license.
            let location = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .context("redirect without a location")?
                .to_owned();
            if !location.starts_with("https://") && !location.starts_with("http://127.0.0.1") {
                bail!("the portal redirected to a non-https address");
            }
            let mut response = self
                .agent
                .get(&location)
                .call()
                .map_err(|e| PortalError::Unavailable(e.to_string()))?;
            if response.status().as_u16() != status::OK {
                bail!("storage answered {}", response.status());
            }
            return Ok(response
                .body_mut()
                .with_config()
                .limit(limit)
                .read_to_vec()?);
        }
        if status != status::OK {
            let body = response
                .body_mut()
                .with_config()
                .limit(MAX_REPLY)
                .read_to_vec()
                .unwrap_or_default();
            return Err(refusal(status, &body).into());
        }
        Ok(response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()?)
    }

    /// This run's instance id, which the portal's lease names.
    pub(crate) fn instance(&self) -> &str {
        &self.instance
    }

    /// A JSON request with the license, and the portal's JSON answer.
    pub(crate) fn post_json(&self, path: &str, body: &Value) -> Result<Value, PortalError> {
        self.post(path, body)
    }

    /// [`Self::post_json`] with another time than [`CALL_TIMEOUT`]: a request the portal holds
    /// open, or a large answer to it.
    pub(crate) fn post_within(
        &self,
        path: &str,
        body: &Value,
        within: Duration,
    ) -> Result<Value, PortalError> {
        let bytes =
            serde_json::to_vec(body).map_err(|e| PortalError::Unavailable(e.to_string()))?;
        let response = self
            .agent
            .post(format!("{}{path}", self.base))
            .config()
            .timeout_global(Some(within))
            .build()
            .header("authorization", self.authorization.as_str())
            .content_type("application/json")
            .send(&bytes[..]);
        reply(response)
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value, PortalError> {
        let bytes =
            serde_json::to_vec(body).map_err(|e| PortalError::Unavailable(e.to_string()))?;
        let response = self
            .agent
            .post(format!("{}{path}", self.base))
            .header("authorization", self.authorization.as_str())
            .content_type("application/json")
            .send(&bytes[..]);
        reply(response)
    }

    pub(super) fn get_json(&self, path: &str) -> Result<Value, PortalError> {
        let response = self
            .agent
            .get(format!("{}{path}", self.base))
            .header("authorization", self.authorization.as_str())
            .header("x-romevi-instance", &self.instance)
            .call();
        reply(response)
    }
}

pub(super) fn reply(
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<Value, PortalError> {
    let mut response = response.map_err(|e| PortalError::Unavailable(e.to_string()))?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_REPLY)
        .read_to_vec()
        .map_err(|e| PortalError::Unavailable(e.to_string()))?;
    match status {
        status::NO_CONTENT => Ok(Value::Null),
        status::OK..=status::LAST_SUCCESS => {
            serde_json::from_slice(&body).map_err(|_| unexpected("reply"))
        }
        _ => Err(refusal(status, &body)),
    }
}

pub(super) fn refusal(status: u16, body: &[u8]) -> PortalError {
    let error = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v.get("error").cloned())
        .unwrap_or(Value::Null);
    let code = error
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    match code.as_str() {
        "license_in_use" => PortalError::InUse,
        "lease_lost" => PortalError::LeaseLost,
        _ if status >= status::FIRST_SERVER_ERROR
            || status == status::TOO_MANY_REQUESTS
            || status == status::REQUEST_TIMEOUT =>
        {
            PortalError::Unavailable(format!("status {status}"))
        }
        _ => PortalError::Refused {
            status,
            message: error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("no reason given")
                .to_owned(),
            code,
        },
    }
}

pub(super) fn unexpected(what: &str) -> PortalError {
    PortalError::Unavailable(format!("unexpected reply from the portal ({what})"))
}

/// A random UUID (version 4) for this run of the server.
pub(super) fn instance_id() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the operating system's random source");
    bytes[UUID_VERSION_BYTE] = (bytes[UUID_VERSION_BYTE] & UUID_VERSION_KEEP) | UUID_VERSION;
    bytes[UUID_VARIANT_BYTE] = (bytes[UUID_VARIANT_BYTE] & UUID_VARIANT_KEEP) | UUID_VARIANT;
    let text = hex(&bytes);
    // The hex digits in the UUID's groups of 8, 4, 4, 4 and 12.
    format!(
        "{}-{}-{}-{}-{}",
        &text[0..8],
        &text[8..12],
        &text[12..16],
        &text[16..20],
        &text[20..32]
    )
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn loopback(host: &str) -> bool {
    let name = host
        .rsplit_once(':')
        .filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit()))
        .map_or(host, |(h, _)| h);
    let name = name.trim_start_matches('[').trim_end_matches(']');
    name.eq_ignore_ascii_case("localhost")
        || name.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}
