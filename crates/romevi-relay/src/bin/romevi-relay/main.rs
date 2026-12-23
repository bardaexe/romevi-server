// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `romevi-relay`: a relay for one ROME VI game server.
mod cli;

use anyhow::Context;
use clap::Parser;
use cli::{CONFIG, Cli, Command};
use romevi_relay::{
    Relay, RelaySettings, Secret,
    config::{EXAMPLE, SECRET_LINE},
    log,
};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::mpsc,
};

/// Who may read relay.toml where files have such permissions: its owner alone.
#[cfg(unix)]
const OWNER_ONLY: u32 = 0o600;

fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Some(Command::Init { directory }) => init(&directory),
        Some(Command::Secret) => {
            println!("{}", *Secret::generate().text());
            Ok(())
        }
        Some(Command::Serve { config }) => serve(config),
        None => serve(None),
    }
}

/// Writes relay.toml with a new secret, unless one is there, and prints what the game server's
/// files need.
fn init(directory: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(directory).with_context(|| format!("making {}", directory.display()))?;
    let path = directory.join(CONFIG);
    let secret = Secret::generate();
    let text = EXAMPLE.replace(
        SECRET_LINE,
        &format!("secret = \"{}\"", secret.text().as_str()),
    );
    // create_new checks and creates in one step: an owner's file is never replaced.
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    // It holds the secret: only its owner reads it.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, OWNER_ONLY);
    match options.open(&path) {
        Ok(mut file) => file
            .write_all(text.as_bytes())
            .with_context(|| format!("writing {}", path.display()))?,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            println!(
                "{} is already there and was left alone; `romevi-relay secret` prints a new secret",
                path.display()
            );
            return Ok(());
        }
        Err(error) => return Err(error).with_context(|| format!("writing {}", path.display())),
    }
    let settings = RelaySettings::parse(&text).context("the starter relay.toml")?;
    println!("Wrote {}.", path.display());
    println!(
        "Open UDP ports {} (players) and {} (the game server's link) on this machine's firewall.",
        settings.players.port(),
        settings.link.port()
    );
    println!("Then, in the game server's server.toml, under [network]:");
    println!();
    println!(
        "relays = [\"<this machine's public address>:{}\"]",
        settings.link.port()
    );
    println!();
    println!("and in its secrets.toml, under [network]:");
    println!();
    println!("relay_secret = \"{}\"", secret.text().as_str());
    println!();
    println!("Keep the secret to yourself: anyone who has it can link a server to this relay.");
    Ok(())
}

/// relay.toml in this folder, else beside the program.
fn config_path(asked: Option<PathBuf>) -> PathBuf {
    if let Some(path) = asked {
        return path;
    }
    let here = PathBuf::from(CONFIG);
    if here.exists() {
        return here;
    }
    std::env::current_exe()
        .ok()
        .and_then(|program| program.parent().map(|folder| folder.join(CONFIG)))
        .filter(|beside| beside.exists())
        .unwrap_or(here)
}

/// Runs the relay until Ctrl+C or SIGTERM.
fn serve(config: Option<PathBuf>) -> anyhow::Result<()> {
    let path = config_path(config);
    let settings = RelaySettings::load(&path)
        .context("relay.toml (`romevi-relay init` writes a starter one)")?;
    log::set_level(settings.verbosity);
    let (stop, stopped) = mpsc::channel();
    ctrlc::set_handler(move || {
        let _ = stop.send(());
    })
    .context("listening for Ctrl+C")?;
    let mut relay = Relay::start(&settings).context("opening the relay's ports")?;
    log::info(&format!(
        "relay started · players connect to {} · the game server links to {}",
        relay.players_address(),
        relay.link_address()?
    ));
    if let Some(public) = &settings.public {
        log::info(&format!(
            "players are sent to {public} (public in relay.toml)"
        ));
    }
    let _ = stopped.recv();
    log::info("stopping");
    relay.stop();
    Ok(())
}
