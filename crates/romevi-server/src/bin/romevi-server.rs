// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::{env, net::SocketAddr, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use clap::Parser;
use romevi_server::{Server, ServerOptions, error, info, portal, warn};
use romevi_session::{DEFAULT_ADDRESS, MODE};

#[derive(Debug, Parser)]
#[command(
    name = "romevi-server",
    about = "Dedicated server for ROME VI multiplayer sessions",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, clap::Subcommand)]
enum Command {
    /// Generate server.cfg and permissions.cfg without overwriting existing files.
    Init {
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
    /// Start the server with server.cfg from the current folder or next to the program (also
    /// what running it with no arguments does). It needs the license key from the portal.
    Serve(ServeOptions),
    /// Print the server key: the fingerprint players' games check the server by (the portal
    /// lists it). It lives in db/profiles.redb; keep that folder when moving the server.
    ServerKey {
        #[arg(long, default_value = "db/profiles.redb")]
        accounts: PathBuf,
    },
    /// Print the server's sign-in public key, for the launcher's settings.
    AuthKey {
        #[arg(long, default_value = "db/profiles.redb")]
        accounts: PathBuf,
    },
    /// List the player profiles.
    Profiles {
        #[arg(long, default_value = "db/profiles.redb")]
        accounts: PathBuf,
    },
    /// List connected players without occupying a seat.
    Inspect {
        #[arg(long, default_value = DEFAULT_ADDRESS)]
        server: SocketAddr,
        /// The server's key (64 hex, `romevi-server server-key`): needed for a server on
        /// another PC; one on this PC is taken as it is.
        #[arg(long)]
        server_key: Option<romevi_quic::Fingerprint>,
        /// Retained for compatibility; read-only inspection has no player name.
        #[arg(long, default_value = "romevi-inspect")]
        name: String,
    },
}

/// What `serve` takes: only which file to run. Every setting is a server.cfg command
/// (docs/HOSTING.md, Settings), never a flag.
#[derive(Debug, Default, clap::Args)]
struct ServeOptions {
    /// The .cfg file to run instead of server.cfg in the current folder, then next to the
    /// program (`+exec <file>` on the command line). Its folder holds `resources` and `db`.
    #[arg(long)]
    config: Option<PathBuf>,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Some(Command::Init { directory }) => {
            for path in romevi_server::config::Settings::initialize(&directory)? {
                println!("Created {}", path.display());
            }
            println!("Review server.cfg, then run romevi-server from this folder.");
            Ok(())
        }
        Some(Command::Serve(options)) => serve(options),
        Some(Command::Inspect {
            server,
            server_key,
            name,
        }) => inspect(server, server_key, &name),
        Some(Command::ServerKey { accounts }) => {
            let store = open_accounts(&accounts, &[], None)?;
            println!("{}", server_identity(store.store())?.fingerprint());
            Ok(())
        }
        Some(Command::AuthKey { accounts }) => {
            println!("{}", open_accounts(&accounts, &[], None)?.public_key());
            Ok(())
        }
        Some(Command::Profiles { accounts }) => {
            let accounts = open_accounts(&accounts, &[], None)?;
            for p in accounts.store().profiles()? {
                println!(
                    "{}  {:<20}  account: {}  last seen {}",
                    p.id, p.name, p.account, p.last_seen
                );
            }
            Ok(())
        }
        None => serve(ServeOptions::default()),
    }
}

