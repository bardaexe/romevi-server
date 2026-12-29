// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Closing the server: on the console's quit, Ctrl+C, the window closing, or a restart.
use romevi_server::{error, info, update, warn};
use std::{env, sync::Arc};

use crate::mind;
use crate::serve::Outside;
use crate::updates::{RESTART_CODE, Updates};

/// How long the resources have to stop when the server closes.
const STOP_RESOURCES_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);
/// The exit code when the program could not be started again after `restart_server`: a failure, so a
/// service manager set to restart on failure starts the server.
const START_AGAIN_FAILED: i32 = 1;

/// Closing the server: once, whoever asks first (the console, Ctrl+C, the window closing,
/// the portal's panel, `restart_server`).
pub(crate) struct Shutdown {
    pub(crate) resources: romevi_server::console::Handle,
    /// Closes every player's connection with "the server is stopping", so games reconnect at
    /// once when it comes back.
    pub(crate) connections: romevi_server::Closer,
    pub(crate) outside: Outside,
    /// None on a development server, which never updates itself.
    pub(crate) updates: Option<Arc<Updates>>,
    pub(crate) started: std::sync::atomic::AtomicBool,
}

impl Shutdown {
    pub(crate) fn close(&self, why: &str, code: i32) -> ! {
        self.stop(why);
        if let Some(updates) = &self.updates {
            updates.closed(code);
        }
        std::process::exit(code);
    }

    /// Closes the server in the ordinary way, with the `code` that tells the process that minds it
    /// what comes next.
    pub(crate) fn close_for_keeper(&self, why: &str, code: i32) -> ! {
        self.stop(why);
        if let Some(updates) = &self.updates {
            updates.closed(0);
        }
        romevi_server::log::flush();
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

    /// `restart_server`: closes the server, then this program runs again with this run's arguments, in
    /// its folder. There is one way back up: the process that minds the server starts it, as after a
    /// restart from the panel; without one this process runs the program itself, as after an update.
    /// A build staged meanwhile is taken up by that start.
    pub(crate) fn start_again(&self, why: &str) {
        if mind::is_minded() {
            self.close_for_keeper(why, RESTART_CODE);
        }
        self.stop(why);
        let program = match &self.updates {
            Some(updates) => {
                updates.closed(0);
                Ok(updates.path().to_path_buf())
            }
            None => env::current_exe(),
        };
        let error = match program {
            Ok(program) => update::run_again(&program, &update::folder(&program)),
            Err(error) => error.into(),
        };
        error!("server", "{error:#}");
        romevi_server::log::flush();
        std::process::exit(START_AGAIN_FAILED);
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
        let reports = self.outside.reports.clone();
        let told = std::thread::spawn(move || reports.map(|reports| reports.close()));
        let license = self.outside.license.clone();
        let released = std::thread::spawn(move || {
            if let Some(license) = license {
                license.release();
            }
        });
        let router = self.outside.router.clone();
        let unforwarded = std::thread::spawn(move || router.map(|router| router.close()));
        if !self.resources.stop_resources(STOP_RESOURCES_WITHIN) {
            warn!("resource", "not every resource stopped in time");
        }
        let _ = told.join();
        let _ = released.join();
        let _ = unforwarded.join();
        self.connections.close();
        self.resources.finish_saves();
        info!("server", "stopped");
        romevi_server::console::restore_terminal();
    }
}
