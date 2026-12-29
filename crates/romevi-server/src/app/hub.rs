// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What every thread of the server shares ([`Hub`]), and the world under its one lock
//! ([`Hub::world`]).
use crate::{
    app::{Lobby, Seat, catalog},
    identity::{auth, launcher, moderation},
    net::{connection::Links, load::Load, traffic::Traffic, voice},
    portal::profiles,
    resources,
    world::{self, Moment},
};
use romevi_quic::{Close, Endpoint, Fingerprint};
use romevi_session::{FREE_ROAM_WITHIN, PlayerId};

/// Seconds in a minute.
const SECONDS_PER_MINUTE: u64 = 60;
/// How often the syncs look at every player's launcher lease: a seat whose launcher closed is
/// freed at most this much later, unless a join or a request comes first.
pub(crate) const LEASES_EVERY: Duration = Duration::from_millis(250);
use std::{
    collections::BTreeMap,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

/// What the server keeps for its resources, and the copies of all it keeps. Each once set.
#[derive(Default)]
pub(crate) struct Data {
    /// The resources' database (`Database` in scripts), once the server opened it.
    pub(crate) database: std::sync::OnceLock<Arc<crate::store::database::Database>>,
    /// The copies kept of the server's data, once it has a folder.
    pub(crate) backups: std::sync::OnceLock<Arc<crate::store::backups::Backups>>,
    /// The players' persisted data (`player:SetData(.., { persist = true })`), once set.
    pub(crate) player_data: std::sync::OnceLock<crate::store::player_data::Store>,
    /// The character attribute ranks kept for accounts (`player:SetAttributeRank`), once set.
    pub(crate) attribute_ranks: std::sync::OnceLock<crate::store::attribute_ranks::Store>,
}

/// What every thread of the server shares.
pub(crate) struct Hub {
    /// The name players see; the console may change it.
    pub(crate) public_name: std::sync::RwLock<Option<String>>,
    /// The server's id on the portal, from its license lease.
    pub(crate) portal_id: std::sync::RwLock<Option<String>>,
    /// Players sign in with portal accounts, and there is no join key.
    pub(crate) account_only: AtomicBool,
    /// The world database, once set.
    pub(crate) world_store: std::sync::OnceLock<world::Service>,
    /// The world file, once set: what its stores change is written behind them.
    pub(crate) world_file: std::sync::OnceLock<Arc<crate::store::world_file::WorldFile>>,
    /// The players' own vehicles, once set.
    pub(crate) personal_vehicles:
        std::sync::OnceLock<crate::app::personal_vehicles::PersonalVehicles>,
    /// The players' money, once set.
    pub(crate) money: std::sync::OnceLock<crate::app::money::Store>,
    /// So many play that the games are asked for fewer syncs (`crate::world::pace::many`).
    pub(crate) many: AtomicBool,
    /// The server kept no money at the last look (`Hub::follow_money`).
    pub(crate) money_was_off: AtomicBool,
    /// The resources' database, what is kept of players for them, and the backups.
    pub(crate) data: Data,
    /// What the server keeps for the anti-cheat, and its process.
    pub(crate) guard: Arc<crate::guard::Guard>,
    /// The records of the anti-cheat's flags, once set.
    pub(crate) flag_store: std::sync::OnceLock<crate::store::flags::Store>,
    /// The staff's notes on players and what was done to them, once set.
    pub(crate) staff: std::sync::OnceLock<crate::store::staff::Store>,
    /// The players' ammunition between their visits.
    pub(crate) ammo: std::sync::OnceLock<crate::store::ammo::Store>,
    /// The models of the games' own population, kept with the world.
    pub(crate) known_models: std::sync::OnceLock<crate::store::known_models::Store>,
    /// The looks kept for accounts, once set.
    pub(crate) looks: std::sync::OnceLock<crate::app::looks::Store>,
    /// Every seat needs a live launcher lease. Never turned off once serving (a development
    /// server is started without it); account servers want it from the start.
    pub(crate) require_launcher: AtomicBool,
    /// A development server (`development_mode`): on this PC only, unlicensed, and players
    /// without an account (headless bots) are let in. Set before serving, never turned off.
    pub(crate) development: AtomicBool,
    /// The launchers' leases.
    pub(crate) launchers: launcher::Registry,
    /// Why a connection's seat was taken, told on its next request.
    pub(crate) removals: moderation::Pending,
    /// The refused joins said on the console lately.
    pub(crate) refused: crate::app::comings::Refused,
    /// Player slots now; the console may change it.
    pub(crate) capacity: AtomicUsize,
    /// The most slots the license allows.
    pub(crate) slot_limit: AtomicUsize,
    /// What the syncs cost.
    pub(crate) load: Load,
    /// The bytes each lane sent and received.
    pub(crate) traffic: Arc<Traffic>,
    /// The resources' figures and recordings.
    pub(crate) profiling: resources::profiling::Published,
    /// The join key; empty on account servers and open servers.
    pub(crate) key: String,
    /// The QUIC endpoint.
    pub(crate) endpoint: Endpoint,
    /// The server's key: its certificate's fingerprint.
    pub(crate) server_key: Fingerprint,
    /// The connections that hold seats: read for every datagram, changed as players come and go.
    pub(crate) links: std::sync::RwLock<Links>,
    /// The order in which the syncs' decisions are carried out.
    pub(crate) turnstile: super::turnstile::Turnstile,
    /// The most threads that answer the players (`server.threads`); 0: as the
    /// processors allow (`threads::lanes`).
    pub(crate) threads: AtomicUsize,
    /// The connections counted by their player's profile instead of their address.
    pub(crate) vouched: crate::net::vouched::Vouched,
    /// Streams being served now.
    pub(crate) stream_workers: AtomicUsize,
    /// The players connecting while resources decide (`app::arrivals`). Taken before the
    /// world's lock when both are, never under it.
    pub(crate) arrivals: Mutex<crate::app::arrivals::Desk>,
    /// The world and its seats, under the server's one lock ([`Hub::world`]). While it is held
    /// a thread may take a seat's viewer lock, the links', the launchers' or the removals' lock,
    /// and read the convars or the permissions; never the other way round. The push streams'
    /// lock (`streams`) is never taken under it, and no script or resource step runs under it
    /// (scripts take it themselves).
    pub(crate) lobby: Mutex<Lobby>,
    /// What the world counts of itself, read without its lock.
    pub(crate) counts: super::lobby::Counts,
    /// Profiles and sign-in, once set.
    pub(crate) accounts: std::sync::OnceLock<auth::Auth>,
    /// The resources, once set.
    pub(crate) resources: std::sync::OnceLock<resources::Service>,
    /// The voice recordings played to players (`net::voice::playing`).
    pub(crate) playing: voice::Playing,
    /// Where everyone is, for voice.
    pub(crate) whereabouts: voice::Whereabouts,
    /// The voice relay, once set.
    pub(crate) voice: std::sync::OnceLock<Mutex<voice::Relay>>,
    /// ACEs, principals and the owner.
    pub(crate) permissions: romevi_script::ace::Aces,
    /// What the console lists and completes.
    pub(crate) console: std::sync::RwLock<catalog::Catalog>,
    /// The server variables.
    pub(crate) convars: romevi_script::Convars,
    /// Who may use the console from elsewhere than the server's window, and how they prove it.
    pub(crate) operators: super::operators::Operators,
    /// The variables whose values the console never shows, whatever their names.
    pub(crate) secret_variables: std::sync::RwLock<std::collections::BTreeSet<String>>,
    /// The folder server.toml is in.
    pub(crate) config_directory: std::sync::OnceLock<std::path::PathBuf>,
    /// The Discord presence resources set, by player.
    pub(crate) presence: Mutex<BTreeMap<u64, serde_json::Value>>,
    /// The scripts' profile calls to the portal.
    pub(crate) profiles: profiles::Broker,
    /// The running pages' files by hash: what `BLOB` serves.
    pub(crate) blobs: std::sync::RwLock<Arc<BTreeMap<String, Arc<Vec<u8>>>>>,
    /// What the server wants of players, for their launchers to ask before a join.
    pub(crate) wishes: std::sync::RwLock<Arc<crate::world::wishes::Told>>,
    /// The server's mods (`crate::mods`): the set players join with.
    pub(crate) mods: crate::mods::Board,
    /// The running resources' streamed assets: what `ASSETS` and `ASSET` serve.
    pub(crate) streamed: std::sync::RwLock<Arc<resources::assets::Published>>,
    /// What each player's game last said about the assets.
    pub(crate) asset_states: Mutex<resources::assets::States>,
    /// The recordings of players under way, once the resources' host made them: what the capture
    /// streams write to (`net::capture`).
    pub(crate) recordings: std::sync::OnceLock<resources::recordings::Shared>,
    /// Every connection's asset downloads together (`assets_download_kib_total`).
    pub(crate) asset_pace: Mutex<resources::assets::pacing::Bucket>,
    /// The players' newest body poses and what each game was passed of them. Its lock is taken
    /// alone: never under the world's lock or a viewer's.
    pub(crate) body_poses: Mutex<world::body_poses::board::Board>,
    /// What each game was shown at its last view: the looks it is told follow it
    /// (`world::views::Scope`). Its lock is taken last: under the world's, never with a
    /// viewer's or the streams'.
    pub(crate) scope: Mutex<world::views::Scope>,
    /// Explosions, projectiles and fires.
    /// Each player's push stream channel, with the number of the connection it belongs to.
    pub(crate) streams: Mutex<BTreeMap<PlayerId, (u64, resources::push_queue::PushSender)>>,
    /// When the server started: the origin of its clock.
    pub(crate) started: Instant,
    /// How the program starts again (`restart_server`), and whether it was asked to.
    pub(crate) restarts: crate::app::restart::Restarts,
    /// The address the endpoint is bound to.
    pub(crate) address: SocketAddr,
    /// Reaching the server: the home network's port, the router's forward and the address
    /// outside.
    pub(crate) reach: crate::app::reach::Reachability,
    /// The relays the owner hosts (`sv_relay`): each one's link, and where players connect.
    pub(crate) owner_relays: crate::app::owner_relay::Relays,
}

/// How long the resources' last statements have when the server stops.
const LAST_STATEMENTS_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

/// The wall clock in whole Unix seconds; 0 before 1970.
pub(crate) fn wall_clock() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
thread_local! {
    /// How many times this thread took the world's lock through [`Hub::world`]: the tests count
    /// what one sync costs with it.
    static WORLD_LOCKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Whether this thread holds the world's lock through [`Hub::world`] now.
    static WORLD_HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The world's lock held by this thread, in the tests: taking it again on the same thread (which
/// outside the tests waits forever, and every other thread with it) fails the test at once.
#[cfg(test)]
struct WorldHeld;

#[cfg(test)]
impl WorldHeld {
    fn enter() -> Self {
        let again = WORLD_HELD.with(|held| held.replace(true));
        assert!(
            !again,
            "the world's lock was taken again on the thread that holds it: a deadlock"
        );
        Self
    }
}

#[cfg(test)]
impl Drop for WorldHeld {
    fn drop(&mut self) {
        WORLD_HELD.with(|held| held.set(false));
    }
}

/// The world's lock, held ([`Hub::lock_world`]).
pub(crate) struct WorldLock<'hub> {
    /// The world, locked; dropped before `_held`.
    lobby: std::sync::MutexGuard<'hub, Lobby>,
    /// This thread holds the world's lock, in the tests.
    #[cfg(test)]
    _held: WorldHeld,
}

impl std::ops::Deref for WorldLock<'_> {
    type Target = Lobby;

    fn deref(&self) -> &Lobby {
        &self.lobby
    }
}

