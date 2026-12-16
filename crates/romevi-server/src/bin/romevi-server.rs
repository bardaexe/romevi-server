// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use romevi_quic::{Fingerprint, Trust};
use romevi_server::auth::{Auth, PortalKeys, portal::DEFAULT_PORTAL};
use romevi_server::{Server, ServerOptions, error, info, portal, warn};
use romevi_server::{config::Settings, debug};
use romevi_session::{DEFAULT_ADDRESS, MODE};
use std::path::Path;
use std::{env, net::SocketAddr, path::PathBuf, sync::Arc};

/// The server's name when server.cfg gives none.
const DEFAULT_NAME: &str = "ROME VI dedicated server";
/// Where the profile store is, seen from the server's folder.
const ACCOUNTS: &str = "db/profiles.redb";

/// Every setting is a server.cfg line: the program itself takes only these commands.
#[derive(Debug, Parser)]
#[command(
    name = "romevi-server",
    version,
    about = "Dedicated server for ROME VI multiplayer sessions"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Write a starter server.cfg and permissions.cfg; files already there are left alone
    Init {
        /// The server's folder
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
    /// Run the server from server.cfg in this folder, or the one beside the program (also what
    /// running with no command does). server.cfg needs the server's license key from the portal
    Serve(ServeOptions),
    /// Print the server key, which players' games check. It lives in db/profiles.redb: move the
    /// db folder along with the server
    ServerKey {
        /// The profile store
        #[arg(long, default_value = ACCOUNTS)]
        accounts: PathBuf,
    },
    /// Print the sign-in public key, for the launcher's settings
    AuthKey {
        /// The profile store
        #[arg(long, default_value = ACCOUNTS)]
        accounts: PathBuf,
    },
    /// List the player profiles this server has seen
    Profiles {
        /// The profile store
        #[arg(long, default_value = ACCOUNTS)]
        accounts: PathBuf,
    },
    /// List who is on a running server, without taking a seat
    Inspect {
        /// The server's address
        #[arg(long, default_value = DEFAULT_ADDRESS)]
        server: SocketAddr,
        /// The server's key (what its server-key prints); needed for a server on another PC
        #[arg(long)]
        server_key: Option<Fingerprint>,
        /// Not used; still accepted so older scripts keep working
        #[arg(long = "name", value_name = "NAME", default_value = "romevi-inspect")]
        _name: String,
    },
}

#[derive(Args, Debug, Default)]
struct ServeOptions {
    /// The .cfg file to run instead of server.cfg; its folder holds resources and db
    #[arg(long)]
    config: Option<PathBuf>,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        None => serve(ServeOptions::default()),
        Some(Command::Serve(options)) => serve(options),
        Some(Command::Init { directory }) => {
            for path in Settings::initialize(&directory)? {
                println!("Created {}", path.display());
            }
            println!("Review server.cfg, then run romevi-server from this folder.");
            Ok(())
        }
        Some(Command::ServerKey { accounts }) => {
            let key = {
                let profiles = open_accounts(&accounts, &[], None)?;
                server_identity(profiles.store())?.fingerprint()
            };
            println!("{key}");
            Ok(())
        }
        Some(Command::AuthKey { accounts }) => {
            let key = open_accounts(&accounts, &[], None)?.public_key();
            println!("{key}");
            Ok(())
        }
        Some(Command::Profiles { accounts }) => {
            let profiles = open_accounts(&accounts, &[], None)?.store().profiles()?;
            for profile in profiles {
                println!(
                    "{}  {:<20}  account: {}  last seen {}",
                    profile.id, profile.name, profile.account, profile.last_seen
                );
            }
            Ok(())
        }
        Some(Command::Inspect {
            server, server_key, ..
        }) => inspect(server, server_key),
    }
}

