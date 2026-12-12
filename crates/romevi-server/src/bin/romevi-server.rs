use std::{env, net::SocketAddr, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use clap::Parser;
use romevi_server::{Server, ServerOptions, error, info, portal, warn};
use romevi_session::{DEFAULT_ADDRESS, MODE};

#[derive(Debug, Parser)]
#[command(
    name = "romevi-server",
    about = "Dedicated server for ROME VI multiplayer sessions"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, clap::Subcommand)]
enum Command {
    /// Run the public metadata directory. No game keys or profiles are stored.
    Directory {
        #[arg(long, default_value = "0.0.0.0:46059")]
        listen: SocketAddr,
        #[arg(long, hide = true)]
        allow_local: bool,
    },
    /// Generate server.cfg and permissions.cfg without overwriting existing files.
    Init {
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
    /// Start the server with server.cfg from the current folder or next to the program (also
    /// what running it with no arguments does). It needs the license key from the portal.
    Serve(ServeOptions),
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
        /// Retained for compatibility; read-only inspection has no player name.
        #[arg(long, default_value = "romevi-inspect")]
        name: String,
    },
}

#[derive(Debug, Default, clap::Args)]
struct ServeOptions {
    #[arg(long)]
    launcher_files: Option<PathBuf>,
    #[arg(long)]
    game_files: Option<PathBuf>,
    #[arg(long)]
    master_directory: bool,
    /// Directory to advertise this server to; omitted servers remain private.
    #[arg(long)]
    directory: Option<SocketAddr>,
    #[arg(long)]
    name: Option<String>,
    #[arg(long)]
    udp_listen: Option<SocketAddr>,
    /// FiveM-style settings and ordered ensure/start resource directives.
    /// Defaults to server.cfg in the current folder, then next to the program.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Operator-owned, measured population seeds; never imported from a save.
    #[arg(long)]
    world_population: Option<PathBuf>,
    #[arg(long)]
    world_weather: Option<u32>,

    #[arg(long)]
    listen: Option<SocketAddr>,
    /// Player slots, 2 to 8 (default 4); the license's plan may allow fewer.
    #[arg(long)]
    capacity: Option<usize>,
    /// More blocked words for player names, one per line.
    #[arg(long)]
    blocked_names: Option<PathBuf>,
    /// Enable authenticated proximity voice (metres), off unless supplied.
    #[arg(long)]
    voice_radius: Option<f32>,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Some(Command::Directory {
            listen,
            allow_local,
        }) => {
            let directory = romevi_server::discovery::Directory::bind(listen, allow_local)?;
            println!("ROME VI server directory on {}", directory.local_addr()?);
            directory.run().context("running server directory")
        }
        Some(Command::Init { directory }) => {
            for path in romevi_server::config::Settings::initialize(&directory)? {
                println!("Created {}", path.display());
            }
            println!("Review server.cfg, then run romevi-server from this folder.");
            Ok(())
        }
        Some(Command::Serve(options)) => serve(options),
        Some(Command::Inspect { server, name }) => inspect(server, &name),
        Some(Command::AuthKey { accounts }) => {
            println!("{}", open_accounts(&accounts, None, None)?.public_key());
            Ok(())
        }
        Some(Command::Profiles { accounts }) => {
            let accounts = open_accounts(&accounts, None, None)?;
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
    let ServeOptions {
        launcher_files,
        game_files,
        master_directory,
        directory,
        name,
        udp_listen,
        config,
        world_population,
        world_weather,
        listen,
        capacity,
        blocked_names,
        voice_radius,
    } = options;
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
    let listen = listen
        .or(settings.listen)
        .unwrap_or(DEFAULT_ADDRESS.parse()?);
    let udp_listen = udp_listen.or(settings.udp);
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
    let world_population = world_population.or(settings.world_population);
    let world_weather = world_weather.or(settings.world_weather);
    let voice_radius = voice_radius.or(settings.voice_radius);
    let directory = directory.or(settings.directory);
    let public_game_port = listen.port();
    let name = name.or(settings.hostname);
    let mut capacity = capacity.or(settings.capacity).unwrap_or(4);
    // The license lease comes first: a key runs one server at a time.
    let report = portal::Report {
        hostname: name
            .clone()
            .unwrap_or_else(|| "ROME VI dedicated server".into()),
        game_mode: MODE.into(),
        version: romevi_session::VERSION.into(),
        port: public_game_port,
        max_players: capacity,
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
    let server = Server::bind_accounts(ServerOptions {
        listen,
        capacity,
        key: String::new(),
    })
    .with_context(|| format!("starting the dedicated server at {listen}"))?;
    server.set_name(name.as_deref().unwrap_or("ROME VI dedicated server"))?;
    if master_directory {
        server.enable_directory()?;
    }
    match (launcher_files, game_files) {
        (Some(launcher), Some(game)) => server.set_downloads(&launcher, &game)?,
        (None, None) => {}
        _ => anyhow::bail!("launcher_files and game_files must be configured together"),
    }
    server.set_world(&world_database, world_weather)?;
    if let Some(path) = world_population {
        server.set_population(&path)?;
    }
    server.set_slot_limit(lease.max_players);
    // Who may do what, before any resource asks. The license's owner is always an admin;
    // permissions.cfg names any others.
    server.set_permissions(std::mem::take(&mut settings.permissions));
    server.set_owner(lease.owner.clone());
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
    let udp = udp_listen
        .map(|address| server.set_datagrams(address))
        .transpose()?;
    info!(
        "server",
        "{} on {} · {} slots",
        name.as_deref().unwrap_or("ROME VI dedicated server"),
        server.local_addr()?,
        capacity
    );
    if let Some(address) = udp {
        info!(
            "server",
            "player state over UDP on {address}; the connection itself stays on TCP"
        );
    }
    let profiles = open_accounts(&accounts, blocked_names.as_deref(), Some(portal_url))?;
    romevi_server::debug!(
        "player",
        "profiles in {} · sign-in key {} · accounts from {}",
        accounts.display(),
        profiles.public_key(),
        profiles.portal()
    );
    server.set_accounts(profiles);
    if let Some(directory) = directory {
        server.advertise(directory, public_game_port)?;
        info!("server", "advertising to the directory at {directory}");
    }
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

fn inspect(server: SocketAddr, _name: &str) -> Result<()> {
    let snapshot = romevi_session::inspect(server, "").context("requesting the player list")?;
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

/// The profile store with sign-in; `portal` fetches the portal's keys (None for commands that
/// only read the store).
fn open_accounts(
    path: &std::path::Path,
    blocked: Option<&std::path::Path>,
    portal: Option<&str>,
) -> Result<romevi_server::auth::Auth> {
    let mut rules = romevi_server::names::Rules::default();
    if let Some(file) = blocked {
        let text =
            std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
        rules = rules.with_words(&text);
    }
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
