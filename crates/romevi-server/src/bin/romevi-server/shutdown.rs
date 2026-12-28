// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Closing the server: on the console's quit, Ctrl+C, the window closing, or a restart.
use romevi_server::{RouterPort, info, portal, warn};
use std::sync::Arc;

use crate::updates::Updates;

/// How long the resources have to stop when the server closes.
const STOP_RESOURCES_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);

/// Closing the server: once, whoever asks first (the console, Ctrl+C, the window closing).
pub(crate) struct Shutdown {
    pub(crate) resources: romevi_server::console::Handle,
    /// Closes every player's connection with "the server is stopping", so games reconnect at
    /// once when it comes back.
    pub(crate) connections: romevi_server::Closer,
    /// None on a development server.
    pub(crate) license: Option<Arc<portal::Portal>>,
    /// None on a development server, which never updates itself.
    pub(crate) updates: Option<Updates>,
    /// The port the router forwards (`upnp = true`), taken back on the way out.
    pub(crate) router: Option<RouterPort>,
    pub(crate) started: std::sync::atomic::AtomicBool,
}

impl Shutdown {
    pub(crate) fn close(&self, why: &str, code: i32) -> ! {
        self.stop(why);
        std::process::exit(code);
    }

    /// Closes the server, then runs the build staged in its place (the same program when that
    /// fails to be put in place); exits when the program cannot be started.
    pub(crate) fn restart(&self, build: u64) {
        self.stop(&format!("restarting into build {build}"));
        if let Some(updates) = &self.updates {
            updates.restart();
        }
        std::process::exit(1);
    }

    /// Stops the resources, releases the license, closes every connection and saves, once: a second
    /// caller waits for the first to end the process.
    fn stop(&self, why: &str) {
        use std::sync::atomic::Ordering;
        if self.started.swap(true, Ordering::AcqRel) {
            // Someone else is closing it; wait for them to exit.
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        }
        info!("server", "stopping ({why})");
        // Windows gives a closing console window about five seconds: free the license first,
        // while the resources stop.
        let license = self.license.clone();
        let released = std::thread::spawn(move || {
            if let Some(license) = license {
                license.release();
            }
        });
        let router = self.router.clone();
        let unforwarded = std::thread::spawn(move || router.map(|router| router.close()));
        if !self.resources.stop_resources(STOP_RESOURCES_WITHIN) {
            warn!("resource", "not every resource stopped in time");
        }
        let _ = released.join();
        let _ = unforwarded.join();
        self.connections.close();
        self.resources.finish_saves();
        info!("server", "stopped");
        romevi_server::console::restore_terminal();
    }
}
