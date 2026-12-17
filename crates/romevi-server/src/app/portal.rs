// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portal's workers a running server keeps: the license lease's renewal and the profile
//! calls (`crate::portal` holds the calls themselves).
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use crate::Server;
use crate::portal::{Lease, Portal, PortalError, Report};

/// How often the lease's worker wakes to see whether a heartbeat is due or the server is gone.
const LEASE_WAKE_EVERY: Duration = Duration::from_millis(250);
/// After a failed heartbeat, the next is tried this soon (or at the heartbeat, if sooner).
const HEARTBEAT_RETRY: Duration = Duration::from_secs(10);
/// The exit code when another server runs on this license key.
const EXIT_KEY_IN_USE: i32 = 3;
/// How often the profiles' worker takes a step.
const PROFILES_STEP_EVERY: Duration = Duration::from_millis(200);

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
                thread::sleep(LEASE_WAKE_EVERY);
                let Some(shared) = weak.upgrade() else { break };
                if Instant::now() < next {
                    continue;
                }
                let (players, capacity) = match shared.public_info() {
                    Ok(info) => (info.players, info.capacity),
                    Err(_) => (0, report.max_players),
                };
                let accounts = shared.playing_accounts();
                let reached = shared.reach.reached();
                drop(shared);
                let result = match portal.heartbeat(players, capacity, &accounts, &reached) {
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
                        crate::log::restore_terminal();
                        std::process::exit(EXIT_KEY_IN_USE);
                    }
                    Err(error) => {
                        warn!("portal", "heartbeat failed: {error}");
                        if renewed.elapsed() > lease.lease {
                            warn!("portal", "the lease has expired; this server is not listed until the portal answers");
                        }
                        next = Instant::now() + HEARTBEAT_RETRY.min(lease.heartbeat);
                    }
                }
            }
        })?;
        Ok(())
    }
}

impl Server {
    /// Scripts' `GetPlayerProfile` calls go to `portal` from now on (this module), on a worker
    /// of their own until this server is dropped.
    pub(crate) fn ask_profiles_of(&self, portal: Arc<Portal>) -> std::io::Result<()> {
        self.shared.profiles.go_online();
        let weak = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("romevi-profiles".into())
            .spawn(move || {
                loop {
                    thread::sleep(PROFILES_STEP_EVERY);
                    let Some(shared) = weak.upgrade() else { break };
                    shared.profiles.step(&*portal, Instant::now());
                }
            })?;
        Ok(())
    }
}
