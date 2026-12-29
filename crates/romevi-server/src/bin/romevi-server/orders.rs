// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server does on orders from outside its console: the portal's panel, when the owner lets
//! it, and the restarts planned in server.toml.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use romevi_server::config::Settings;
use romevi_server::panel::settings::{Control, Restarts};
use romevi_server::{After, PanelOptions, Server, info, portal};

use crate::mind;
use crate::shutdown::Shutdown;
use crate::updates::RESTART_CODE;

/// What starts the portal's panel and the planned restarts.
pub(crate) struct Orders {
    portal: Arc<portal::Portal>,
    config: PathBuf,
    restarts: Restarts,
    /// The owner lets the portal control this server.
    from_the_portal: bool,
}

impl Orders {
    /// What `settings` say of both, checked. `config` is where the settings begin.
    pub(crate) fn read(
        settings: &Settings,
        config: &Path,
        portal: Arc<portal::Portal>,
    ) -> Result<Self> {
        Ok(Self {
            portal,
            config: config.to_path_buf(),
            restarts: Restarts::read(&settings.convars)?,
            from_the_portal: Control::read(&settings.convars)?.enabled,
        })
    }

    /// Begins both on `server`, which `shutdown` closes.
    pub(crate) fn begin(self, server: &Server, shutdown: &Arc<Shutdown>) -> Result<()> {
        let shutdown = Arc::clone(shutdown);
        let options = PanelOptions {
            portal: self.portal,
            config: self.config,
            registry: &romevi_server::console::REGISTRY,
            restarts: self.restarts,
            kept: mind::is_minded(),
            console: Box::new(server.operate()),
            close: Arc::new(move |after, why: &str| match after {
                After::Again => shutdown.close_for_keeper(why, RESTART_CODE),
                After::Down => shutdown.close_for_keeper(why, mind::STAY_DOWN_CODE),
            }),
        };
        match self.from_the_portal {
            true => server.take_orders(options),
            false => {
                info!(
                    "portal",
                    "control from the portal is off (portal_control.enabled)"
                );
                server.plan_restarts(&options)
            }
        }
    }
}
