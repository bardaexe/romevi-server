// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The license lease: the key that lets one server run at a time.
use std::{
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use super::client::{Portal, PortalError, Report, unexpected};
use crate::config::{self, Setting, Takes, When};

/// The license key's setting: the portal's key for this server, read from server.cfg at start
/// and kept by the reader (never logged). And its opposite, a development server: no license
/// and no lease, on this PC only, refused while a license key is set.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting {
        name: "license_key",
        takes: Takes::Text,
        default: config::Value::Unset,
        owner: module_path!(),
        when: When::Start,
        variable: false,
    },
    Setting {
        name: "development_mode",
        takes: Takes::Switch,
        default: config::Value::Switch(false),
        owner: module_path!(),
        when: When::Start,
        variable: false,
    },
];

#[derive(Debug, Clone)]
pub struct Lease {
    pub lease: Duration,
    pub heartbeat: Duration,
    /// The most slots the portal's lease allows.
    pub max_players: usize,
    /// The portal account that owns the license: always an admin on this server. Older
    /// portals do not say.
    pub owner: Option<String>,
    /// The server's id on the portal (a lowercase UUID): `PUBLIC 1` names it, so the launcher on
    /// the same PC can show the server's page. Older portals do not say.
    pub server_id: Option<String>,
    /// The portal took the server as one behind relays: it stored no address of the request.
    /// Older portals do not say.
    pub relayed: bool,
}

/// The shortest and longest lease or heartbeat taken from the portal, in seconds.
const MIN_PERIOD_SECONDS: u64 = 5;
const MAX_PERIOD_SECONDS: u64 = 3600;
/// The heartbeat and the lease when the portal names none, in seconds.
const DEFAULT_HEARTBEAT_SECONDS: u64 = 30;
const DEFAULT_LEASE_SECONDS: u64 = 90;
/// The longest owner id taken, in bytes.
const MAX_OWNER_ID: usize = 64;
/// How long a key in use is waited for at start: a little past one default lease.
const IN_USE_WAIT: Duration = Duration::from_secs(100);
/// How many times an unreachable portal is tried again at start.
const UNAVAILABLE_ATTEMPTS: u32 = 5;
/// The wait between those tries.
const RETRY_EVERY: Duration = Duration::from_secs(5);

pub(super) fn lease(reply: &Value) -> Result<Lease, PortalError> {
    let seconds = |key: &str, default: u64| {
        reply
            .get(key)
            .and_then(Value::as_u64)
            .unwrap_or(default)
            .clamp(MIN_PERIOD_SECONDS, MAX_PERIOD_SECONDS)
    };
    let heartbeat = seconds("heartbeat_seconds", DEFAULT_HEARTBEAT_SECONDS);
    Ok(Lease {
        lease: Duration::from_secs(seconds("lease_seconds", DEFAULT_LEASE_SECONDS)),
        heartbeat: Duration::from_secs(heartbeat),
        max_players: reply
            .get("max_players")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| unexpected("lease"))?,
        owner: reply
            .get("owner_id")
            .and_then(Value::as_str)
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= MAX_OWNER_ID
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            })
            .map(str::to_owned),
        server_id: reply
            .get("server_id")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .filter(|id| romevi_session::discovery::portal_id(id)),
        relayed: reply
            .get("relayed")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

/// A server behind relays runs only on a lease the portal took as relayed: an older portal
/// would list its own address.
pub fn honours_relays(report: &Report, lease: &Lease) -> Result<(), PortalError> {
    match report.relayed && !lease.relayed {
        true => Err(PortalError::RelaysUnsupported),
        false => Ok(()),
    }
}

/// Opens the lease at startup. A previous run of this server that stopped without releasing it
/// holds the key until its lease expires, so `InUse` is retried for one lease period.
pub fn open_lease(portal: &Portal, report: &Report) -> anyhow::Result<Lease> {
    let started = Instant::now();
    let mut attempts = 0u32;
    loop {
        match portal.start(report, 0) {
            Ok(lease) => {
                if let Err(error) = honours_relays(report, &lease) {
                    portal.release();
                    return Err(error.into());
                }
                return Ok(lease);
            }
            Err(PortalError::InUse) if started.elapsed() < IN_USE_WAIT => {
                if attempts == 0 {
                    warn!(
                        "portal",
                        "this license key is in use. If that was this server's last run and it did not close cleanly, its lease ends within 90 seconds; waiting..."
                    );
                }
            }
            Err(PortalError::Unavailable(why)) if attempts < UNAVAILABLE_ATTEMPTS => {
                warn!("portal", "the portal is unreachable ({why}); retrying")
            }
            Err(error) => return Err(error.into()),
        }
        attempts += 1;
        thread::sleep(RETRY_EVERY);
    }
}
