// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Starting the resource service: the server's calls that build the host on its own thread and
//! feed it console lines.

use super::queue::{NotTaken, queue};
use super::service::{Heard, ON_THE_RESOURCES_THREAD, Request, Service};
use super::thread::run;
use super::{Assets, host};
use crate::Server;
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    thread,
};

/// What the console says when no more lines can wait for the resources.
const BUSY: &str = "the resources are busy; try again in a moment";

impl Server {
    /// Starts the resources of `starts` from `root`, with their database at `database`.
    pub fn set_resource_list(
        &self,
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
    ) -> anyhow::Result<()> {
        self.set_resources_with_assets(root, database, starts, Assets::new())
    }

    /// Starts the resource service, once: its thread builds the host (the start list's
    /// resources started) and runs it until the server is dropped.
    pub fn set_resources_with_assets(
        &self,
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
        assets: Assets,
    ) -> anyhow::Result<()> {
        const TAKEN: &str = "resource host already configured";
        if self.shared.resources.get().is_some() {
            anyhow::bail!(TAKEN);
        }
        let (send, requests) = queue();
        let (report, outcome) = mpsc::sync_channel::<anyhow::Result<()>>(1);
        let world = Arc::downgrade(&self.shared);
        let heard = Arc::new(Heard::default());
        let published = Arc::clone(&heard);
        thread::Builder::new()
            .name("romevi-resources".into())
            .spawn(move || {
                ON_THE_RESOURCES_THREAD.set(true);
                match host::Host::with_assets(root, database, starts, assets, Some(world.clone())) {
                    // Run only while someone is there to hear that it started.
                    Ok(host) => {
                        // Before the first join: what the started resources listen to.
                        published.publish(&host.runtime);
                        if report.send(Ok(())).is_ok() {
                            run(&world, host, (&requests, &published));
                        }
                    }
                    Err(error) => {
                        if report.send(Err(error)).is_err() {
                            error!("resource", "the resource host stopped during startup");
                        }
                    }
                }
            })?;
        match outcome.recv() {
            Err(_) => anyhow::bail!("resource worker stopped during startup"),
            Ok(Err(error)) => return Err(error),
            Ok(Ok(())) => {}
        }
        if let Some(database) = self.shared.data.database.get() {
            let wake = send.clone();
            database.when_answered(move || {
                let _ = wake.put(Request::Answered);
            });
        }
        self.shared
            .resources
            .set(Service {
                requests: send,
                heard,
            })
            .map_err(|_| anyhow::anyhow!(TAKEN))
    }

    /// Reads console commands from `input`, one a line, for the resources. Nothing happens
    /// when no resource service runs.
    pub fn resource_console_from(
        &self,
        input: impl std::io::BufRead + Send + 'static,
    ) -> std::io::Result<()> {
        let Some(service) = self.shared.resources.get() else {
            return Ok(());
        };
        let send = service.requests.clone();
        thread::Builder::new()
            .name("romevi-console".into())
            .spawn(move || {
                for line in input.lines() {
                    match line {
                        Ok(line) => match send.put(Request::Console(line)) {
                            Ok(()) => {}
                            Err(NotTaken::Full(_)) => {
                                error!("command", "{BUSY}");
                            }
                            Err(NotTaken::Gone(_)) => return,
                        },
                        Err(error) => {
                            error!("server", "reading console input failed: {error}");
                            return;
                        }
                    }
                }
            })?;
        Ok(())
    }
}
