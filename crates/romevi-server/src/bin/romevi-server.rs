// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::{env, net::SocketAddr, path::PathBuf, sync::Arc};
use anyhow::{Context, Result}; // B-d stub
use romevi_server::{Server, ServerOptions, error, info, portal, warn};
use romevi_session::{DEFAULT_ADDRESS, MODE};
fn main() -> Result<()> { todo!("B-d §4.3 main") }

/// Closing the server: once, whoever asks first (the console, Ctrl+C, the window closing).
struct Shutdown {
    resources: romevi_server::console::Handle,
    /// Closes every player's connection with "the server is stopping", so games reconnect at
    /// once when it comes back.
    connections: romevi_server::Closer,
    license: Arc<portal::Portal>,
    started: std::sync::atomic::AtomicBool,
}

impl Shutdown {
    fn close(&self, why: &str, code: i32) -> ! {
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
        let license = Arc::clone(&self.license);
        let released = std::thread::spawn(move || license.release());
        if !self
            .resources
            .stop_resources(std::time::Duration::from_secs(3))
        {
            warn!("resource", "not every resource stopped in time");
        }
        let _ = released.join();
        self.connections.close();
        info!("server", "stopped");
        romevi_server::console::restore_terminal();
        std::process::exit(code);
    }
} // B-d stub
/// server.cfg in the current folder, else next to the program (opened by double-click).
fn find_config() -> Option<PathBuf> {
    let here = env::current_dir()
        .ok()
        .map(|folder| folder.join("server.cfg"));
    let beside = env::current_exe()
        .ok()
        .and_then(|program| program.parent().map(|folder| folder.join("server.cfg")));
    [here, beside]
        .into_iter()
        .flatten()
        .find(|path| path.is_file())
}

/// The server's identity: its key, kept in the profile store, and a certificate made from it.
fn server_identity(store: &romevi_server::accounts::Store) -> Result<romevi_quic::Identity> {
    let seed = store.transport_secret().context("reading the server key")?;
    romevi_quic::Identity::from_seed(&seed).context("making the server's certificate")
}
