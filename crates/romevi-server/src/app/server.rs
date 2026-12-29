// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server: how it is started ([`ServerOptions`]), bound, run and closed ([`Closer`]).
use crate::{
    app::{Hub, Lobby, lobby::Counts},
    identity::auth,
    net::{
        accept::accept,
        connection::{MOST_CONNECTIONS, word},
        datagrams,
        load::Load,
        voice::Whereabouts,
    },
    store::world_file::WorldFile,
    world,
};
use romevi_quic::{Close, Direct, Endpoint, Fingerprint, Identity};
use romevi_session::{MAX_PLAYERS, PLAYER_CEILING, PLAYER_FLOOR, validate_key};
#[cfg(test)]
use std::thread;
use std::{
    io,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

/// How a server is started: where it listens, how many players it seats, and its join key.
pub struct ServerOptions {
    /// The UDP address the QUIC endpoint binds.
    pub listen: SocketAddr,
    /// Player slots, [`PLAYER_FLOOR`] to [`PLAYER_CEILING`].
    pub capacity: usize,
    /// The join key of a server without player accounts: empty (an open server, loopback only)
    /// or 16 to 64 characters. An account server has none (it is cleared).
    pub key: String,
}

/// The server: what the binary and the tests hold. Dropping it closes every connection.
pub struct Server {
    pub(crate) shared: Arc<Hub>,
}

/// Where the server is served, and the key it answers with.
type Bound = (Endpoint, Fingerprint);

/// Everything the server's threads share, before anything is served.
fn hub_of(options: ServerOptions, account_only: bool, (endpoint, server_key): Bound) -> Hub {
    let lobby = Lobby::new();
    Hub {
        address: endpoint.local_addr().unwrap_or(options.listen),
        public_name: Default::default(),
        portal_id: Default::default(),
        account_only: AtomicBool::new(account_only),
        world_store: Default::default(),
        world_file: Default::default(),
        data: Default::default(),
        personal_vehicles: Default::default(),
        money: Default::default(),
        money_was_off: Default::default(),
        staff: Default::default(),
        ammo: Default::default(),
        known_models: Default::default(),
        looks: Default::default(),
        guard: Default::default(),
        flag_store: Default::default(),
        require_launcher: AtomicBool::new(account_only),
        development: AtomicBool::new(false),
        launchers: Default::default(),
        removals: Default::default(),
        refused: Default::default(),
        capacity: AtomicUsize::new(options.capacity),
        slot_limit: AtomicUsize::new(MAX_PLAYERS),
        load: Load::default(),
        traffic: Default::default(),
        profiling: Default::default(),
        key: options.key,
        endpoint,
        server_key,
        links: Default::default(),
        many: Default::default(),
        turnstile: Default::default(),
        threads: Default::default(),
        vouched: Default::default(),
        stream_workers: AtomicUsize::new(0),
        arrivals: Default::default(),
        counts: Counts::of(&lobby),
        whereabouts: Whereabouts::of(&lobby),
        lobby: Mutex::new(lobby),
        accounts: Default::default(),
        resources: Default::default(),
        voice: Default::default(),
        playing: Default::default(),
        permissions: Default::default(),
        console: Default::default(),
        operators: Default::default(),
        convars: Default::default(),
        secret_variables: Default::default(),
        config_directory: Default::default(),
        presence: Default::default(),
        body_poses: Default::default(),
        profiles: Default::default(),
        blobs: Default::default(),
        wishes: Default::default(),
        mods: Default::default(),
        streamed: Default::default(),
        asset_states: Default::default(),
        asset_pace: Default::default(),
        recordings: Default::default(),
        scope: Default::default(),
        streams: Default::default(),
        started: Instant::now(),
        restarts: Default::default(),
        reach: Default::default(),
        owner_relays: Default::default(),
    }
}

impl Server {
    /// A server without player accounts, with a new random key of its own.
    pub fn bind(options: ServerOptions) -> io::Result<Self> {
        Self::bind_access(options, false, &fresh_identity()?, Direct::All)
    }

    /// A server whose players sign in with portal accounts, with a new random key of its own.
    pub fn bind_accounts(options: ServerOptions) -> io::Result<Self> {
        Self::bind_accounts_as(options, &fresh_identity()?)
    }

    /// [`Server::bind_accounts`] with the server's own key (kept in `db/profiles.redb`).
    pub fn bind_accounts_as(options: ServerOptions, identity: &Identity) -> io::Result<Self> {
        Self::bind_accounts_with(options, identity, Direct::All)
    }

    /// [`Server::bind_accounts_as`], and who may reach the server directly rather than through
    /// a relay: [`Direct::Local`] behind relays with `sv_relay_direct off`.
    pub fn bind_accounts_with(
        mut options: ServerOptions,
        identity: &Identity,
        direct: Direct,
    ) -> io::Result<Self> {
        options.key.clear();
        Self::bind_access(options, true, identity, direct)
    }

    /// The checks every server passes before its endpoint opens.
    pub(crate) fn bind_access(
        options: ServerOptions,
        account_only: bool,
        identity: &Identity,
        direct: Direct,
    ) -> io::Result<Self> {
        if !(PLAYER_FLOOR..=PLAYER_CEILING).contains(&options.capacity) {
            return Err(invalid(&format!(
                "capacity must be {PLAYER_FLOOR} to {PLAYER_CEILING} players, not {}",
                options.capacity
            )));
        }
        if validate_key(&options.key).is_err() {
            return Err(invalid("invalid server key"));
        }
        // An open server (no key, no accounts) is for this PC only.
        if !account_only
            && options.key.is_empty()
            && !options.listen.ip().to_canonical().is_loopback()
        {
            return Err(invalid(
                "a server without accounts that others can reach needs a key of 16 to 64 characters",
            ));
        }
        let endpoint = Endpoint::server(options.listen, identity, quic_config(direct))?;
        Ok(Self::on(
            options,
            account_only,
            (endpoint, identity.fingerprint()),
        ))
    }

    /// A server (no accounts) on an in-memory link: a test's lossy network.
    #[cfg(test)]
    pub(crate) fn bind_on(options: ServerOptions, link: romevi_quic::MemoryLink) -> Self {
        let identity = fresh_identity().expect("a server key");
        let endpoint =
            Endpoint::server_on(link, &identity, quic_config(Direct::All)).expect("endpoint");
        Self::on(options, false, (endpoint, identity.fingerprint()))
    }

    /// The server's state before anything is served.
    pub(crate) fn on(
        options: ServerOptions,
        account_only: bool,
        bound: (Endpoint, Fingerprint),
    ) -> Self {
        Self {
            shared: Arc::new(hub_of(options, account_only, bound)),
        }
    }

    /// Profiles and sign-in. They learn the server's key first, so a ticket made for another
    /// server is refused. Only the first call counts.
    pub fn set_accounts(&self, accounts: auth::Auth) {
        accounts.set_server_key(&self.shared.server_key.to_string());
        let id = self.shared.portal_id.read();
        accounts
            .door
            .set_server(id.unwrap_or_else(|e| e.into_inner()).clone());
        let _ = self.shared.accounts.set(accounts);
    }

    /// From now on every seat needs a live launcher lease; there is no way back.
    pub fn require_launcher(&self) {
        self.shared.require_launcher.store(true, Ordering::Release);
    }

    /// A development server (`development_mode`): players without an account (the `bot`
    /// command's headless players) are let in beside the signed-in ones, and no launcher lease
    /// is asked for. Only for a server that listens on this PC; call it before serving.
    pub fn develop(&self) -> io::Result<()> {
        if !self.local_addr()?.ip().to_canonical().is_loopback() {
            return Err(invalid(
                "a development server listens on this PC only (listen = \"127.0.0.1:46060\" under [network])",
            ));
        }
        self.shared.require_launcher.store(false, Ordering::Release);
        self.shared.development.store(true, Ordering::Release);
        Ok(())
    }

    /// The shared world, the players' money, their own vehicles, their kept looks, their persisted data, their
    /// attribute ranks and their flags, all in the database at `path`.
    pub fn set_world(&self, path: &std::path::Path, weather: Option<u32>) -> anyhow::Result<()> {
        let wall = crate::app::hub::wall_clock();
        let stored = crate::store::world::open(path, weather, wall, world::service::NOON)?;
        let world = world::Service::new(stored.id, stored.anchor, stored.start, stored.weather)?;
        if self.shared.world_store.set(world).is_err() {
            anyhow::bail!("the shared world is already configured");
        }
        let file = &WorldFile::open(path)?;
        if self.shared.world_file.set(Arc::clone(file)).is_err() {
            anyhow::bail!("the world file is already configured");
        }
        let money = crate::app::money::Store::open(file)?;
        if self.shared.money.set(money).is_err() {
            anyhow::bail!("the money store is already configured");
        }
        let vehicles = crate::app::personal_vehicles::Store::open(file)?;
        let vehicles = crate::app::personal_vehicles::PersonalVehicles::load(vehicles)?;
        if self.shared.personal_vehicles.set(vehicles).is_err() {
            anyhow::bail!("the personal vehicles are already configured");
        }
        self.shared.open_flags(file)?;
        let looks = crate::app::looks::Store::open(file)?;
        if self.shared.looks.set(looks).is_err() {
            anyhow::bail!("the looks store is already configured");
        }
        let data = crate::store::player_data::Store::open(file)?;
        if self.shared.data.player_data.set(data).is_err() {
            anyhow::bail!("the players' data store is already configured");
        }
        let ranks = crate::store::attribute_ranks::Store::open(file)?;
        if self.shared.data.attribute_ranks.set(ranks).is_err() {
            anyhow::bail!("the attribute ranks store is already configured");
        }
        let ammo = crate::store::ammo::Store::open(file)?;
        if self.shared.ammo.set(ammo).is_err() {
            anyhow::bail!("the ammunition store is already configured");
        }
        let staff = crate::store::staff::Store::open(file)?;
        if self.shared.staff.set(staff).is_err() {
            anyhow::bail!("the staff's notes are already configured");
        }
        let models = crate::store::known_models::Store::open(file)?;
        self.shared.know_models(&models.load()?);
        if self.shared.known_models.set(models).is_err() {
            anyhow::bail!("the known models store is already configured");
        }
        Ok(())
    }

    /// The UDP address the server listens on (the real port when it was asked for port 0).
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.shared.endpoint.local_addr()
    }

    /// Logs the room the system gave the UDP socket, with a warning when it is less than asked.
    pub fn report_socket_buffers(&self) {
        crate::net::socket_buffers::report(self.shared.endpoint.socket_buffers());
    }

    /// Applies `players.connections_per_address` of server.toml: from now on at most
    /// that many connections from one address, refused in the handshake. Nothing when it is off.
    pub fn limit_connections_per_address(&self, variables: &[(String, String)]) {
        if let Some(limit) = crate::net::address_limit::read(variables) {
            self.shared.endpoint.limit_connections_per_ip(limit);
            info!("server", "at most {limit} connections from one address");
        }
    }

    /// Applies `server.threads` of server.toml: the most threads that answer the players.
    /// Before the server serves.
    pub fn set_threads(&self, variables: &[(String, String)]) {
        let set = crate::app::threads::read(variables).unwrap_or_default();
        self.shared.threads.store(set, Ordering::Release);
    }

    /// Applies `players.shared_addresses` of server.toml: the addresses listed may each
    /// hold the connections of every slot. A value the setting does not take stops the start.
    pub fn share_addresses(&self, variables: &[(String, String)]) -> anyhow::Result<()> {
        let networks = crate::net::shared_addresses::read(variables).map_err(anyhow::Error::msg)?;
        if networks.is_empty() {
            return Ok(());
        }
        let listed: Vec<String> = networks.iter().map(ToString::to_string).collect();
        self.shared.endpoint.share_addresses(networks);
        self.shared
            .follow_slots(self.shared.capacity.load(Ordering::Acquire));
        info!(
            "server",
            "shared addresses (a proxy's): {}; each may hold every slot's connections",
            listed.join(" ")
        );
        Ok(())
    }

    /// The server's key: what the portal lists and games pin.
    pub fn server_key(&self) -> Fingerprint {
        self.shared.server_key
    }

    /// What closes every connection when the server stops ([`Closer::close`]).
    pub fn closer(&self) -> Closer {
        Closer(self.shared.endpoint.clone())
    }

    /// Serve until the endpoint is closed.
    pub fn run(&self) -> io::Result<()> {
        if self.shared.account_only.load(Ordering::Acquire) && self.shared.accounts.get().is_none()
        {
            return Err(invalid("account access needs an accounts database"));
        }
        datagrams::start(&self.shared)?;
        accept(&self.shared)
    }

    /// Serve connections on threads of their own (tests).
    #[cfg(test)]
    pub(crate) fn serve_in_background(&self) {
        datagrams::start(&self.shared).expect("the lanes");
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || accept(&shared));
    }
}