impl std::ops::DerefMut for WorldLock<'_> {
    fn deref_mut(&mut self) -> &mut Lobby {
        &mut self.lobby
    }
}

/// How many times this thread took the world's lock through [`Hub::world`] so far.
#[cfg(test)]
pub(crate) fn world_locks() -> usize {
    WORLD_LOCKS.with(std::cell::Cell::get)
}

impl Hub {
    /// Run `rule` on the world under its one lock: what it gave back.
    pub(crate) fn world<T>(&self, rule: impl FnOnce(&mut Lobby) -> T) -> T {
        #[cfg(test)]
        WORLD_LOCKS.with(|count| count.set(count.get() + 1));
        rule(&mut self.lock_world())
    }

    /// The world's lock, held until the guard is dropped: for a step that does more than one
    /// rule's work under it. Nothing that may take it again runs while it is held.
    pub(crate) fn lock_world(&self) -> WorldLock<'_> {
        #[cfg(test)]
        let held = WorldHeld::enter();
        WorldLock {
            lobby: self.lobby.lock().unwrap_or_else(|e| e.into_inner()),
            #[cfg(test)]
            _held: held,
        }
    }

    /// The moment a rule runs at: now, the server's clock and whether players must be spawned.
    pub(crate) fn moment(&self) -> Moment {
        Moment {
            now: Instant::now(),
            clock: self.clock(),
            requires_spawn: self.requires_spawn(),
        }
    }

    /// The player's principals: `player.<id>` and their identifiers
    /// (`identifier.account:<portal account>`, `identifier.romevi:<profile>`), in the order
    /// `player:GetIdentifiers()` gives them.
    pub(crate) fn principals(&self, id: PlayerId, seat: &Seat) -> Vec<String> {
        let mut list = vec![format!("player.{}", id.get())];
        if let Some(account) = &seat.account {
            list.push(format!("identifier.account:{account}"));
        }
        if let Some(profile) = seat.profile {
            list.push(format!("identifier.romevi:{profile}"));
        }
        list
    }

    /// The player is in `group.admin`: the server's owner, or made a member of it.
    pub(crate) fn is_admin(&self, id: PlayerId, seat: &Seat) -> bool {
        self.permissions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .member(&self.principals(id, seat), romevi_script::ace::ADMINS)
    }

    /// A script's `player:GetProfile` call for `player`: their portal account goes with it to the
    /// portal (profiles.rs).
    pub(crate) fn profile_call(&self, player: u64, id: u64, fields: Vec<String>) {
        let account = self.world(|lobby| lobby.seats.get(&PlayerId::new(player))?.account.clone());
        // The names every server gets, as the portal said them when the player signed in.
        let known = account
            .as_deref()
            .and_then(|account| self.accounts.get()?.names.of(account))
            .map(|proved| proved.values(&fields))
            .unwrap_or_default();
        self.profiles.ask(profiles::Call {
            player,
            id,
            fields,
            account,
            known,
        });
    }

    /// The portal accounts of the players connected now, each once.
    pub(crate) fn playing_accounts(&self) -> Vec<String> {
        let Ok(lobby) = self.lobby.lock() else {
            return Vec::new();
        };
        let accounts: std::collections::BTreeSet<String> = lobby
            .seats
            .values()
            .filter(|seat| seat.left.is_none() && seat.connection != 0)
            .filter_map(|seat| seat.account.clone())
            .collect();
        accounts.into_iter().collect()
    }

    /// Whether a player enters the world only once a resource spawned them: on an account
    /// server, and on any server running resources.
    pub(crate) fn requires_spawn(&self) -> bool {
        self.account_only.load(Ordering::Acquire) || self.resources.get().is_some()
    }

    /// The last save, when the server stops: returns once the profiles and the world are on the
    /// disk, however long it takes.
    pub(crate) fn finish_saves(&self) {
        if let Some(accounts) = self.accounts.get() {
            accounts.store().finish();
        }
        if let Some(file) = self.world_file.get() {
            file.finish();
        }
        // Last: a database that hangs must not cost the others their save.
        if let Some(database) = self.data.database.get()
            && !database.finish(LAST_STATEMENTS_WITHIN)
        {
            warn!(
                "server",
                "the resources' database did not finish the last statements in time"
            );
        }
    }

    /// The players' persisted data. A server given no world file keeps it in memory.
    pub(crate) fn player_data(&self) -> &crate::store::player_data::Store {
        self.data.player_data.get_or_init(|| {
            crate::store::player_data::Store::memory()
                .unwrap_or_else(|error| panic!("an in-memory database: {error}"))
        })
    }

    /// The character attribute ranks kept for accounts. A server given no world file keeps them
    /// in memory.
    pub(crate) fn attribute_ranks(&self) -> &crate::store::attribute_ranks::Store {
        self.data.attribute_ranks.get_or_init(|| {
            crate::store::attribute_ranks::Store::memory()
                .unwrap_or_else(|error| panic!("an in-memory database: {error}"))
        })
    }

    /// Every seat needs a live launcher lease.
    pub(crate) fn requires_launcher(&self) -> bool {
        self.require_launcher.load(Ordering::Acquire)
    }

    /// The seat's launcher lease is live (and was opened for its profile).
    pub(crate) fn lease_live(&self, seat: &Seat) -> bool {
        seat.link
            .launcher
            .as_deref()
            .is_some_and(|lease| self.launchers.valid(lease, seat.profile))
    }

    /// Free what should not be kept any more: seats past their grace time, games that never
    /// reached free roam, and (when the launcher is required) seats without a live lease.
    /// Called with the lobby's lock held, before seats are looked at.
    pub(crate) fn expire_lobby(&self, lobby: &mut Lobby) {
        self.expire_lobby_at(lobby, Instant::now());
    }

    /// [`Hub::expire_lobby`] at `now`. The seats' grace and their wait for free roam are walked
    /// only once one can be due (`World::expiry_due`); the launcher leases, which end outside the
    /// lobby, are looked at every time.
    pub(crate) fn expire_lobby_at(&self, lobby: &mut Lobby, now: Instant) {
        self.expire_seats(lobby, now);
        self.free_unleased(lobby);
    }

    /// [`Hub::expire_lobby_at`] for a sync, of which there are thousands a second: every
    /// player's lease is looked at only every [`LEASES_EVERY`], so a sync costs the same however
    /// many players there are. The syncing player's own lease is looked at apart, every time.
    pub(crate) fn expire_for_sync(&self, lobby: &mut Lobby, now: Instant) {
        self.expire_seats(lobby, now);
        if lobby.next_lease_walk.is_none_or(|next| now >= next) {
            lobby.next_lease_walk = Some(now + LEASES_EVERY);
            self.free_unleased(lobby);
        }
    }

    /// The seats past their grace, and the games that never reached free roam, once one can be.
    fn expire_seats(&self, lobby: &mut Lobby, now: Instant) {
        if lobby.expiry_due(now) {
            lobby.expire(now);
            self.free_stuck(lobby, now);
            lobby.plan_expiry(now);
        }
    }

    /// Let go of the games that did not reach free roam within [`FREE_ROAM_WITHIN`].
    fn free_stuck(&self, lobby: &mut Lobby, now: Instant) {
        let stuck: Vec<(PlayerId, u64)> = lobby
            .seats
            .iter()
            .filter(|(_, seat)| {
                seat.left.is_none()
                    && seat.loaded.is_none()
                    && now.saturating_duration_since(seat.waiting) >= FREE_ROAM_WITHIN
            })
            .map(|(id, seat)| (*id, seat.connection))
            .collect();
        for (id, connection) in stuck {
            warn!(
                "player",
                "{} did not reach free roam within {} minutes: removed (player {})",
                lobby.name(id),
                FREE_ROAM_WITHIN.as_secs() / SECONDS_PER_MINUTE,
                id.get()
            );
            self.removals
                .remove(connection, moderation::Removal::Story, None);
            self.hang_up(connection, Close::Story);
            lobby.remove(id);
        }
    }

    /// When the launcher is required: free the seats without a live lease.
    fn free_unleased(&self, lobby: &mut Lobby) {
        if self.requires_launcher() {
            let unleased: Vec<(PlayerId, u64)> = lobby
                .seats
                .iter()
                .filter(|(_, seat)| !self.lease_live(seat))
                .map(|(id, seat)| (*id, seat.connection))
                .collect();
            for (id, connection) in unleased {
                // One its launcher closed freed the seat then: this lease was lost.
                info!(
                    "player",
                    "lost the connection to {} and their launcher: the seat is free",
                    lobby.who(id)
                );
                self.hang_up(connection, Close::Launcher);
                lobby.remove(id);
            }
        }
    }

    /// The console never shows variable `name`'s value from now on.
    pub(crate) fn hide_variable(&self, name: &str) {
        let mut hidden = self
            .secret_variables
            .write()
            .unwrap_or_else(|e| e.into_inner());
        hidden.insert(name.to_owned());
    }

    /// Whether variable `name`'s value is never shown.
    pub(crate) fn keeps_secret(&self, name: &str) -> bool {
        let hidden = self.secret_variables.read();
        hidden.unwrap_or_else(|e| e.into_inner()).contains(name)
    }

    /// The server is called `name` from now on.
    pub(crate) fn rename(&self, name: String) {
        let mut known = self.public_name.write().unwrap_or_else(|e| e.into_inner());
        if known.as_ref() != Some(&name) {
            info!("setting", "the server is called {name} now");
            *known = Some(name);
        }
    }

    /// What the owner set for every game (population, fuel), from the convars.
    pub(crate) fn world_settings(&self) -> world::Settings {
        self.convars
            .read()
            .map(|convars| world::Settings::from_convars(&convars))
            .unwrap_or_else(|_| world::Settings::from_convars(&Default::default()))
    }

    /// The server's own radio station, from the convars.
    pub(crate) fn radio_station(&self) -> romevi_session::radio::Station {
        self.convars
            .read()
            .map(|convars| world::radio::station(&convars))
            .unwrap_or_default()
    }

    /// What exists in every game (the map, the places), from the convars.
    pub(crate) fn features(&self) -> world::features::Features {
        let mut features = self
            .convars
            .read()
            .map(|convars| world::features::Features::from_convars(&convars))
            .unwrap_or_default();
        // Voice is set once, before the first game joins.
        features.voice = self.voice.get().is_some();
        let many = self.many.load(Ordering::Relaxed);
        features.sync_every = world::pace::asked(self.sync_spacing(), many);
        // Without the server's money (`set money_enabled off`) there is no money HUD.
        features.with_money(self.money_settings().enabled)
    }

    /// The owner's rule for a dead player's respawn (`crate::world::respawns`).
    pub(crate) fn respawn_rule(&self) -> world::respawns::Rule {
        let on = self
            .features()
            .switch(world::respawns::SYSTEM)
            .unwrap_or_default();
        self.convars
            .read()
            .map(|convars| world::respawns::Rule::read(&convars, on))
            .unwrap_or_else(|_| world::respawns::Rule::read(&Default::default(), on))
    }
}

#[cfg(test)]
impl Hub {
    /// A resource's blast order, carried out as the script host does: for the tests.
    pub(crate) fn blast_order(&self, resource: &str, blast: romevi_script::Blast) {
        let timing = self.blast_timing();
        let decisions = self.world(|world| world.blast_order(resource, blast, timing));
        self.dispatch(decisions);
    }

    /// Resource `name` stopped, carried out as the script host does: for the tests.
    pub(crate) fn resource_stopped(&self, name: &str) {
        let decisions = self.world(|world| world.resource_stopped(name));
        self.dispatch(decisions);
    }

    /// A resource's `player.Health`, carried out as the script host does: for the tests.
    pub(crate) fn set_player_health(
        &self,
        id: romevi_session::PlayerId,
        health: f32,
    ) -> Result<(), &'static str> {
        let now = Instant::now();
        let decisions = self.world(|world| world.set_player_health(id, health, now))?;
        self.dispatch(decisions);
        Ok(())
    }
}
