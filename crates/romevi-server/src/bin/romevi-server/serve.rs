// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `serve`: the dedicated server from server.cfg, until it is stopped.
use anyhow::{Context, Result, bail};
use romevi_server::{ReachSettings, RouterPort, Server, ServerOptions, error, info, portal, warn};
use romevi_server::{config::Settings, debug};
use romevi_session::MODE;
use std::path::Path;
use std::{env, path::PathBuf, sync::Arc};

use crate::cli::ServeOptions;
use crate::keys::{open_accounts, server_identity};
use romevi_server::identity::auth::{Auth, portal::DEFAULT_PORTAL};

/// The server's name when server.cfg gives none.
const DEFAULT_NAME: &str = "ROME VI dedicated server";
/// How long the resources have to stop when the server closes.
const STOP_RESOURCES_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);

/// Runs the dedicated server until it is stopped; never returns once it is up.
pub(crate) fn serve(options: ServeOptions) -> Result<()> {
    let Some(path) = options.config.or_else(find_config) else {
        bail!(
            "No server.cfg in this folder or next to the program. Run `romevi-server init` to make one, then add your license key."
        );
    };
    info!("server", "reading {}", path.display());
    let mut settings = Settings::load(&path, &romevi_server::console::REGISTRY)?;
    let license = Arc::new(license(&mut settings)?);

    let (listen, warning) = settings.listen();
    if let Some(warning) = warning {
        warn!("setting", "{warning}");
    }

    let db = settings
        .accounts
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let (profiles, identity) = profiles_and_identity(&settings, &db)?;
    let server_key = identity.fingerprint();

    let hostname = settings
        .hostname
        .clone()
        .unwrap_or_else(|| DEFAULT_NAME.to_owned());
    let reach = ReachSettings::read(&settings.convars)?;
    // The lease comes first: a key runs one server at a time.
    let report = portal::Report {
        hostname: hostname.clone(),
        game_mode: MODE.to_owned(),
        version: romevi_session::VERSION.to_owned(),
        port: listen.port(),
        max_players: settings.capacity.unwrap_or(romevi_session::MAX_PLAYERS),
        key: server_key.to_string(),
        reach: reach.reach.word().to_owned(),
    };
    let (router, lease, report) = forward_and_lease(&license, report, reach.upnp)?;
    let capacity = report.max_players;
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
    configure(&server, &mut settings, &hostname, &lease, assets)?;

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
    server.keep_lease(Arc::clone(&license), report, lease)?;
    server.start_reach(reach, router.clone(), Arc::clone(&license))?;
    run_until_stopped(server, license, router, &db)
}

/// The portal client with server.cfg's license key, which leaves `settings`. Sign-in and the
/// license use the same portal.
fn license(settings: &mut Settings) -> Result<portal::Portal> {
    let Some(key) = settings.license_key.take().map(zeroize::Zeroizing::new) else {
        bail!(
            "server.cfg has no license_key: create a server on the ROME VI portal (Servers > New server) and set its key with `set license_key \"romevi_sk_...\"`"
        );
    };
    portal::Portal::new(DEFAULT_PORTAL, &key)
}

/// The profile store (with sign-in at the portal) in the folder `db`, made if it is not there,
/// and the server's identity kept in it (its key is logged).
fn profiles_and_identity(settings: &Settings, db: &Path) -> Result<(Auth, romevi_quic::Identity)> {
    std::fs::create_dir_all(db).with_context(|| format!("making {}", db.display()))?;
    let profiles = open_accounts(
        &settings.accounts,
        &settings.blocked_names,
        Some(DEFAULT_PORTAL),
    )?;
    let identity = server_identity(profiles.store())?;
    info!("server", "server key {}", identity.fingerprint());
    if let Some(path) = romevi_quic::keylog::path() {
        warn!("server", "{}", romevi_quic::keylog::warning(&path));
    }
    Ok((profiles, identity))
}

/// The router's forward (with `sv_upnp on`) and then the license lease, so the portal hears the
/// port players use from outside. With no lease the router gets its port back.
fn forward_and_lease(
    license: &portal::Portal,
    mut report: portal::Report,
    upnp: bool,
) -> Result<(Option<RouterPort>, portal::Lease, portal::Report)> {
    let router = upnp
        .then(|| romevi_server::forward_port(report.port))
        .flatten();
    if let Some(router) = &router {
        report.port = router.port();
    }
    match lease_within_plan(license, report) {
        Ok((lease, report)) => Ok((router, lease, report)),
        Err(error) => {
            router.iter().for_each(RouterPort::close);
            Err(error)
        }
    }
}

/// The license lease, opened for `report`; the slots `report` asks for are lowered to what the
/// license's plan allows, which must be a server's 2 at least.
fn lease_within_plan(
    license: &portal::Portal,
    mut report: portal::Report,
) -> Result<(portal::Lease, portal::Report)> {
    let lease = portal::open_lease(license, &report).context("opening the license lease")?;
    if lease.max_players < report.max_players {
        if lease.max_players < 2 {
            bail!(
                "the license's plan allows {} players; a server needs 2",
                lease.max_players
            );
        }
        warn!(
            "portal",
            "the license's plan allows {} player slots; server.cfg asked for {}",
            lease.max_players,
            report.max_players
        );
        report.max_players = lease.max_players;
    }
    Ok((lease, report))
}

/// Gives the bound server what server.cfg and the lease say: its name, world, slots,
/// permissions, owner (a warning when the portal names none), variables and resources, and
/// voice.
fn configure(
    server: &Server,
    settings: &mut Settings,
    hostname: &str,
    lease: &portal::Lease,
    assets: romevi_server::Assets,
) -> Result<()> {
    server.set_name(hostname)?;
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
    if lease.owner.is_none() {
        warn!(
            "admin",
            "the portal did not name this server's owner; only permissions.cfg's admins can run admin commands"
        );
    }
    Ok(())
}

/// Runs `server` with its console (its history in `db`) until the console, Ctrl+C or the window
/// closing stops it, then closes it once (`Shutdown`); never returns.
fn run_until_stopped(
    server: Server,
    license: Arc<portal::Portal>,
    router: Option<RouterPort>,
    db: &Path,
) -> Result<()> {
    let shutdown = Arc::new(Shutdown {
        resources: server.handle(),
        connections: server.closer(),
        license,
        router,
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

/// Closing the server: once, whoever asks first (the console, Ctrl+C, the window closing).
struct Shutdown {
    resources: romevi_server::console::Handle,
    /// Closes every player's connection with "the server is stopping", so games reconnect at
    /// once when it comes back.
    connections: romevi_server::Closer,
    license: Arc<portal::Portal>,
    /// The port the router forwards (`sv_upnp on`), taken back on the way out.
    router: Option<RouterPort>,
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
        let router = self.router.clone();
        let unforwarded = std::thread::spawn(move || router.map(|router| router.close()));
        if !self.resources.stop_resources(STOP_RESOURCES_WITHIN) {
            warn!("resource", "not every resource stopped in time");
        }
        let _ = released.join();
        let _ = unforwarded.join();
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
