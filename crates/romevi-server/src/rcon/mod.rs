// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! RCON: the server's console for tools on this machine or, when the owner opens it, elsewhere.
//!
//! A tool connects over TCP with TLS 1.3 and speaks JSON, one object a line ([`messages`]). Both
//! sides prove that they know the owner's password without sending it
//! (`identity::rcon_password`); the certificate is a new one at each start and needs no trust of
//! its own, because the proofs are over it. Then the tool runs the console's commands and is
//! given what they say, lists and restarts resources and follows the log ([`session`]), all
//! through `console::operate`.
//!
//! It is off until secrets.toml has a password under `[rcon]`, and listens on this PC only until
//! `listen` under `[rcon]` says otherwise ([`listen`]).
mod listen;
mod messages;
mod session;
#[cfg(test)]
mod tests;
mod tls;

use crate::{
    app::operators::{DEFAULT_LISTEN, LISTEN},
    identity::rcon_password,
};
use anyhow::{Context, bail};
use romevi_session::console::Typed;
use std::{
    net::{SocketAddr, TcpListener},
    path::Path,
    sync::Arc,
};

/// What the configuration says of RCON.
#[derive(Debug, Default)]
pub struct RconSettings {
    /// Where tools connect; none: nowhere, and the password is for players in the game alone.
    listen: Option<SocketAddr>,
    password: Option<Typed>,
}

impl RconSettings {
    /// Read from the variables and the password the reader kept; an address that is none stops
    /// the start.
    pub fn read(variables: &[(String, String)], password: Option<Typed>) -> anyhow::Result<Self> {
        let named = variables.iter().rev().find(|(name, _)| name == LISTEN);
        let listen = match named.map_or(DEFAULT_LISTEN, |(_, value)| value.trim()) {
            "" => None,
            address => Some(address.parse().with_context(|| {
                format!("listen under [rcon] is an address and a port, such as \"{DEFAULT_LISTEN}\", or \"\" for none")
            })?),
        };
        Ok(Self { listen, password })
    }

    /// Whether the password may be one; none is fine too.
    pub fn check(&self) -> anyhow::Result<()> {
        let Some(password) = &self.password else {
            return Ok(());
        };
        if let Err(why) = rcon_password::check(password.expose()) {
            bail!("password under [rcon] in secrets.toml is not taken: {why}");
        }
        Ok(())
    }
}

impl crate::Server {
    /// Lets who knows the password of `settings` use the console from elsewhere, and keeps a file
    /// of it at `audit`. Without a password nothing opens. What is wrong is said in the log; the
    /// server runs all the same.
    pub fn start_rcon(&self, settings: &RconSettings, audit: &Path) {
        let Some(password) = &settings.password else {
            return;
        };
        if let Err(error) = settings.check() {
            error!("rcon", "{error}; nobody can sign in");
            return;
        }
        self.keep_console_audit(audit);
        if let Err(why) = self.set_rcon_password(password.expose()) {
            error!("rcon", "{why}");
            return;
        }
        let Some(address) = settings.listen else {
            info!("rcon", "no address: only players in the game sign in");
            return;
        };
        if let Err(error) = self.open_rcon(address) {
            error!("rcon", "listening on TCP {address}: {error:#}");
        }
    }

    /// Opens the RCON port at `address`; where it listens.
    fn open_rcon(&self, address: SocketAddr) -> anyhow::Result<SocketAddr> {
        let shared = &self.shared;
        let password = shared.operators.password.get().context("no password")?;
        let local = address.ip().to_canonical().is_loopback();
        let development = shared
            .development
            .load(std::sync::atomic::Ordering::Acquire);
        if development && !local {
            bail!("a development server is for this PC only");
        }
        let socket = TcpListener::bind(address)?;
        let bound = socket.local_addr()?;
        let door = listen::Door::new(shared, Arc::clone(password))?;
        std::thread::Builder::new()
            .name("romevi-rcon".into())
            .spawn(move || door.serve(&socket))?;
        let from = if local {
            "this PC only"
        } else {
            "other machines too"
        };
        info!("rcon", "on TCP {bound}, for {from}");
        Ok(bound)
    }
}
