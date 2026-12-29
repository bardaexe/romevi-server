// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server console: commands typed into the server's window. In a terminal it is an editor
//! with completion (Tab), hints and history (see `editor`); without one (a service, a pipe) it
//! reads plain lines. The log prints above it.
//!
//! The server's own commands are below (`builtins`); resources add theirs with
//! `Command.Register`, whose options (help, params, flags) tell completion and `help` their
//! arguments.
use crate::app::Hub;
use std::{
    io::{BufRead, IsTerminal},
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
};

mod commands;
mod complete;
mod editor;
mod exec;
mod from_panel;
#[cfg(test)]
mod help_pins;
mod history;
pub mod operate;
mod paint;
#[cfg(test)]
mod tests;

pub use crate::app::catalog::{Catalog, ResourceState, State};
pub(crate) use commands::OPEN_TO_ADMINS;
pub use commands::REGISTRY;
#[cfg(test)]
use commands::builtins;
pub(crate) use commands::guarded::guard;
pub(crate) use commands::{Builtin, builtin};
pub(crate) use exec::{command_names, execute, spec_of, unveiled};

/// Closes the server (the `quit` command, Ctrl+C twice, Ctrl+D): given why.
pub type Quit = Arc<dyn Fn(&str) + Send + Sync>;

pub(crate) enum Flow {
    Continue,
    Quit,
}

impl crate::Server {
    /// Starts the console on its own thread. `history`: where the editor keeps typed lines.
    pub fn console(&self, history: Option<PathBuf>, quit: Quit) -> std::io::Result<()> {
        let shared = Arc::downgrade(&self.shared);
        // For who runs `quit` from elsewhere (`operate`).
        let _ = self.shared.operators.quit.set(Arc::clone(&quit));
        std::thread::Builder::new()
            .name("romevi-console".into())
            .spawn(move || {
                if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
                    editor::run(shared, history, quit);
                } else {
                    plain(shared, quit);
                }
            })?;
        Ok(())
    }

    /// The most slots the portal's lease allows; `sv_maxclients` stays within it.
    pub fn set_slot_limit(&self, limit: usize) {
        self.shared.slot_limit.store(limit, Ordering::Release);
    }

    /// The folder server.toml is in: the console's `exec` reads files there.
    pub fn set_config_directory(&self, directory: PathBuf) {
        let _ = self.shared.config_directory.set(directory);
    }

    /// The names of the variables whose values the console never shows (those of secrets.toml).
    pub fn hide_variables(&self, names: &[String]) {
        for name in names {
            self.shared.hide_variable(name);
        }
    }

    /// Variables from server.toml, for resources' Server.GetSetting.
    pub fn set_convars(&self, variables: impl IntoIterator<Item = (String, String)>) {
        if let Ok(mut store) = self.shared.convars.write() {
            store.extend(variables);
        }
    }

    /// The occluder boxes of server.toml: one that is refused is logged.
    pub fn set_occluders(&self, lines: &[crate::config::occluder::OccluderLine]) {
        self.shared.set_occluders(lines);
    }

    /// Something that can stop the resources later, from any thread.
    pub fn handle(&self) -> Handle {
        Handle(Arc::downgrade(&self.shared))
    }
}

/// Stops the resources and saves when the server closes.
#[derive(Clone)]
pub struct Handle(std::sync::Weak<Hub>);

impl Handle {
    /// Stops every resource (each runs its `onResourceStop`), waiting at most `timeout`.
    pub fn stop_resources(&self, timeout: std::time::Duration) -> bool {
        let Some(shared) = self.0.upgrade() else {
            return true;
        };
        shared
            .resources
            .get()
            .is_none_or(|service| service.shutdown(timeout))
    }

    /// Returns once everything the server keeps is on the disk. The last step: what changes
    /// after it is not saved.
    pub fn finish_saves(&self) {
        if let Some(shared) = self.0.upgrade() {
            shared.finish_saves();
        }
    }
}

/// No terminal (a service, a pipe): one command per line until the input ends. The end of the
/// input does not close the server; `quit` does.
fn plain(shared: std::sync::Weak<Hub>, quit: Quit) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Some(server) = shared.upgrade() else {
            break;
        };
        if let Flow::Quit = execute(&server, &line) {
            drop(server);
            quit("quit");
            return;
        }
    }
}

pub use crate::log::restore_terminal;
