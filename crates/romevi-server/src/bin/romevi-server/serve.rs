// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `serve`: the dedicated server from server.toml, until it is stopped.
use anyhow::{Context, Result, anyhow, bail};
use romevi_server::update;
use romevi_server::{
    NewerMods, RconSettings, ReachSettings, RelaySettings, Reports, RouterPort, Server, ServerList,
    ServerOptions, error, info, portal, warn,
};
use romevi_server::{
    config::{CONFIG_FILE, DEFAULT_HOSTNAME, SECRETS_FILE, Settings},
    debug,
};
use romevi_session::MODE;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::{env, path::PathBuf, sync::Arc};

use crate::cli::ServeOptions;
use crate::keeper::Wanted;
use crate::keys::{open_accounts, server_identity};
use crate::mind;
use crate::orders::Orders;
use crate::updates::{Program, Updates, portal_is_away, restarted};
use romevi_server::identity::auth::{Auth, portal::DEFAULT_PORTAL};

/// How long the resources have to stop when the server closes.
const STOP_RESOURCES_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);

/// The file of who used the console from elsewhere, beside the databases.
const RCON_AUDIT: &str = "rcon_audit.log";

/// How long a portal that does not answer is left alone after its client gave up.
const PORTAL_AGAIN: std::time::Duration = std::time::Duration::from_secs(20);

/// Runs the dedicated server until it is stopped; never returns once it is up. When it is a build
/// just installed and it does not come up, the build before runs in its place.
pub(crate) fn serve(options: ServeOptions) -> Result<()> {
    // Not found: `serve_from` says so.
    let config = config_file(options.clone()).ok();
    let kept = match mind::is_minded() {
        true => None,
        false => config.as_deref().and_then(Wanted::read),
    };
    let minds = mind::wanted(update::ThisBuild::current().build.is_some(), kept.is_some());
    let program = Program::starts(minds)?;
    if minds && let Err(error) = mind::mind(&program, kept) {
        warn!(
            "update",
            "the server runs in one process: it cannot replace itself while it runs, nor be started again from the portal: {error:#}"
        );
    }
    let run = AssertUnwindSafe(|| serve_from(&program, options));
    match std::panic::catch_unwind(run) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(program.failed(error)),
        Err(panic) => {
            // Said already; the build before runs if this one is on trial.
            program.failed(anyhow!("the server stopped on an error of its own"));
            std::panic::resume_unwind(panic)
        }
    }
}

/// [`serve`] once the program itself is settled.
fn serve_from(program: &Program, options: ServeOptions) -> Result<()> {
    let config = config_file(options)?;
    let mut settings = read_settings(&config)?;
    if settings.development {
        // It never updates itself, so it judges no build either.
        update::not_its_fault(&program.folder);
        return crate::development::serve_development(settings);
    }
    // Before anything is opened: a staged build may take this run's place.
    let updates = Arc::new(Updates::at_start(program.clone(), &settings, &config)?);
    let license = Arc::new(license(&mut settings)?);
    let orders = Orders::read(&settings, &config, Arc::clone(&license))?;

    let listen = settings.listen();

    let db = folder_of(&settings.accounts);
    let (profiles, identity) = profiles_and_identity(&settings, &db)?;

    let hostname = hostname_of(&settings);
    let reach = ReachSettings::read(&settings.convars)?;
    let relays = RelaySettings::read(&settings.convars, settings.relay_secret.take())?;
    relays.check(false, listen)?;
    let list = ServerList::read(&settings.convars)?;
    let upnp = upnp_wanted(&reach, &relays);
    // The lease comes first: a key runs one server at a time.
    let report = portal::Report {
        key: identity.fingerprint().to_string(),
        relayed: relays.on(),
        unlisted: list.not_on_the_portal(),
        ..report_of(&settings, &hostname)
    };
    let (router, lease, report) = forward_and_lease(&license, report, upnp)?;
    let capacity = report.max_players;
    let assets = patiently(|| portal::load_assets(&license).context("loading portal assets"))?;
    updates.expect_ready();

    let server = bind(listen, capacity, &identity, &relays)?;
    let licensed = Some((&lease, &license));
    debug!(
        "player",
        "profiles in {} · sign-in key {} · accounts from {}",
        settings.accounts.display(),
        profiles.public_key(),
        profiles.portal()
    );
    // Before the resources: a script may ban or unban from its first line.
    server.set_accounts(profiles);
    let newer_mods = configure(&server, &mut settings, &hostname, licensed, assets)?;

    info!(
        "server",
        "{hostname} on UDP {} · {capacity} slots",
        server.local_addr()?
    );
    server.report_socket_buffers();
    server.start_relays(&relays)?;
    let reports = report_elsewhere(&server, &list, report.port, lease.heartbeat)?;
    server.keep_lease(Arc::clone(&license), report, lease)?;
    server.start_reach(reach, router.clone(), Arc::clone(&license))?;
    let outside = Outside {
        orders: Some(orders),
        license: Some(license),
        router,
        reports,
        unlisted: list.not_on_the_portal(),
    };
    run_until_stopped(server, outside, newer_mods, &db, Some(updates))
}

