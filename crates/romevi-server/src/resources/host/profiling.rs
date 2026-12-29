// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resources' figures and recordings, on the resources' thread: read, started, ended.

use super::Host;
use crate::app::Hub;
use crate::config::private;
use crate::resources::profiling::{self, ProfileStatus, Wish};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

impl Host {
    /// A turn ended: it is counted, and a recording whose time is over ends.
    pub(in crate::resources) fn turn_ended(&mut self, server: &Hub, now: Instant) {
        self.measure(server, now);
        self.profile_maintain(server, now);
    }

    /// Counts the turn, and publishes the figures when they are due.
    fn measure(&mut self, server: &Hub, now: Instant) {
        self.runtime.end_turn();
        self.meter.turned();
        if self.meter.due(now)
            && let Some(figures) = self.meter.look(now, self.runtime.figures())
        {
            self.meter.last = Arc::new(figures);
            server.profiling.set_figures(Arc::clone(&self.meter.last));
        }
    }

    /// Carries out what the console or the panel asked of the recordings.
    pub(in crate::resources) fn profile_wish(
        &mut self,
        server: &Hub,
        wish: Wish,
        now: Instant,
    ) -> Result<ProfileStatus, String> {
        match wish {
            Wish::Start { resource, seconds } => {
                if self.profiling_until.is_some() {
                    return Err("a recording is under way; stop it first".to_owned());
                }
                if !self.runtime.record_start(resource.as_deref()) {
                    return Err(match resource {
                        Some(name) => format!("{name} is not running"),
                        None => "no resource is running".to_owned(),
                    });
                }
                self.profiling_until = Some(now + Duration::from_secs(seconds.into()));
                let started = Wish::Start { resource, seconds };
                Ok(server
                    .profiling
                    .change(|status| *status = started.expected(ProfileStatus::default())))
            }
            Wish::Stop if self.profiling_until.is_none() => {
                Err("no recording is under way".to_owned())
            }
            Wish::Stop => Ok(self.profile_end(server)),
        }
    }

    /// Ends the recording whose time is over.
    fn profile_maintain(&mut self, server: &Hub, now: Instant) {
        if self.profiling_until.is_some_and(|until| now >= until) {
            self.profile_end(server);
        }
    }

    /// The recording ends: its summary is there at once, its file as soon as it is written.
    fn profile_end(&mut self, server: &Hub) -> ProfileStatus {
        self.profiling_until = None;
        let recordings = self.runtime.record_stop();
        if recordings.is_empty() {
            return server.profiling.change(|status| {
                status.running = false;
                status.error = Some("the resource stopped before the recording ended".to_owned());
            });
        }
        if recordings.iter().any(|recording| recording.cut()) {
            info!(
                "resource",
                "the recording reached its size: some calls are counted at their caller"
            );
        }
        let summary = profiling::summary(&recordings);
        let status = server.profiling.change(|status| {
            status.running = false;
            status.summary = summary;
        });
        let folder = profiling::folder(server.config_directory.get());
        let shared = self.world.clone();
        let writing = std::thread::Builder::new()
            .name("romevi-profile".into())
            .spawn(move || {
                // The scripts' names and paths are in it: the server's user alone enters the folder.
                let written = private::folder(&folder).and_then(|()| {
                    romevi_script::recording::write(&folder, &profiling::stamp(), &recordings)
                });
                match &written {
                    Ok(name) => info!(
                        "resource",
                        "the recording is in {} (open it with speedscope.app)",
                        folder.join(name).display()
                    ),
                    Err(error) => error!("resource", "the recording was not written: {error}"),
                }
                if let Some(server) = shared.and_then(|shared| shared.upgrade()) {
                    server.profiling.change(|status| {
                        // Another recording may have started meanwhile: the status is that one's.
                        if status.running {
                            return;
                        }
                        match written {
                            Ok(name) => status.file = Some(name),
                            Err(error) => status.error = Some(error.to_string()),
                        }
                    });
                }
            });
        match writing {
            Ok(_) => status,
            Err(error) => server
                .profiling
                .change(|status| status.error = Some(error.to_string())),
        }
    }
}

#[cfg(test)]
#[path = "profiling_tests.rs"]
mod tests;
