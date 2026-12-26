// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portal's workers a running server keeps: the license lease's renewal and the profile
//! calls (`crate::portal` holds the calls themselves).
use std::{
    sync::{Arc, Weak},
    thread,
    time::{Duration, Instant},
};

use crate::Server;
use crate::app::Hub;
use crate::portal::{Lease, Portal, PortalError, Reached, Report};

/// How often the lease's worker wakes to see whether a heartbeat is due or the server is gone.
const LEASE_WAKE_EVERY: Duration = Duration::from_millis(250);
/// After a failed heartbeat, the next is tried this soon (or at the heartbeat, if sooner).
const HEARTBEAT_RETRY: Duration = Duration::from_secs(10);
/// The exit code when another server runs on this license key.
const EXIT_KEY_IN_USE: i32 = 3;
/// The exit code when the portal does not keep a relayed server's address out of its records.
const EXIT_RELAYS_UNSUPPORTED: i32 = 4;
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
            let mut relay_changes = 0;
            loop {
                thread::sleep(LEASE_WAKE_EVERY);
                let Some(shared) = weak.upgrade() else { break };
                // A new relay in front is told at once, so the list follows it.
                let changes = shared.owner_relays.changes();
                if Instant::now() < next && changes == relay_changes {
                    continue;
                }
                relay_changes = changes;
                let (players, capacity) = match shared.public_info() {
                    Ok(info) => (info.players, info.capacity),
                    Err(_) => (0, report.max_players),
                };
                let accounts = shared.playing_accounts();
                let reached = shared.reached();
                drop(shared);
                let beat = Beat { players, capacity, accounts: &accounts, reached: &reached };
                match heartbeat(&portal, &report, beat) {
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
                    Err(error @ (PortalError::InUse | PortalError::RelaysUnsupported)) => {
                        stop_for(&weak, &portal, &error)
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

/// What one heartbeat reports.
struct Beat<'a> {
    players: usize,
    capacity: usize,
    accounts: &'a [String],
    reached: &'a Reached,
}

/// One heartbeat; a lost lease is reopened (and must still honour the relays).
fn heartbeat(portal: &Portal, report: &Report, beat: Beat<'_>) -> Result<Lease, PortalError> {
    match portal.heartbeat(beat.players, beat.capacity, beat.accounts, beat.reached) {
        Err(PortalError::LeaseLost) => {
            warn!("portal", "the license lease was lost; reopening it");
            portal
                .start(report, beat.players)
                .and_then(|fresh| crate::portal::honours_relays(report, &fresh).map(|()| fresh))
        }
        other => other,
    }
}

/// Stops the server for a portal answer it cannot run on: the key in use elsewhere, or a
/// portal that would list the home address of a relayed server.
fn stop_for(server: &Weak<Hub>, portal: &Portal, error: &PortalError) -> ! {
    let save = || {
        if let Some(shared) = server.upgrade() {
            shared.finish_saves();
        }
    };
    if matches!(error, PortalError::InUse) {
        error!(
            "portal",
            "another server is running on this license key; stopping"
        );
        save();
        crate::log::restore_terminal();
        std::process::exit(EXIT_KEY_IN_USE);
    }
    error!("portal", "{error}; stopping");
    portal.release();
    save();
    crate::log::restore_terminal();
    std::process::exit(EXIT_RELAYS_UNSUPPORTED);
}

impl Server {
    /// Scripts' `player:GetProfile` calls go to `portal` from now on (this module), on a worker
    /// of their own until this server is dropped; and so do the questions who signs in.
    pub(crate) fn ask_profiles_of(&self, portal: Arc<Portal>) -> std::io::Result<()> {
        self.shared.profiles.go_online();
        if let Some(accounts) = self.shared.accounts.get() {
            accounts
                .asker
                .ask_of(Arc::clone(&portal) as Arc<dyn crate::identity::auth::asking::Source>);
        }
        let weak = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("romevi-profiles".into())
            .spawn(move || {
                loop {
                    thread::sleep(PROFILES_STEP_EVERY);
                    let Some(shared) = weak.upgrade() else { break };
                    shared.profiles.step(&*portal);
                }
            })?;
        Ok(())
    }
}