fn serve(options: ServeOptions) -> Result<()> {
    let ServeOptions { config } = options;
    let mut settings = match config.or_else(find_config) {
        Some(path) => {
            info!("server", "reading {}", path.display());
            romevi_server::config::Settings::load(&path)?
        }
        None => anyhow::bail!(
            "No server.cfg in this folder or next to the program. Run `romevi-server init` to make one, then add your license key."
        ),
    };
    // Players sign in with their portal account; the license uses the same portal.
    let portal_url = romevi_server::auth::portal::DEFAULT_PORTAL;
    let key=settings.license_key.take().context("server.cfg has no license_key: create a server on the ROME VI portal (Servers > New server) and set its key with `set license_key \"romevi_sk_...\"`")?;
    let license = Arc::new(portal::Portal::new(portal_url, &key)?);
    // One UDP port: every game, launcher and look at the server is a QUIC connection on it.
    let (listen, warning) = settings.listen();
    if let Some(warning) = warning {
        warn!("setting", "{warning}");
    }
    let romevi_server::config::Settings {
        accounts,
        script_database,
        world_database,
        ..
    } = &settings;
    let (accounts, script_database, world_database) = (
        accounts.clone(),
        script_database.clone(),
        world_database.clone(),
    );
    if let Some(folder) = accounts.parent() {
        std::fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
    }
    // The profiles hold the server's own key: the portal is told it with the lease.
    let profiles = open_accounts(&accounts, &settings.blocked_names, Some(portal_url))?;
    let identity = server_identity(profiles.store())?;
    info!("server", "server key {}", identity.fingerprint());
    if let Some(path) = romevi_quic::keylog::path() {
        warn!("server", "{}", romevi_quic::keylog::warning(&path));
    }
    let world_weather = settings.world_weather;
    let voice_radius = settings.voice_radius;
    let public_game_port = listen.port();
    let name = settings.hostname.take();
    let mut capacity = settings.capacity.unwrap_or(romevi_session::MAX_PLAYERS);
    // The license lease comes first: a key runs one server at a time.
    let report = portal::Report {
        hostname: name
            .clone()
            .unwrap_or_else(|| "ROME VI dedicated server".into()),
        game_mode: MODE.into(),
        version: romevi_session::VERSION.into(),
        port: public_game_port,
        max_players: capacity,
        key: identity.fingerprint().to_string(),
    };
    let lease = portal::open_lease(&license, &report).context("opening the license lease")?;
    if lease.max_players < capacity {
        anyhow::ensure!(
            lease.max_players >= 2,
            "the license's plan allows {} players; a server needs 2",
            lease.max_players
        );
        warn!(
            "portal",
            "the license's plan allows {} player slots; server.cfg asked for {capacity}",
            lease.max_players
        );
        capacity = lease.max_players;
    }
    let report = portal::Report {
        max_players: capacity,
        ..report
    };
    let assets = portal::load_assets(&license).context("loading portal assets")?;
    // Players sign in with their portal account and need the launcher open to play.
    let server = Server::bind_accounts_as(
        ServerOptions {
            listen,
            capacity,
            key: String::new(),
        },
        &identity,
    )
    .with_context(|| format!("starting the dedicated server on UDP {listen}"))?;
    server.set_name(name.as_deref().unwrap_or("ROME VI dedicated server"))?;
    server.set_world(&world_database, world_weather)?;
    server.set_slot_limit(lease.max_players);
    // Who may do what, before any resource asks. The license's owner is always an admin;
    // permissions.cfg names any others.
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
        settings.resources,
        script_database,
        settings.starts,
        assets,
    )?;
    if let Some(radius) = voice_radius {
        server.set_voice(radius)?;
    }
    info!(
        "server",
        "{} on UDP {} · {} slots",
        name.as_deref().unwrap_or("ROME VI dedicated server"),
        server.local_addr()?,
        capacity
    );
    romevi_server::debug!(
        "player",
        "profiles in {} · sign-in key {} · accounts from {}",
        accounts.display(),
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
    server.keep_lease(license.clone(), report, lease)?;
    // Every way of closing stops the resources and frees the license at once, so the portal
    // shows the server offline and its players' friends see them leave straight away.
    let stop = Arc::new(Shutdown {
        resources: server.handle(),
        connections: server.closer(),
        license,
        started: std::sync::atomic::AtomicBool::new(false),
    });
    let on_signal = Arc::clone(&stop);
    ctrlc::set_handler(move || on_signal.close("the window closed, or Ctrl+C", 0))
        .context("installing the shutdown handler")?;
    let on_quit = Arc::clone(&stop);
    let history = accounts.parent().map(|db| db.join("console_history.txt"));
    server.console(history, Arc::new(move |why: &str| on_quit.close(why, 0)))?;
    info!("portal", "licensed · listed on the portal while running");
    info!("server", "ready · type help for commands, quit to stop");
    if let Err(error) = server.run().context("running the dedicated server") {
        error!("server", "{error:#}");
        stop.close("it failed", 1);
    }
    stop.close("the server stopped", 0)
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

fn inspect(server: SocketAddr, key: Option<romevi_quic::Fingerprint>, _name: &str) -> Result<()> {
    let trust = key.map_or(romevi_quic::Trust::Loopback, romevi_quic::Trust::Key);
    let snapshot = romevi_session::inspect(server, trust, "").with_context(|| {
        if key.is_none() && !server.ip().is_loopback() {
            "requesting the player list (a server on another PC needs --server-key)".to_owned()
        } else {
            "requesting the player list".to_owned()
        }
    })?;
    println!("{}/{} connected", snapshot.players.len(), snapshot.capacity);
    for player in &snapshot.players {
        if let Some(pose) = player.motion.and_then(|motion| motion.transform) {
            let [x, y, z] = pose.position();
            println!("{}  {}  ({x:.2}, {y:.2}, {z:.2})", player.id, player.name);
        } else {
            println!("{}  {}", player.id, player.name);
        }
    }
    Ok(())
}

/// The server's identity: its key, kept in the profile store, and a certificate made from it.
fn server_identity(store: &romevi_server::accounts::Store) -> Result<romevi_quic::Identity> {
    let seed = store.transport_secret().context("reading the server key")?;
    romevi_quic::Identity::from_seed(&seed).context("making the server's certificate")
}

/// The profile store with sign-in; `blocked` are server.cfg's `add_blocked_name` words;
/// `portal` fetches the portal's keys (None for commands that only read the store).
fn open_accounts(
    path: &std::path::Path,
    blocked: &[String],
    portal: Option<&str>,
) -> Result<romevi_server::auth::Auth> {
    let rules = romevi_server::names::Rules::default().with_words(&blocked.join("\n"));
    let store = romevi_server::accounts::Store::open(path, rules)?;
    let keys = match portal {
        Some(url) => romevi_server::auth::PortalKeys::online(url, &store),
        None => romevi_server::auth::PortalKeys::fixed(
            romevi_server::auth::portal::DEFAULT_PORTAL,
            Vec::new(),
        ),
    };
    romevi_server::auth::Auth::new(store, keys)
}
