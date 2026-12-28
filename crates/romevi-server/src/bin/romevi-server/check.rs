// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `check`: the configuration read as `serve` reads it, and said to be good or not. It opens no
//! database and no port, asks nobody, and prints no value.
use anyhow::{Result, bail};
use romevi_server::{ReachSettings, RelaySettings, ServerList, config::Settings, update::Options};

use crate::{
    cli::ServeOptions,
    development::checked_listen,
    serve::{config_file, load_settings},
};

/// Says what the configuration holds, in counts; the error is all that is wrong with it.
pub(crate) fn check(options: ServeOptions) -> Result<()> {
    let mut settings = load_settings(&config_file(options)?)?;
    let relays = start_checks(&mut settings)?;
    if let Some(warning) = settings.open_secrets() {
        println!("Warning: {warning}");
    }
    println!("{}", summary(&settings, relays));
    Ok(())
}

/// The checks a start makes before it opens anything; how many relays there are.
fn start_checks(settings: &mut Settings) -> Result<usize> {
    ReachSettings::read(&settings.convars)?;
    ServerList::read(&settings.convars)?;
    Options::from_variables(&settings.convars)?;
    let listen = if settings.development {
        checked_listen(settings)?
    } else {
        settings.listen()
    };
    romevi_server::mods::tool::count(&settings.config_directory)?;
    let relays = RelaySettings::read(&settings.convars, settings.relay_secret.take())?;
    relays.check(settings.development, listen)?;
    if !settings.development && settings.license_key.is_none() {
        bail!(
            "the files are good, but there is no license key: a server needs license_key under [server] in secrets.toml, or development = true under [server] in server.toml"
        );
    }
    Ok(relays.relays.len())
}

/// `The configuration is good: ...`, in counts alone.
fn summary(settings: &Settings, relays: usize) -> String {
    let permissions = &settings.permissions;
    let mut principals: Vec<&str> = permissions
        .aces()
        .map(|ace| ace.principal.as_str())
        .chain(permissions.links().map(|(child, _)| child.as_str()))
        .collect();
    principals.sort_unstable();
    principals.dedup();
    let kind = if settings.development {
        "a development server"
    } else {
        "a server with a license key"
    };
    format!(
        "The configuration is good: {kind}, {} files read, {} settings and variables, {} resources or categories to start, {} principals, {} occluders, {relays} relays",
        settings.files.len(),
        settings.convars.len(),
        settings.starts.len(),
        principals.len(),
        settings.occluders.len(),
    )
}
