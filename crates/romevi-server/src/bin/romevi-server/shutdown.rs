// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Closing the server: on the console's quit, a restart, or what [`crate::closing`] hears.
use romevi_server::{error, info, update, warn};
use std::{
    env,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use crate::mind;
use crate::serve::Outside;
use crate::updates::{RESTART_CODE, Updates};

/// How long the resources have to stop when the server closes.
const STOP_RESOURCES_WITHIN: Duration = Duration::from_secs(3);
/// How long the portal, the server list and the router have to hear of it, from the beginning of
/// the stop: less than the five seconds Windows gives a closing window.
const TELL_OUTSIDE_WITHIN: Duration = Duration::from_secs(4);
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
    /// caller waits for the first to end the process. What Windows may cut short comes last.
    fn stop(&self, why: &str) {
        use std::sync::atomic::Ordering;
        if self.started.swap(true, Ordering::AcqRel) {
            // Someone else is closing it; wait for them to exit.
            loop {
                thread::sleep(Duration::from_secs(1));
            }
        }
        info!("server", "stopping ({why})");
        let told_by = Instant::now() + TELL_OUTSIDE_WITHIN;
        let told = self.tell_outside();
        if !self.resources.stop_resources(STOP_RESOURCES_WITHIN) {
            warn!("resource", "not every resource stopped in time");
        }
        self.connections.close();
        self.resources.finish_saves();
        self.connections.wait();
        if !all_told(&told, told_by) {
            warn!(
                "reach",
                "the portal, the server list or the router did not answer in time"
            );
        }
        info!("server", "stopped");
        romevi_server::console::restore_terminal();
    }

    /// Frees the license and tells the server list and the router, each on a thread of its own, so
    /// none waits for another or for the resources. The answer ends once all are told.
    fn tell_outside(&self) -> mpsc::Receiver<()> {
        let (telling, told) = mpsc::channel();
        let tell = |what: Box<dyn FnOnce() + Send>| {
            let telling = telling.clone();
            thread::spawn(move || {
                what();
                drop(telling);
            });
        };
        if let Some(license) = self.outside.license.clone() {
            tell(Box::new(move || license.release()));
        }
        if let Some(reports) = self.outside.reports.clone() {
            tell(Box::new(move || reports.close()));
        }
        if let Some(router) = self.outside.router.clone() {
            tell(Box::new(move || router.close()));
        }
        told
    }
}

/// Waits until everyone behind `told` is done; false when that is not so at `until`.
fn all_told(told: &mpsc::Receiver<()>, until: Instant) -> bool {
    let left = until.saturating_duration_since(Instant::now());
    // Nothing is ever sent: it ends when the last one lets go.
    told.recv_timeout(left) != Err(mpsc::RecvTimeoutError::Timeout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_who_does_not_answer_holds_nobody_up() {
        let (telling, told) = mpsc::channel();
        let slow = telling.clone();
        drop(telling);
        assert!(!all_told(&told, Instant::now()));
        drop(slow);
        assert!(all_told(&told, Instant::now()));
    }
}
