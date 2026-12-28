// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The updater's worker a running server keeps (`crate::update` holds the steps themselves).
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use crate::Server;
use crate::update::{Step, Updater};

/// How often the updater's worker takes a step: a check is due only every few hours, but a
/// staged build waits at most this long for the server to empty.
const UPDATE_STEP_EVERY: Duration = Duration::from_secs(60);

/// Restarts the server into the staged build of this number; never returns.
pub type Restart = Arc<dyn Fn(u64) + Send + Sync>;

impl Server {
    /// Runs `updater` on a thread of its own until this server is dropped: its first step (the
    /// check at start) at once, then one a minute. When a step says to restart, `restart` is
    /// called.
    pub fn keep_updated(&self, mut updater: Updater, restart: Restart) -> std::io::Result<()> {
        let weak = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("romevi-update".into())
            .spawn(move || {
                loop {
                    let Some(shared) = weak.upgrade() else { break };
                    let present = Some(shared.present());
                    drop(shared);
                    if let Step::Restart(build) = updater.tick(Instant::now(), present) {
                        info!(
                            "update",
                            "nobody plays or joins: restarting into build {build}"
                        );
                        restart(build);
                        break;
                    }
                    thread::sleep(UPDATE_STEP_EVERY);
                }
            })?;
        Ok(())
    }
}