/// The folder `file` is in.
fn folder_of(file: &Path) -> PathBuf {
    file.parent().map(Path::to_path_buf).unwrap_or_default()
}

fn hostname_of(settings: &Settings) -> String {
    let named = settings.hostname.clone();
    named.unwrap_or_else(|| DEFAULT_HOSTNAME.to_owned())
}

/// What the settings alone say of this server to the portal.
fn report_of(settings: &Settings, hostname: &str) -> portal::Report {
    portal::Report {
        hostname: hostname.to_owned(),
        game_mode: MODE.to_owned(),
        version: romevi_session::VERSION.to_owned(),
        port: settings.listen().port(),
        max_players: settings.capacity.unwrap_or(romevi_session::MAX_PLAYERS),
        key: String::new(),
        relayed: false,
        unlisted: false,
    }
}

/// The reports to the owner's own server list, if server.toml names one, begun; and a line when
/// the portal's list does not show this server.
fn report_elsewhere(
    server: &Server,
    list: &ServerList,
    port: u16,
    every: std::time::Duration,
) -> Result<Option<Arc<Reports>>> {
    let url = match list {
        ServerList::Portal => return Ok(None),
        ServerList::Nowhere => {
            info!(
                "reach",
                "server_list is empty: no list shows this server, players join by its address"
            );
            return Ok(None);
        }
        ServerList::At(url) => url.clone(),
    };
    info!(
        "reach",
        "this server reports to its own server list; the portal's list does not show it"
    );
    let reports = Arc::new(Reports::to(url)?);
    server.report_to_list(Arc::clone(&reports), port, every)?;
    Ok(Some(reports))
}

/// Who outside knows of the running server and hears when it closes; all empty on a development
/// server.
#[derive(Default)]
pub(crate) struct Outside {
    /// What the portal's panel and the planned restarts need.
    orders: Option<Orders>,
    license: Option<Arc<portal::Portal>>,
    /// The port the router forwards (`upnp = true`), taken back on the way out.
    router: Option<RouterPort>,
    /// The reports to a list other than the portal's.
    reports: Option<Arc<Reports>>,
    /// The portal's list does not show this server.
    unlisted: bool,
}

/// Opens the server's socket. Behind relays without direct joins, only this PC, the home
/// network and the relays reach it.
fn bind(
    listen: std::net::SocketAddr,
    capacity: usize,
    identity: &romevi_quic::Identity,
    relays: &RelaySettings,
) -> Result<Server> {
    let direct = match relays.direct_from_internet() {
        true => romevi_quic::Direct::All,
        false => romevi_quic::Direct::Local,
    };
    let options = ServerOptions {
        listen,
        capacity,
        key: String::new(),
    };
    Server::bind_accounts_with(options, identity, direct)
        .with_context(|| format!("starting the dedicated server on UDP {listen}"))
}

/// Whether the router is asked to forward the port: with `upnp = true`, unless the server is
/// behind relays that are the only way in from the internet (then the forward would open a port
/// that answers no one).
fn upnp_wanted(reach: &ReachSettings, relays: &RelaySettings) -> bool {
    if reach.upnp && !relays.direct_from_internet() {
        warn!(
            "reach",
            "upnp is not needed behind a relay: the router is not asked to forward a port"
        );
        return false;
    }
    reach.upnp
}

