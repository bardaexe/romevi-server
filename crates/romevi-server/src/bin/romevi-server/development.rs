// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `serve` with `set development_mode on`: a server for testing on this PC. It runs without a
//! license key and without the portal's lease (so it is not listed), listens on this PC only,
//! and lets in players without an account (the `bot` command's headless players) beside the
//! players who join from the launcher.
use anyhow::{Context, Result, bail};
use romevi_server::config::Settings;
use romevi_server::{RelaySettings, Server, ServerOptions, info, warn};
use std::path::Path;

use crate::serve::{DEFAULT_NAME, configure, profiles_and_identity, run_until_stopped};

/// Runs the development server `settings` describe until it is stopped; never returns once it
/// is up.
pub(crate) fn serve_development(mut settings: Settings) -> Result<()> {
    let listen = checked_listen(&settings)?;
    let relays = RelaySettings::read(&settings.convars, settings.relay_secret.take())?;
    relays.check(true, listen)?;
    let db = settings
        .accounts
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let (profiles, identity) = profiles_and_identity(&settings, &db)?;
    let hostname = settings
        .hostname
        .clone()
        .unwrap_or_else(|| DEFAULT_NAME.to_owned());
    let capacity = settings.capacity.unwrap_or(romevi_session::MAX_PLAYERS);
    let server = Server::bind_accounts_as(
        ServerOptions {
            listen,
            capacity,
            key: String::new(),
        },
        &identity,
    )
    .with_context(|| format!("starting the development server on UDP {listen}"))?;
    server.develop()?;
    server.set_accounts(profiles);
    configure(
        &server,
        &mut settings,
        &hostname,
        None,
        romevi_server::Assets::default(),
    )?;
    warn!(
        "server",
        "development mode: no license, not listed on the portal, on this PC only; players without an account (bots) may join"
    );
    info!(
        "server",
        "{hostname} on UDP {} · {capacity} slots",
        server.local_addr()?
    );
    server.report_socket_buffers();
    server.start_relays(&relays)?;
    run_until_stopped(server, None, &db, None, None)
}

/// The address a development server listens on: on this PC, and never with a license key.
fn checked_listen(settings: &Settings) -> Result<std::net::SocketAddr> {
    if settings.license_key.is_some() {
        bail!(
            "server.cfg sets both development_mode and license_key: a development server runs without a license. Remove one of the two lines"
        );
    }
    let (listen, warning) = settings.listen();
    if let Some(warning) = warning {
        warn!("setting", "{warning}");
    }
    if !listen.ip().to_canonical().is_loopback() {
        bail!(
            "a development server listens on this PC only: set endpoint_add_udp \"127.0.0.1:{}\"",
            listen.port()
        );
    }
    Ok(listen)
}