/// Runs the dedicated server until it is stopped; never returns once it is up.
fn serve(options: ServeOptions) -> Result<()> {
    let Some(path) = options.config.or_else(find_config) else {
        bail!(
            "No server.cfg in this folder or next to the program. Run `romevi-server init` to make one, then add your license key."
        );
    };
    info!("server", "reading {}", path.display());
    let mut settings = Settings::load(&path)?;

    // Sign-in and the license use the same portal.
    let portal_url = DEFAULT_PORTAL;
    let Some(key) = settings.license_key.take().map(zeroize::Zeroizing::new) else {
        bail!(
            "server.cfg has no license_key: create a server on the ROME VI portal (Servers > New server) and set its key with `set license_key \"romevi_sk_...\"`"
        );
    };
    let license = Arc::new(portal::Portal::new(portal_url, &key)?);
    drop(key);

    let (listen, warning) = settings.listen();
    if let Some(warning) = warning {
        warn!("setting", "{warning}");
    }

    let db = settings
        .accounts
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    std::fs::create_dir_all(&db).with_context(|| format!("making {}", db.display()))?;
    let profiles = open_accounts(
        &settings.accounts,
        &settings.blocked_names,
        Some(portal_url),
    )?;
    let identity = server_identity(profiles.store())?;
    let server_key = identity.fingerprint();
    info!("server", "server key {server_key}");
    if let Some(path) = romevi_quic::keylog::path() {
        warn!("server", "{}", romevi_quic::keylog::warning(&path));
    }

    let mut capacity = settings.capacity.unwrap_or(romevi_session::MAX_PLAYERS);
    let hostname = settings
        .hostname
        .clone()
        .unwrap_or_else(|| DEFAULT_NAME.to_owned());
    // The lease comes first: a key runs one server at a time.
    let mut report = portal::Report {
        hostname: hostname.clone(),
        game_mode: MODE.to_owned(),
        version: romevi_session::VERSION.to_owned(),
        port: listen.port(),
        max_players: capacity,
        key: server_key.to_string(),
    };
    let lease = portal::open_lease(&license, &report).context("opening the license lease")?;
    if lease.max_players < capacity {
        if lease.max_players < 2 {
            bail!(
                "the license's plan allows {} players; a server needs 2",
                lease.max_players
            );
        }
        warn!(
            "portal",
            "the license's plan allows {} player slots; server.cfg asked for {capacity}",
            lease.max_players
        );
        capacity = lease.max_players;
        report.max_players = capacity;
    }
    let assets = portal::load_assets(&license).context("loading portal assets")?;

    let server = Server::bind_accounts_as(
        ServerOptions {
            listen,
            capacity,
            key: String::new(),
        },
        &identity,
    )
    .with_context(|| format!("starting the dedicated server on UDP {listen}"))?;
    server.set_name(&hostname)?;
    server.set_world(&settings.world_database, settings.world_weather)?;
    server.set_slot_limit(lease.max_players);
    // Before any resource can ask who may do what.
    server.set_permissions(std::mem::take(&mut settings.permissions));
    server.set_owner(lease.owner.clone());
    server.set_portal_id(lease.server_id.clone());
    server.set_convars(std::mem::take(&mut settings.convars));
    server.set_config_directory(settings.config_directory.clone());
    if settings.starts.is_empty() {
        warn!(
            "resource",
            "server.cfg starts no resources; add `ensure <name>` lines to run some"
        );
    }
    server.set_resources_with_assets(
        settings.resources.clone(),
        settings.script_database.clone(),
        std::mem::take(&mut settings.starts),
        assets,
    )?;
    if let Some(radius) = settings.voice_radius {
        server.set_voice(radius)?;
    }

    info!(
        "server",
        "{hostname} on UDP {} · {capacity} slots",
        server.local_addr()?
    );
    debug!(
        "player",
        "profiles in {} · sign-in key {} · accounts from {}",
        settings.accounts.display(),
        profiles.public_key(),
        profiles.portal()
    );
    server.set_accounts(profiles);
    if lease.owner.is_none() {
        warn!(
            "admin",
            "the portal did not name this server's owner; only permissions.cfg's admins can run admin commands"
        );
    }
    server.keep_lease(Arc::clone(&license), report, lease)?;

    let shutdown = Arc::new(Shutdown {
        resources: server.handle(),
        connections: server.closer(),
        license,
        started: false.into(),
    });
    let on_signal = Arc::clone(&shutdown);
    ctrlc::set_handler(move || on_signal.close("the window closed, or Ctrl+C", 0))
        .context("installing the shutdown handler")?;
    let on_quit = Arc::clone(&shutdown);
    server.console(
        Some(db.join("console_history.txt")),
        Arc::new(move |why: &str| on_quit.close(why, 0)),
    )?;

    info!("portal", "licensed · listed on the portal while running");
    info!("server", "ready · type help for commands, quit to stop");
    match server.run().context("running the dedicated server") {
        Ok(()) => shutdown.close("the server stopped", 0),
        Err(error) => {
            error!("server", "{error:#}");
            shutdown.close("it failed", 1)
        }
    }
}