/// Does `what`; when the server started itself again and the portal does not answer, it is done
/// again until it does, because nobody is there to start the server once more.
fn patiently<T>(what: impl Fn() -> Result<T>) -> Result<T> {
    loop {
        match what() {
            Err(error) if restarted() && portal_is_away(&error) => {
                warn!("portal", "{error:#}; trying again");
                std::thread::sleep(PORTAL_AGAIN);
            }
            other => return other,
        }
    }
}

/// The configuration that begins at `config`, read; the log shows as much as it says from now on.
fn read_settings(config: &Path) -> Result<Settings> {
    let settings = load_settings(config)?;
    if let Some(level) = settings.verbosity {
        romevi_server::log::set_level(level);
    }
    if let Err(error) = romevi_server::panel::logs::keep(&settings.config_directory) {
        warn!("server", "the log is not kept in files: {error}");
    }
    if let Some(warning) = settings.open_secrets() {
        warn!("setting", "{warning}");
    }
    Ok(settings)
}

/// The file `options` name, else the one in this folder or next to the program.
pub(crate) fn config_file(options: ServeOptions) -> Result<PathBuf> {
    let Some(path) = options.config.or_else(find_config) else {
        bail!(
            "No {CONFIG_FILE} in this folder or next to the program, and a server reads nothing else. Run `romevi-server init` to make one, then put your license key in {SECRETS_FILE}."
        );
    };
    // Whole: another program of this folder may be asked about it.
    Ok(std::path::absolute(&path).unwrap_or(path))
}

/// The configuration that begins at `config`.
pub(crate) fn load_settings(config: &Path) -> Result<Settings> {
    info!("server", "reading {}", config.display());
    Settings::load(config, &romevi_server::console::REGISTRY)
}

/// The portal client with the license key, which leaves `settings`. Sign-in and the
/// license use the same portal.
fn license(settings: &mut Settings) -> Result<portal::Portal> {
    let Some(key) = settings.license_key.take().map(zeroize::Zeroizing::new) else {
        bail!(
            "there is no license key: create a server on the ROME VI portal (Servers > New server) and write its key in {SECRETS_FILE}, under [server]: license_key = \"romevi_sk_...\""
        );
    };
    portal::Portal::new(DEFAULT_PORTAL, &key)
}

/// The profile store (with sign-in at the portal) in the folder `db`, made if it is not there,
/// and the server's identity kept in it (its key is logged).
pub(crate) fn profiles_and_identity(
    settings: &Settings,
    db: &Path,
) -> Result<(Auth, romevi_quic::Identity)> {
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

/// The router's forward (with `upnp = true`) and then the license lease, so the portal hears the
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
    match patiently(|| lease_within_portal_slots(license, report.clone())) {
        Ok((lease, report)) => Ok((router, lease, report)),
        Err(error) => {
            router.iter().for_each(RouterPort::close);
            Err(error)
        }
    }
}

/// The license lease, opened for `report`; the slots `report` asks for are lowered to what the
/// portal's lease allows, which must be a server's one at least.
fn lease_within_portal_slots(
    license: &portal::Portal,
    mut report: portal::Report,
) -> Result<(portal::Lease, portal::Report)> {
    let lease = portal::open_lease(license, &report).context("opening the license lease")?;
    if lease.max_players < report.max_players {
        if lease.max_players < romevi_session::PLAYER_FLOOR {
            bail!(
                "the portal allows {} players; a server needs {}",
                lease.max_players,
                romevi_session::PLAYER_FLOOR
            );
        }
        warn!(
            "portal",
            "the portal allows {} player slots; server.toml asked for {}",
            lease.max_players,
            report.max_players
        );
        report.max_players = lease.max_players;
    }
    Ok((lease, report))
}