/// The transport as a server uses it: room for [`MOST_CONNECTIONS`]. `direct`: who may reach
/// it without a relay.
fn quic_config(direct: Direct) -> romevi_quic::Config {
    let mut config = romevi_quic::Config::server();
    config.limits.max_connections = MOST_CONNECTIONS;
    config.limits.direct = direct;
    config
}

/// An `InvalidInput` error: options or setup the server cannot start with.
pub(crate) fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned())
}

/// Closing the server: every connection is closed with [`Close::Stopping`], so the games start
/// reconnecting at once.
pub struct Closer(Endpoint);

impl Closer {
    /// Closes every connection and refuses new ones; the last packets go meanwhile.
    pub fn close(&self) {
        self.0.close(Close::Stopping.code(), word(Close::Stopping));
    }

    /// Waits at most a second for the last packets to go.
    pub fn wait(&self) {
        self.0
            .wait_idle(Some(Instant::now() + Duration::from_secs(1)));
    }
}

/// A server dropped (a test's end) closes its connections.
impl Drop for Server {
    fn drop(&mut self) {
        self.shared.guard.stop();
        self.shared
            .endpoint
            .close(Close::Stopping.code(), word(Close::Stopping));
    }
}

/// A server key of its own, new each time.
pub(crate) fn fresh_identity() -> io::Result<Identity> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|error| io::Error::other(error.to_string()))?;
    Identity::from_seed(&seed).map_err(io::Error::other)
}

impl Server {
    /// The server's owner (the portal account that holds the license): always an admin. Never
    /// stored: it comes from the license's lease at every start.
    pub fn set_owner(&self, owner: Option<String>) {
        self.shared
            .permissions
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .set_owner(owner);
    }

    /// The zones server.toml keeps free of the game's street events.
    pub fn set_event_zones(&self, zones: Vec<crate::config::EventZone>) {
        for zone in zones {
            self.shared.add_event_zone(crate::app::events::OWNER, zone);
        }
    }

    /// The ACEs and principals server.toml set up; the owner stays as it was.
    pub fn set_permissions(&self, permissions: romevi_script::ace::Permissions) {
        self.shared
            .permissions
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .replace(permissions);
    }
}