/// Lists who is on a running server. Without a key, only a server on this PC is trusted as it
/// is; any other must be named by its key, as a game checks it.
fn inspect(server: SocketAddr, key: Option<Fingerprint>) -> Result<()> {
    let trust = key.map_or(Trust::Loopback, Trust::Key);
    let context = if key.is_none() && !server.ip().is_loopback() {
        "requesting the player list (a server on another PC needs --server-key)"
    } else {
        "requesting the player list"
    };
    let snapshot = romevi_session::inspect(server, trust, "").context(context)?;
    println!("{}/{} connected", snapshot.players.len(), snapshot.capacity);
    for player in &snapshot.players {
        let mut line = format!("{}  {}", player.id, player.name);
        if let Some(transform) = player.motion.and_then(|motion| motion.transform) {
            let [x, y, z] = transform.position();
            line.push_str(&format!("  ({x:.2}, {y:.2}, {z:.2})"));
        }
        println!("{line}");
    }
    Ok(())
}

/// The profile store with sign-in. `blocked`: server.cfg's extra name words. Without a portal
/// (the tools that only read the store) no portal keys are fetched.
fn open_accounts(path: &Path, blocked: &[String], portal: Option<&str>) -> Result<Auth> {
    let rules = romevi_server::names::Rules::default().with_words(&blocked.join("\n"));
    let store = romevi_server::accounts::Store::open(path, rules)
        .with_context(|| format!("opening {}", path.display()))?;
    let keys = match portal {
        Some(url) => PortalKeys::online(url, &store),
        None => PortalKeys::fixed(DEFAULT_PORTAL, Vec::new()),
    };
    Auth::new(store, keys)
}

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
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("romevi-server").chain(args.iter().copied()))
    }

    #[test]
    fn the_command_line_takes_only_the_subcommands_and_their_options() {
        assert!(parse(&[]).unwrap().command.is_none());
        match parse(&["serve", "--config", "x.cfg"]).unwrap().command {
            Some(Command::Serve(options)) => {
                assert_eq!(options.config, Some(PathBuf::from("x.cfg")));
            }
            other => panic!("{other:?}"),
        }
        match parse(&["serve"]).unwrap().command {
            Some(Command::Serve(options)) => assert_eq!(options.config, None),
            other => panic!("{other:?}"),
        }
        match parse(&["init"]).unwrap().command {
            Some(Command::Init { directory }) => assert_eq!(directory, PathBuf::from(".")),
            other => panic!("{other:?}"),
        }
        match parse(&["inspect", "--name", "old-script"]).unwrap().command {
            Some(Command::Inspect {
                server,
                server_key,
                _name,
            }) => {
                assert_eq!(server, DEFAULT_ADDRESS.parse::<SocketAddr>().unwrap());
                assert_eq!(server.to_string(), "127.0.0.1:46060");
                assert!(server_key.is_none());
                assert_eq!(_name, "old-script");
            }
            other => panic!("{other:?}"),
        }
        let key = "ab".repeat(32);
        match parse(&[
            "inspect",
            "--server",
            "203.0.113.5:46060",
            "--server-key",
            &key,
        ])
        .unwrap()
        .command
        {
            Some(Command::Inspect { server_key, .. }) => {
                assert_eq!(server_key.map(|k| k.to_string()), Some(key.clone()));
            }
            other => panic!("{other:?}"),
        }
        assert!(parse(&["inspect", "--server-key", "not-a-key"]).is_err());
        for accounts in ["server-key", "auth-key", "profiles"] {
            assert!(parse(&[accounts]).is_ok(), "{accounts}");
            assert!(
                parse(&[accounts, "--accounts", "other.redb"]).is_ok(),
                "{accounts}"
            );
        }
        // Settings are server.cfg lines, not options.
        for refused in [
            &["serve", "--listen", "0.0.0.0:1"][..],
            &["serve", "--capacity", "4"],
            &["serve", "--voice-radius", "30"],
            &["serve", "--directory", "."],
            &["serve", "--name", "x"],
            &["directory"],
            &["+exec", "server.cfg"],
        ] {
            assert!(parse(refused).is_err(), "{refused:?}");
        }
    }
}