/// Gives the bound server what server.toml and the lease say: its name, world, slots,
/// permissions, owner (a warning when the portal names none), variables, the occlusion map (the
/// published one through the license's portal), voice and, last, its resources. Gives back the
/// look for newer mods that goes on meanwhile. A development server has no lease: its slots are server.toml's, and it has no owner but permissions.toml's
/// admins.
pub(crate) fn configure(
    server: &Server,
    settings: &mut Settings,
    hostname: &str,
    licensed: Option<(&portal::Lease, &Arc<portal::Portal>)>,
    assets: romevi_server::Assets,
) -> Result<NewerMods> {
    let rcon = RconSettings::read(&settings.convars, settings.rcon_password.take())?;
    let lease = licensed.map(|(lease, _)| lease);
    server.set_name(hostname)?;
    server.set_world(&settings.world_database, settings.world_weather)?;
    let slots = settings.capacity.unwrap_or(romevi_session::MAX_PLAYERS);
    server.set_slot_limit(lease.map_or(slots, |lease| lease.max_players));
    // Before any resource can ask who may do what.
    server.set_permissions(std::mem::take(&mut settings.permissions));
    server.set_event_zones(std::mem::take(&mut settings.event_zones));
    server.set_owner(lease.and_then(|lease| lease.owner.clone()));
    server.set_portal_id(lease.and_then(|lease| lease.server_id.clone()));
    // As soon as server.toml is read, before the resources start and the server is listed.
    server.limit_connections_per_address(&settings.convars);
    server.share_addresses(&settings.convars)?;
    server.set_threads(&settings.convars);
    server.hide_variables(&settings.secret_variables);
    server.set_convars(std::mem::take(&mut settings.convars));
    server.set_occluders(&settings.occluders);
    let portal = licensed.map(|(_, portal)| Arc::clone(portal));
    server.load_occlusion_map(&settings.config_directory, portal);
    server.set_config_directory(settings.config_directory.clone());
    if let Some(radius) = settings.voice_radius {
        server.set_voice(radius)?;
    }
    if settings.starts.is_empty() {
        warn!(
            "resource",
            "no resource starts: list their names in start under [resources] in server.toml"
        );
    }
    // Before the resources, which may need one of them (needs_mods).
    let newer_mods = server.set_mods(&settings.config_directory, DEFAULT_PORTAL)?;
    // Last: the scripts run now, and read all of the above from their first line.
    server.set_resources_with_assets(
        settings.resources.clone(),
        settings.script_database.clone(),
        std::mem::take(&mut settings.starts),
        assets,
    )?;
    server.start_rcon(&rcon, &settings.accounts.with_file_name(RCON_AUDIT));
    if lease.is_some_and(|lease| lease.owner.is_none()) {
        warn!(
            "admin",
            "the portal did not name this server's owner; only permissions.toml's admins can run admin commands"
        );
    }
    Ok(newer_mods)
}

/// Runs `server` with its console (its history in `db`) and its updater, if it has `updates`,
/// until the console, Ctrl+C, the window closing or a restart into a new build stops it, then
/// closes it once (`Shutdown`). What is known of `newer_mods` is said when it is ready. Tells who is `outside`: the
/// license is freed, the router's forward taken back; never returns.
pub(crate) fn run_until_stopped(
    server: Server,
    mut outside: Outside,
    newer_mods: NewerMods,
    db: &Path,
    updates: Option<Arc<Updates>>,
) -> Result<()> {
    let orders = outside.orders.take();
    romevi_server::log::print_behind();
    let updater = updates.clone();
    let shutdown = Arc::new(Shutdown {
        resources: server.handle(),
        connections: server.closer(),
        outside,
        updates,
        started: false.into(),
    });
    if let Some(updater) = updater {
        let on_update = Arc::clone(&shutdown);
        server.keep_updated(
            move || updater.updater(),
            Arc::new(move |build| on_update.restart(build)),
        )?;
    }
    let on_signal = Arc::clone(&shutdown);
    ctrlc::set_handler(move || on_signal.close("the window closed, or Ctrl+C", 0))
        .context("installing the shutdown handler")?;
    let alone = Arc::clone(&shutdown);
    mind::watch(move || alone.close("the process that started it is gone", 0));
    let on_quit = Arc::clone(&shutdown);
    server.console(
        Some(db.join("console_history.txt")),
        Arc::new(move |why: &str| on_quit.close(why, 0)),
    )?;

    if shutdown.outside.license.is_some() {
        let listed = match shutdown.outside.unlisted {
            true => "not on the portal's list",
            false => "listed on the portal while running",
        };
        info!("portal", "licensed · {listed}");
    }
    server
        .start_anti_cheat()
        .context("starting the anti-cheat")?;
    if let Some(orders) = orders {
        orders
            .begin(&server, &shutdown)
            .context("starting the portal's panel")?;
    }
    info!("server", "ready · type help for commands, quit to stop");
    newer_mods.tell();
    if let Some(updates) = &shutdown.updates {
        updates.is_ready();
    }
    match server.run().context("running the dedicated server") {
        Ok(()) => shutdown.close("the server stopped", 0),
        Err(error) => {
            error!("server", "{error:#}");
            shutdown.close("it failed", 1)
        }
    }
}

