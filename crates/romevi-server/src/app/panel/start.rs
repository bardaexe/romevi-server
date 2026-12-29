// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How the panel starts with the server.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::{
    Pace, Panel, figures,
    parts::{Console, Parts},
    power::Power,
};
use crate::Server;
use crate::app::panel::Close;
use crate::config::Registry;
use crate::panel::desk::Desk;
use crate::panel::link::Link;
use crate::panel::settings::Restarts;
use crate::portal::Portal;

/// What the panel needs of the program that runs the server.
pub struct PanelOptions {
    pub portal: Arc<Portal>,
    /// The file the configuration begins at.
    pub config: PathBuf,
    pub registry: &'static Registry,
    pub restarts: Restarts,
    /// A keeper runs beside the server: it can be started again.
    pub kept: bool,
    /// Runs the console lines the portal sends.
    pub console: Box<dyn Console>,
    /// Closes the server and ends the process.
    pub close: Close,
}

impl Server {
    /// The planned restarts from now on.
    pub fn plan_restarts(&self, options: &PanelOptions) -> anyhow::Result<()> {
        self.power(options).map(drop)
    }

    /// Takes the portal's orders from now on, sends it the hourly figures as the owner allows, and
    /// keeps the planned restarts.
    pub fn take_orders(&self, options: PanelOptions) -> anyhow::Result<()> {
        let power = self.power(&options)?;
        let [syncs, nanos, ..] = self.shared.load.read();
        let panel = Panel {
            hub: Arc::downgrade(&self.shared),
            desk: Desk::of(&options.config, options.registry)?,
            parts: Parts::of(&self.shared, options.console),
            power,
            pace: Mutex::new(Pace {
                at: Instant::now(),
                syncs,
                nanos,
                average_ms: None,
            }),
        };
        let link = Link {
            portal: options.portal,
            config: options.config,
            registry: options.registry,
        };
        figures::keep(&self.shared, link.clone())?;
        link.keep(Arc::new(panel))?;
        Ok(())
    }

    fn power(&self, options: &PanelOptions) -> anyhow::Result<Arc<Power>> {
        let power = Power::new(
            Arc::downgrade(&self.shared),
            options.restarts.clone(),
            options.kept,
            Arc::clone(&options.close),
        );
        Power::watch(&power)?;
        Ok(power)
    }
}
