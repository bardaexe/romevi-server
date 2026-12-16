// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The license lease: the key that lets one server run at a time.
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use super::client::{Portal, PortalError, Report, unexpected};
use crate::Server;
use crate::config::{self, Setting, Takes, When};

/// The license key's setting: the portal's key for this server, read from server.cfg at start
/// and kept by the reader (never logged).
pub(crate) const SETTINGS: &[Setting] = &[Setting {
    name: "license_key",
    takes: Takes::Text,
    default: config::Value::Unset,
    owner: module_path!(),
    when: When::Start,
    variable: false,
}];

#[derive(Debug, Clone)]
pub struct Lease {
    pub lease: Duration,
    pub heartbeat: Duration,
    /// The most players the owner's plan allows.
    pub max_players: usize,
    /// The portal account that owns the license: always an admin on this server. Older
    /// portals do not say.
    pub owner: Option<String>,
    /// The server's id on the portal (a lowercase UUID): `PUBLIC 1` names it, so the launcher on
    /// the same PC can show the server's page. Older portals do not say.
    pub server_id: Option<String>,
}

pub(super) fn lease(reply: &Value) -> Result<Lease, PortalError> {
    let seconds = |key: &str, default: u64| {
        reply
            .get(key)
            .and_then(Value::as_u64)
            .unwrap_or(default)
            .clamp(5, 3600)
    };
    let heartbeat = seconds("heartbeat_seconds", 30);
    Ok(Lease {
        lease: Duration::from_secs(seconds("lease_seconds", 90)),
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
                    && id.len() <= 64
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
    })
}

/// Opens the lease at startup. A previous run of this server that stopped without releasing it
/// holds the key until its lease expires, so `InUse` is retried for one lease period.
pub fn open_lease(portal: &Portal, report: &Report) -> anyhow::Result<Lease> {
    let started = Instant::now();
    let mut attempts = 0u32;
    loop {
        match portal.start(report, 0) {
            Ok(lease) => return Ok(lease),
            Err(PortalError::InUse) if started.elapsed() < Duration::from_secs(100) => {
                if attempts == 0 {
                    warn!(
                        "portal",
                        "this license key is in use. If that was this server's last run and it did not close cleanly, its lease ends within 90 seconds; waiting..."
                    );
                }
            }
            Err(PortalError::Unavailable(why)) if attempts < 5 => {
                warn!("portal", "the portal is unreachable ({why}); retrying")
            }
            Err(error) => return Err(error.into()),
        }
        attempts += 1;
        thread::sleep(Duration::from_secs(5));
    }
}

impl Server {
    /// Renews the lease until this server is dropped. A lease lost to an outage is reopened;
    /// one taken by another server ends this process, since a key runs one server at a time.
    pub fn keep_lease(
        &self,
        portal: Arc<Portal>,
        report: Report,
        lease: Lease,
    ) -> std::io::Result<()> {
        let weak = Arc::downgrade(&self.shared);
        self.ask_profiles_of(Arc::clone(&portal))?;
        thread::Builder::new().name("romevi-portal-lease".into()).spawn(move || {
            let mut lease = lease;
            let mut renewed = Instant::now();
            let mut next = Instant::now() + lease.heartbeat;
            loop {
                thread::sleep(Duration::from_millis(250));
                let Some(shared) = weak.upgrade() else { break };
                if Instant::now() < next {
                    continue;
                }
                let (players, capacity) = match shared.public_info() {
                    Ok(info) => (info.players, info.capacity),
                    Err(_) => (0, report.max_players),
                };
                let accounts = shared.playing_accounts();
                drop(shared);
                let result = match portal.heartbeat(players, capacity, &accounts) {
                    Err(PortalError::LeaseLost) => {
                        warn!("portal", "the license lease was lost; reopening it");
                        portal.start(&report, players)
                    }
                    other => other,
                };
                match result {
                    Ok(fresh) => {
                        if let Some(shared) = weak.upgrade() {
                            shared.set_portal_id(fresh.server_id.clone());
                        }
                        debug!(
                            "portal",
                            "heartbeat · {players}/{capacity} players · {} signed in",
                            accounts.len()
                        );
                        lease = fresh;
                        renewed = Instant::now();
                        next = renewed + lease.heartbeat;
                    }
                    Err(PortalError::InUse) => {
                        error!("portal", "another server is running on this license key; stopping");
                        crate::console::restore_terminal();
                        std::process::exit(3);
                    }
                    Err(error) => {
                        warn!("portal", "heartbeat failed: {error}");
                        if renewed.elapsed() > lease.lease {
                            warn!("portal", "the lease has expired; this server is not listed until the portal answers");
                        }
                        next = Instant::now() + Duration::from_secs(10).min(lease.heartbeat);
                    }
                }
            }
        })?;
        Ok(())
    }
}