/// Closing the server: once, whoever asks first (the console, Ctrl+C, the window closing).
pub(crate) struct Shutdown {
    resources: romevi_server::console::Handle,
    /// Closes every player's connection with "the server is stopping", so games reconnect at
    /// once when it comes back.
    connections: romevi_server::Closer,
    outside: Outside,
    /// None on a development server, which never updates itself.
    updates: Option<Arc<Updates>>,
    started: std::sync::atomic::AtomicBool,
}

impl Shutdown {
    fn close(&self, why: &str, code: i32) -> ! {
        self.stop(why);
        if let Some(updates) = &self.updates {
            updates.closed(code);
        }
        std::process::exit(code);
    }

    /// Closes the server in the ordinary way, with the `code` that tells the process that minds it
    /// what comes next.
    pub(crate) fn close_for_keeper(&self, why: &str, code: i32) -> ! {
        self.stop(why);
        if let Some(updates) = &self.updates {
            updates.closed(0);
        }
        romevi_server::log::flush();
        std::process::exit(code);
    }

    /// Closes the server, then runs the build staged in its place (the same program when that
    /// fails to be put in place); exits when the program cannot be started.
    fn restart(&self, build: u64) {
        self.stop(&format!("restarting into build {build}"));
        if let Some(updates) = &self.updates {
            updates.restart();
        }
        std::process::exit(1);
    }

    /// Stops the resources, releases the license, closes every connection and saves, once: a second
    /// caller waits for the first to end the process.
    fn stop(&self, why: &str) {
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
        let reports = self.outside.reports.clone();
        let told = std::thread::spawn(move || reports.map(|reports| reports.close()));
        let license = self.outside.license.clone();
        let released = std::thread::spawn(move || {
            if let Some(license) = license {
                license.release();
            }
        });
        let router = self.outside.router.clone();
        let unforwarded = std::thread::spawn(move || router.map(|router| router.close()));
        if !self.resources.stop_resources(STOP_RESOURCES_WITHIN) {
            warn!("resource", "not every resource stopped in time");
        }
        let _ = told.join();
        let _ = released.join();
        let _ = unforwarded.join();
        self.connections.close();
        self.resources.finish_saves();
        info!("server", "stopped");
        romevi_server::console::restore_terminal();
    }
}

/// server.toml in the current folder, else next to the program (opened by double-click).
fn find_config() -> Option<PathBuf> {
    let here = env::current_dir()
        .ok()
        .map(|folder| folder.join(CONFIG_FILE));
    let beside = env::current_exe()
        .ok()
        .and_then(|program| program.parent().map(|folder| folder.join(CONFIG_FILE)));
    [here, beside]
        .into_iter()
        .flatten()
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What server.toml sets is there when a script's first line runs, voice too: the server
    /// refuses to turn voice on once its resources run.
    #[test]
    fn voice_is_on_before_the_resources_start() {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let folder = env::temp_dir().join(format!("romevi-serve-{}", u64::from_le_bytes(random)));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join(CONFIG_FILE),
            "[server]\ndevelopment = true\n[voice]\nradius = 30\n",
        )
        .unwrap();
        let mut settings =
            Settings::load(&folder.join(CONFIG_FILE), &romevi_server::console::REGISTRY).unwrap();
        std::fs::create_dir_all(&settings.resources).unwrap();
        if let Some(data) = settings.world_database.parent() {
            std::fs::create_dir_all(data).unwrap();
        }
        let server = Server::bind(ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        configure(
            &server,
            &mut settings,
            "Test",
            None,
            romevi_server::Assets::default(),
        )
        .unwrap();
        assert!(server.set_voice(30.0).is_err(), "voice is on already");
        drop(server);
        // The database may still be open in the resources' thread: the folder is left then.
        let _ = std::fs::remove_dir_all(&folder);
    }
}
