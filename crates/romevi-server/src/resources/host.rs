// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::{
    catalog::{self, Bundle},
    entry, players, storage,
};
use romevi_script::{Outbound, Runtime, ScriptPlayer, ace};
use romevi_session::{
    Error, FRAME_LIMIT,
    packet::{self, ToClient, ToServer},
    push,
    resource::{self, Event},
};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
/// What a player's push stream sends next (`LISTEN`).
pub(crate) enum Outgoing {
    /// Event tokens, oldest first, as many as fit in one frame.
    Events(Vec<String>),
    /// Packets, one a line, at most `packet::MAX_PACKET` bytes.
    Packets(Vec<u8>),
    /// The player's world changed (their routing bucket, or its time, weather or population):
    /// the stream sends `romevi:world` again (`crate::buckets`).
    World,
}

/// To a player: a resource moved them to `[x, y, z]`.
const TELEPORT: &str = "romevi:teleport";
const NOT_PERMITTED: &str = "Command unavailable or not permitted.";
/// The most passes of one frame step: a chain of handlers that keeps answering itself goes on
/// in the next turn.
const MAX_PASSES: usize = 16;
/// The word a push frame of events starts with.
const EVENTS: &str = "EVENTS";

/// The resource host: the runtime, and everything the server keeps per player for the
/// resources. Used on the resource service's thread only (and by tests).
pub(super) struct Host {
    /// The server; none in tests without one.
    world: Option<std::sync::Weak<crate::Shared>>,
    /// Spawns waiting for their games.
    entries: entry::Entries,
    /// What the world is asked to do, until [`Host::outgoing`] hands it over.
    actions: Vec<WorldAction>,
    pub runtime: Runtime,
    /// The resources started, in start order (dependencies first). One that stopped stays
    /// until it starts again or a refresh replaces the list.
    pub bundles: Vec<Bundle>,
    /// Per known player: the events waiting for their game, oldest first.
    pub queues: BTreeMap<u64, VecDeque<Event>>,
    /// The players, as last handed over.
    players: BTreeMap<u64, ScriptPlayer>,
    /// The resources folder.
    root: PathBuf,
    /// The start list: as configured, then changed by the console's starts and stops.
    starts: Vec<String>,
    assets: catalog::Assets,
    /// The resources that did not load or start, and why.
    pub failed: Vec<(String, String)>,
    presence: BTreeMap<u64, serde_json::Value>,
    packets: BTreeMap<u64, (VecDeque<Vec<u8>>, usize)>,
    pushes: BTreeMap<u64, VecDeque<Instant>>,
    reports: BTreeMap<u64, VecDeque<Instant>>,
    published: Option<Vec<String>>,
    /// Per player: the connection its push stream was opened on, and the stream.
    pub listeners: BTreeMap<u64, (u64, mpsc::Sender<Outgoing>)>,
    in_world: std::collections::BTreeSet<u64>,
    pub(super) book: players::Players,
    pub(super) ui: super::ui_api::Ui,
    ui_maintained: Option<Instant>,
    /// Per player: the connection that holds their seat, as last seen.
    connections: BTreeMap<u64, u64>,
    /// Per player: when their `EVENT` requests within the last second came.
    events: BTreeMap<u64, VecDeque<Instant>>,
    /// What the resources printed, as `(resource, message)`.
    #[cfg(test)]
    pub(super) printed: Vec<(String, String)>,
}

/// What the host asks of the world (`resources::apply`).
pub(super) enum WorldAction {
    Moderate(crate::moderation::Command),
    /// A game confirmed its spawn, on `connection` (0 when none was recorded).
    Enter {
        player: u64,
        connection: u64,
        prepared: entry::Prepared,
    },
    /// Hide the player until spawned again.
    Despawn(u64),
    Teleport(u64, [f32; 3]),
    /// A fight rule, and the resource that set it.
    Fight(String, romevi_script::FightRule),
    /// An explosion, projectile or fire rule or order, and the resource that gave it.
    Blast(String, romevi_script::Blast),
}

impl Host {
    #[cfg(test)]
    pub fn with_starts(
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
    ) -> anyhow::Result<Self> {
        Self::with_world(root, database, starts, None)
    }

    #[cfg(test)]
    pub fn with_world(
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
        world: Option<std::sync::Weak<crate::Shared>>,
    ) -> anyhow::Result<Self> {
        Self::with_assets(root, database, starts, catalog::Assets::new(), world)
    }

    /// A host on the resources folder `root` and the database `database`, with the start
    /// list's resources started. Only a database that cannot be opened is an error: a resource
    /// that does not load or start is in [`Host::failed`].
    pub fn with_assets(
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
        assets: catalog::Assets,
        world: Option<std::sync::Weak<crate::Shared>>,
    ) -> anyhow::Result<Self> {
        warn_duplicates(&root);
        let loaded = catalog::load_with_assets(&root, &starts, &assets);
        let mut runtime = Runtime::new();
        if let Some(shared) = world.as_ref().and_then(std::sync::Weak::upgrade) {
            runtime.use_convars(Arc::clone(&shared.convars));
            runtime.use_permissions(Arc::clone(&shared.permissions));
        }
        let db = storage::open(&database)?;
        storage::install(&mut runtime, db, world.clone());
        // Everything is installed before a resource starts: scripts see it from their first
        // line.
        let book = players::Players::default();
        players::install(&mut runtime, Arc::clone(&book), world.clone());
        let ui = super::ui_api::Ui::default();
        super::ui_api::install(&mut runtime, Arc::clone(&ui), world.clone());
        let mut host = Self {
            world,
            entries: entry::Entries::default(),
            actions: Vec::new(),
            runtime,
            bundles: Vec::new(),
            queues: BTreeMap::new(),
            players: BTreeMap::new(),
            root,
            starts,
            assets,
            failed: Vec::new(),
            presence: BTreeMap::new(),
            packets: BTreeMap::new(),
            pushes: BTreeMap::new(),
            reports: BTreeMap::new(),
            published: None,
            listeners: BTreeMap::new(),
            in_world: std::collections::BTreeSet::new(),
            book,
            ui,
            ui_maintained: None,
            connections: BTreeMap::new(),
            events: BTreeMap::new(),
            #[cfg(test)]
            printed: Vec::new(),
        };
        host.start_loaded(loaded);
        Ok(host)
    }
    /// Start what loaded, dependencies first. A resource that fails to start, or whose
    /// dependency did, is flagged and left out; the others start regardless.
    fn start_loaded(&mut self, loaded: catalog::Loaded) {
        self.failed = loaded.failed;
        for bundle in loaded.bundles {
            let name = bundle.info.name.clone();
            let started = match bundle
                .manifest
                .dependencies
                .iter()
                .find(|d| !self.runtime.names().contains(*d))
            {
                Some(dependency) => {
                    Err(format!("it depends on `{dependency}`, which did not start"))
                }
                None => self
                    .runtime
                    .start(&bundle.scripts)
                    .map_err(|error| romevi_script::describe_failure(&name, &error)),
            };
            match started {
                Ok(()) => {
                    info!("resource", "{name} started{}", describe(&bundle));
                    self.bundles.push(bundle);
                }
                Err(reason) => self.failed.push((name, reason)),
            }
        }
        for (name, reason) in &self.failed {
            error!("resource", "{name} did not start: {reason}");
        }
    }

    /// Stop every running resource, dependants first: before the server closes.
    pub fn stop_all(&mut self) {
        for bundle in std::mem::take(&mut self.bundles).iter().rev() {
            let name = &bundle.info.name;
            match self.runtime.stop(name) {
                Ok(()) => info!("resource", "{name} stopped"),
                Err(error) => error!("resource", "{name} did not stop cleanly: {error}"),
            }
            self.stopped(name);
        }
    }

    /// The resources the console knows: running, failed, and the rest it could start; and the
    /// categories (`[core]`) in the resources folder.
    pub fn states(&self) -> (Vec<crate::console::ResourceState>, Vec<String>) {
        use crate::console::{ResourceState, State};
        let running = self.runtime.names();
        let index = catalog::Index::scan(&self.root);
        let mut names: std::collections::BTreeSet<String> = self.assets.keys().cloned().collect();
        for (name, folders) in &index.resources {
            if folders.iter().any(|folder| {
                self.root
                    .join(folder)
                    .join(romevi_script::manifest::FILE)
                    .is_file()
            }) {
                names.insert(name.clone());
            }
        }
        names.extend(running.iter().cloned());
        names.extend(self.failed.iter().map(|(name, _)| name.clone()));
        let resources = names
            .into_iter()
            .map(|name| {
                let state = if running.contains(&name) {
                    State::Running
                } else if let Some((_, why)) = self.failed.iter().find(|(n, _)| *n == name) {
                    State::Failed(why.clone())
                } else {
                    State::Stopped
                };
                let category = index
                    .resources
                    .get(&name)
                    .and_then(|folders| folders.first())
                    .and_then(|folder| folder.parent())
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .map(|parent| parent.to_string_lossy().replace('\\', "/"));
                ResourceState {
                    from_portal: self.assets.contains_key(&name),
                    name,
                    state,
                    category,
                }
            })
            .collect();
        (resources, index.categories.into_keys().collect())
    }
    /// The players now on the server, as resources see them: those who left are heard
    /// leaving, those who came are heard joining.
    pub fn players(&mut self, players: Vec<ScriptPlayer>) {
        let now: BTreeMap<u64, ScriptPlayer> = players
            .iter()
            .map(|player| (player.id, player.clone()))
            .collect();
        let leaving: Vec<u64> = self
            .players
            .keys()
            .filter(|id| !now.contains_key(id))
            .copied()
            .collect();
        if !leaving.is_empty() {
            // While the resources still know them.
            {
                let mut state = super::ui_api::lock(&self.ui);
                for id in &leaving {
                    state.registry.left(*id);
                }
            }
            self.ui_outgoing();
        }
        self.runtime.set_players(&players);
        for id in leaving {
            self.runtime.player_left(id);
            self.reports.remove(&id);
            let reason = if players::left(&self.book, id) {
                "kicked"
            } else {
                "disconnected"
            };
            if let Some(player) = self.players.get(&id).cloned() {
                players::leaving(&mut self.runtime, &player, reason);
            }
            self.queues.remove(&id);
            self.events.remove(&id);
            self.packets.remove(&id);
            self.pushes.remove(&id);
            self.entries.remove(id);
            self.connections.remove(&id);
            self.listeners.remove(&id);
            self.in_world.remove(&id);
        }
        let joining: Vec<u64> = now
            .keys()
            .filter(|id| !self.players.contains_key(id))
            .copied()
            .collect();
        // Before the joining handlers run: one may run in-game functions for the player.
        self.players = now;
        for id in joining {
            self.queues.insert(id, VecDeque::new());
            self.runtime.player_joined(id);
            players::joining(&mut self.runtime, id);
        }
    }

    /// Connection `connection` holds player `source`'s seat. Another than the one before: the
    /// player's game reconnected, and what waited for the old one is dropped.
    pub fn connection(&mut self, source: u64, connection: u64) {
        let before = self.connections.insert(source, connection);
        if before.is_none_or(|before| before == connection) {
            return;
        }
        debug!(
            "resource",
            "player {source}'s game reconnected: what waited for the old one is dropped"
        );
        self.entries.remove(source);
        self.in_world.remove(&source);
        if let Some(queue) = self.queues.get_mut(&source) {
            queue.clear();
        }
        self.events.remove(&source);
        self.packets.remove(&source);
        self.pushes.remove(&source);
        self.reports.remove(&source);
        // The runs of its in-game functions are void.
        self.runtime.player_left(source);
        players::reconnected(&self.book, source);
        super::ui_api::lock(&self.ui).registry.reconnected(source);
        if let Some(player) = self.players.get(&source).cloned() {
            players::leaving(&mut self.runtime, &player, "reconnected");
            self.runtime.player_joined(source);
            players::joining(&mut self.runtime, source);
        }
    }
    /// Whether `source`'s game is in free roam in the server's world (its seat's report). A spawn
    /// ordered before it was waits until then.
    pub fn in_world(&mut self, source: u64, loaded: bool) {
        if !loaded {
            self.in_world.remove(&source);
            return;
        }
        if !self.in_world.insert(source) {
            return;
        }
        if let Some(event) = self.entries.send(source, Instant::now()) {
            debug!(
                "player",
                "{} · #{source} is in free roam: the spawn that waited is sent",
                self.name(source)
            );
            self.enqueue(source, event);
        }
    }

    /// The player's name, for the console.
    fn name(&self, id: u64) -> String {
        self.players
            .get(&id)
            .map_or_else(|| format!("player {id}"), |player| player.name.clone())
    }

    /// Queue `event` for player `id`'s game. A full queue loses its oldest event, said on the
    /// console. False when the player has no queue (not on the server).
    fn enqueue(&mut self, id: u64, event: Event) -> bool {
        let Some(queue) = self.queues.get_mut(&id) else {
            return false;
        };
        if queue.len() == resource::MAX_PENDING
            && let Some(dropped) = queue.pop_front()
        {
            warn!(
                "event",
                "player {id}'s event queue is full; the oldest event ({}) was dropped",
                dropped.name
            );
        }
        queue.push_back(event);
        true
    }

    /// The world took player `source`'s confirmed spawn: their game and the resources hear it.
    pub fn entered(&mut self, source: u64, prepared: &entry::Prepared) {
        let Some(event) = self.entries.confirm(source, prepared) else {
            return;
        };
        let [x, y, z] = prepared.pose().position();
        info!(
            "player",
            "{} spawned at {x:.1}, {y:.1}, {z:.1} · #{source}",
            self.name(source)
        );
        players::spawned(&self.book, source);
        self.enqueue(source, event.clone());
        self.lifecycle(&event, source);
    }

    /// Whether a resource hears the streets' proposals.
    pub fn street_heard(&self) -> bool {
        players::street_heard(&self.runtime)
    }

    /// Put one street proposal of `player`'s game to the resources; whether one refused it.
    pub fn street(&mut self, event: &Event, player: u64) -> bool {
        players::street(&mut self.runtime, event, player)
    }

    /// What the server tells resources about `source`, as the API's hooks.
    pub fn lifecycle(&mut self, event: &Event, source: u64) {
        players::fire(&mut self.runtime, &self.book, event, source);
    }

    /// A player's text request: `RESOURCES`, `UI <name>` or `EVENT <name> <payload>`.
    pub fn frame(&mut self, source: u64, frame: &str) -> Result<String, Error> {
        let mut words = frame.split_whitespace();
        match words.next() {
            Some("RESOURCES") if words.next().is_none() => {
                let running = self.runtime.names();
                let listed: Vec<&Bundle> = self
                    .bundles
                    .iter()
                    .filter(|bundle| running.contains(&bundle.info.name))
                    .collect();
                let mut answer = format!("RESOURCES {}", listed.len());
                for bundle in listed {
                    answer.push(' ');
                    answer.push_str(&bundle.info.name);
                    answer.push(':');
                    answer.push_str(&bundle.info.version_hash);
                }
                if answer.len() > FRAME_LIMIT {
                    return Err(Error::Resource);
                }
                Ok(answer)
            }
            Some("UI") => {
                let (Some(name), None) = (words.next(), words.next()) else {
                    return Err(Error::BadFrame);
                };
                Ok(self
                    .bundle(name)?
                    .ui
                    .as_ref()
                    .map_or_else(|| "UI 0 -".to_owned(), catalog::Ui::frame))
            }
            Some("EVENT") => {
                let (Some(name), Some(payload)) = (words.next(), words.next()) else {
                    return Err(Error::BadFrame);
                };
                let event = Event::from_request(name, payload)?;
                if words.next().is_some() || !self.players.contains_key(&source) {
                    return Err(Error::BadFrame);
                }
                let now = Instant::now();
                let window = self.events.entry(source).or_default();
                while window
                    .front()
                    .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(1))
                {
                    window.pop_front();
                }
                if window.len() >= resource::MAX_EVENTS_PER_SECOND {
                    return Err(Error::Rate);
                }
                // Counted even when refused below: a game cannot try names for free.
                window.push_back(now);
                // Only the framework's own answer is taken: resources do not hear games'
                // events.
                if event.name != entry::SPAWNED {
                    return Err(Error::BadFrame);
                }
                let prepared = self
                    .entries
                    .acknowledgement(source, &event.args, now)
                    .ok_or(Error::Resource)?;
                let connection = self.connections.get(&source).copied().unwrap_or(0);
                self.actions.push(WorldAction::Enter {
                    player: source,
                    connection,
                    prepared,
                });
                Ok("OK".to_owned())
            }
            _ => Err(Error::BadFrame),
        }
    }
    /// The packets that wait for `source`'s game, oldest first, one a line: as many as fit in
    /// one frame of the push stream (always at least one), or nothing.
    pub(super) fn pull(&mut self, source: u64) -> Vec<u8> {
        let Some((queue, bytes)) = self.packets.get_mut(&source) else {
            return Vec::new();
        };
        let mut answer = Vec::new();
        while let Some(next) = queue.front() {
            if !answer.is_empty() {
                if answer.len() + 1 + next.len() > packet::MAX_PACKET {
                    break;
                }
                answer.push(b'\n');
            }
            *bytes = bytes.saturating_sub(next.len());
            answer.extend_from_slice(next);
            queue.pop_front();
        }
        answer
    }

    /// Packets from `source`'s game, one a line (`PUSH`).
    pub fn push(&mut self, source: u64, bytes: &[u8]) -> Result<(), Error> {
        if !self.players.contains_key(&source) {
            return Err(Error::BadFrame);
        }
        for line in packet::lines(bytes) {
            match ToServer::decode(line)? {
                ToServer::NuiCallback {
                    resource,
                    name,
                    id,
                    body,
                } => {
                    let now = Instant::now();
                    let rate = self.pushes.entry(source).or_default();
                    while rate
                        .front()
                        .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(1))
                    {
                        rate.pop_front();
                    }
                    if rate.len() >= packet::MAX_PER_SECOND {
                        return Err(Error::Rate);
                    }
                    rate.push_back(now);
                    // Only a running resource's own page calls it back.
                    if self.bundle(&resource)?.ui.is_none() {
                        return Err(Error::Resource);
                    }
                    self.runtime
                        .nui_callback(&resource, &name, (source, id), &body);
                }
                // The player took the keyboard and mouse back from a running resource's page
                // (held Escape): the resource hears it. Within the callbacks' rate; past it, or
                // for a resource without a page, it is dropped.
                ToServer::NuiReleased { resource } => {
                    if !self
                        .bundle(&resource)
                        .is_ok_and(|bundle| bundle.ui.is_some())
                    {
                        continue;
                    }
                    let now = Instant::now();
                    let rate = self.pushes.entry(source).or_default();
                    while rate
                        .front()
                        .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(1))
                    {
                        rate.pop_front();
                    }
                    if rate.len() >= packet::MAX_PER_SECOND {
                        continue;
                    }
                    rate.push_back(now);
                    self.runtime.nui_released(&resource, source);
                }
                // Only an answer a script waits for, from the game it asked, is taken: a game
                // cannot make one up, answer for another player, or answer twice.
                ToServer::NativeResult { id, error, results } => {
                    self.runtime
                        .native_result(source, id, error.as_deref(), &results);
                }
                // Likewise a run's end: only for a run of this player's game that is going.
                ToServer::Done { task, results } => {
                    self.runtime.function_done(source, task, &results);
                }
                ToServer::Failed { task, error } => {
                    self.runtime.function_failed(source, task, &error);
                }
                // The player's word, for the script to weigh; over the rate or the size it is
                // dropped.
                ToServer::Report { task, data } => {
                    let now = Instant::now();
                    let rate = self.reports.entry(source).or_default();
                    while rate
                        .front()
                        .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(1))
                    {
                        rate.pop_front();
                    }
                    let size = serde_json::to_vec(&data).map_or(usize::MAX, |b| b.len());
                    if rate.len() >= packet::MAX_REPORTS_PER_SECOND || size > packet::MAX_REPORT {
                        continue;
                    }
                    rate.push_back(now);
                    self.runtime.function_report(source, task, &data);
                }
                // The game is closing itself (a native faulted, or its memory for natives ran
                // out): the player's word, logged; the player leaves as any player does.
                ToServer::Ended {
                    reason,
                    resource,
                    native,
                } => {
                    let who = self
                        .players
                        .get(&source)
                        .map_or("a player", |player| player.name.as_str());
                    let short = |text: Option<&str>, length: usize| {
                        text.unwrap_or("unknown")
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(length)
                            .collect::<String>()
                    };
                    warn!(
                        "resource",
                        "{who} · #{source}'s game is ending itself (resource {}, native {}): {}",
                        short(resource.as_deref(), 64),
                        short(native.as_deref(), 64),
                        short(Some(&reason), 512)
                    );
                }
                // The game's own UI: what the player used, chose, answered; the registry decides
                // whether it counts (`crate::ui`).
                ToServer::UiUsed { id } => {
                    self.ui_report(|registry, live, now| {
                        registry.used(live, now, source, id);
                    });
                }
                ToServer::UiMenuSelected { serial, row } => {
                    self.ui_report(|registry, _, _| {
                        registry.selected(source, serial, row);
                    });
                }
                ToServer::UiMenuHighlighted { serial, row } => {
                    self.ui_report(|registry, _, now| {
                        registry.highlighted(now, source, serial, row);
                    });
                }
                ToServer::UiMenuClosed { serial, reason } => {
                    self.ui_report(|registry, _, _| {
                        registry.game_closed(source, serial, reason);
                    });
                }
                ToServer::UiDialogAnswer { id, choice } => {
                    self.ui_report(|registry, _, _| {
                        registry.answered(source, id, choice);
                    });
                }
                ToServer::UiSupport(support) => {
                    if support != romevi_session::ui::Support::ALL {
                        info!(
                            "resource",
                            "#{source}'s game cannot show all of the game's own UI (interactions {}, menus {}, notices {}, objective {}): resources are told 'unsupported' for what it cannot",
                            support.interactions,
                            support.menu,
                            support.notices,
                            support.objective
                        );
                    }
                    super::ui_api::lock(&self.ui)
                        .registry
                        .support(source, support);
                }
                // The server takes shots, vehicles', peds', pickups' and the streets' packets,
                // explosions, projectiles, fire and the games' word on burning and hooks before
                // the resources see them.
                ToServer::Shot { .. }
                | ToServer::Propose { .. }
                | ToServer::Street { .. }
                | ToServer::Appearance { .. }
                | ToServer::Seat { .. }
                | ToServer::Leave { .. }
                | ToServer::TaskEnded { .. }
                | ToServer::Take { .. }
                | ToServer::Explosion(_)
                | ToServer::Projectile(_)
                | ToServer::Fire(_)
                | ToServer::Burning { .. }
                | ToServer::Hooks { .. } => {}
            }
        }
        Ok(())
    }

    /// Queue `packet` for `target`'s game (-1: every player's).
    fn send(&mut self, target: i64, packet: &ToClient) {
        let Ok(bytes) = packet.encode() else {
            warn!("resource", "a packet was too large to send and was dropped");
            return;
        };
        let ids: Vec<u64> = self
            .players
            .keys()
            .copied()
            .filter(|id| target == -1 || u64::try_from(target).ok() == Some(*id))
            .collect();
        let mut lost = Vec::new();
        for id in ids {
            let (queue, size) = self.packets.entry(id).or_default();
            // A game that stopped taking packets loses the oldest, never the server its memory.
            while queue.len() >= packet::MAX_PENDING
                || (*size + bytes.len() > packet::MAX_PENDING_BYTES && !queue.is_empty())
            {
                if let Some(dropped) = queue.pop_front() {
                    *size = size.saturating_sub(dropped.len());
                    if let Ok(ToClient::Run { task, .. }) = serde_json::from_slice(&dropped) {
                        lost.push((id, task));
                    }
                }
                warn!(
                    "resource",
                    "player {id}'s packet queue is full; the oldest packet was dropped"
                );
            }
            *size += bytes.len();
            queue.push_back(bytes.clone());
        }
        // A run that never reaches the game fails, rather than waiting forever.
        for (id, task) in lost {
            self.runtime.function_failed(
                id,
                task,
                "the player's game fell behind and the run was dropped before it started",
            );
        }
    }

    /// Whether `resource` is running with a page; says so on the console when it is not.
    fn has_page(&self, resource: &str, what: &str) -> bool {
        let has = self
            .bundles
            .iter()
            .any(|b| b.info.name == resource && b.ui.is_some());
        if !has {
            warn!(
                "nui",
                "{resource} called {what}, but has no page: add `ui_page 'index.html'` to its manifest.lua"
            );
        }
        has
    }

    /// Hands the running resources' pages to the connections, which serve `BLOB` themselves.
    fn publish_pages(&mut self) {
        let active = self.runtime.names();
        let running: Vec<&catalog::Ui> = self
            .bundles
            .iter()
            .filter(|b| active.contains(&b.info.name))
            .filter_map(|b| b.ui.as_ref())
            .collect();
        let hashes: Vec<String> = running.iter().map(|ui| ui.hash.clone()).collect();
        if self.published.as_ref() == Some(&hashes) {
            return;
        }
        let mut blobs = BTreeMap::new();
        for ui in running {
            blobs.insert(ui.hash.clone(), std::sync::Arc::clone(&ui.encoded));
            for (hash, bytes) in &ui.blobs {
                blobs.insert(hash.clone(), std::sync::Arc::clone(bytes));
            }
        }
        if let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade)
            && let Ok(mut slot) = shared.blobs.write()
        {
            *slot = std::sync::Arc::new(blobs);
        }
        self.published = Some(hashes);
    }

    /// The running resource `name`'s bundle.
    fn bundle(&self, name: &str) -> Result<&Bundle, Error> {
        resource::validate_name(name)?;
        if !self.running(name) {
            return Err(Error::Resource);
        }
        self.bundles
            .iter()
            .find(|bundle| bundle.info.name == name)
            .ok_or(Error::Resource)
    }
    /// `source`'s push stream, opened on `connection`: what waits for that player goes to `to`
    /// now, and everything after as soon as it is ready. A newer stream replaces it.
    pub fn listen(&mut self, source: u64, connection: u64, to: mpsc::Sender<Outgoing>) {
        self.listeners.insert(source, (connection, to));
        self.flush();
    }

    /// Hands every open push stream what waits for its player. A stream opened on another
    /// connection than the one that holds the seat now, or one that is gone, is dropped.
    pub fn flush(&mut self) {
        let open: Vec<(u64, u64, mpsc::Sender<Outgoing>)> = self
            .listeners
            .iter()
            .map(|(id, (connection, to))| (*id, *connection, to.clone()))
            .collect();
        for (id, opened, to) in open {
            let taken_back = self
                .connections
                .get(&id)
                .is_some_and(|connection| *connection != opened);
            if taken_back || !self.flush_to(id, &to) {
                self.listeners.remove(&id);
            }
        }
    }

    /// Sends what waits for player `id` to its stream `to`: the events, then the packets.
    /// False when the stream is gone.
    fn flush_to(&mut self, id: u64, to: &mpsc::Sender<Outgoing>) -> bool {
        let waiting: Vec<Event> = self
            .queues
            .get_mut(&id)
            .map(|queue| queue.drain(..).collect())
            .unwrap_or_default();
        let mut batch: Vec<String> = Vec::new();
        let mut size = EVENTS.len();
        for event in waiting {
            let Ok(token) = event.token() else {
                continue;
            };
            if EVENTS.len() + 1 + token.len() > FRAME_LIMIT {
                warn!(
                    "event",
                    "an event for player {id} is too large to send; it was dropped"
                );
                continue;
            }
            if !batch.is_empty()
                && (size + 1 + token.len() > FRAME_LIMIT || batch.len() >= push::MAX_EVENTS)
            {
                if to
                    .send(Outgoing::Events(std::mem::take(&mut batch)))
                    .is_err()
                {
                    return false;
                }
                size = EVENTS.len();
            }
            size += 1 + token.len();
            batch.push(token);
        }
        if !batch.is_empty() && to.send(Outgoing::Events(batch)).is_err() {
            return false;
        }
        loop {
            let packets = self.pull(id);
            if packets.is_empty() {
                return true;
            }
            if to.send(Outgoing::Packets(packets)).is_err() {
                return false;
            }
        }
    }
    /// A game's UI report, checked by the registry against the world as it is now.
    /// The players as the UI registry sees them, read again: where they are, alive, spawned,
    /// their bucket.
    pub(super) fn ui_refresh(&mut self) {
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let mut state = super::ui_api::lock(&self.ui);
        let book = &self.book;
        super::ui_api::refresh(
            &mut state,
            &self.players,
            |id| players::is_spawned(book, id),
            shared.as_deref(),
        );
    }

    fn ui_report(
        &mut self,
        report: impl FnOnce(&mut crate::ui::Registry, &super::ui_api::Live, Instant),
    ) {
        self.ui_refresh();
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let mut state = super::ui_api::lock(&self.ui);
        let super::ui_api::UiState { registry, players } = &mut *state;
        let live = super::ui_api::Live {
            players,
            world: shared,
        };
        report(registry, &live, Instant::now());
    }

    /// What the UI registry wants sent, sent; what resources should hear, fired.
    fn ui_outgoing(&mut self) {
        let (out, fired) = {
            let mut state = super::ui_api::lock(&self.ui);
            (state.registry.take_out(), state.registry.take_fired())
        };
        for (player, packet) in out {
            if let Ok(target) = i64::try_from(player) {
                self.send(target, &packet);
            }
        }
        for fired in fired {
            let (hook, args) = fired.hook();
            self.runtime.fire(hook, &args);
        }
    }

    /// The UI registry's maintain step (`crate::ui::Registry::maintain`), at most every
    /// [`crate::ui::MAINTAIN_EVERY`]: the players as it sees them are read again first.
    pub fn ui_maintain(&mut self, now: Instant) {
        if self
            .ui_maintained
            .is_some_and(|at| now.saturating_duration_since(at) < crate::ui::MAINTAIN_EVERY)
        {
            return;
        }
        self.ui_maintained = Some(now);
        self.ui_refresh();
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let refused = {
            let mut state = super::ui_api::lock(&self.ui);
            let super::ui_api::UiState { registry, players } = &mut *state;
            let live = super::ui_api::Live {
                players,
                world: shared,
            };
            registry.maintain(&live, now);
            registry.take_refused()
        };
        if refused > 0 {
            debug!(
                "resource",
                "interaction_refused: {refused} use(s) of interactions did not count (too far, too soon, not shown to the player, or gone)"
            );
        }
    }

    /// The frame step: runs what the resources produced since the last call, and returns what
    /// the world is asked to do (what `frame` and `moderate` queued meanwhile first).
    pub fn outgoing(&mut self) -> Vec<WorldAction> {
        for _ in 0..MAX_PASSES {
            self.ui_outgoing();
            let drained = self.runtime.drain();
            let orders = players::orders(&self.book);
            let changes = self.money_changes();
            if drained.is_empty() && orders.is_empty() && changes.is_empty() {
                break;
            }
            for (player, changed) in changes {
                players::money_changed(&mut self.runtime, player, &changed);
            }
            for (player, event) in orders {
                self.enqueue(player, event);
            }
            for item in drained {
                self.carry(item);
            }
        }
        // The runtime's errors stay for whoever consumes them: the service logs them once its
        // turn is done (`log_errors`), `try_resources` reports them.
        for hook in self.runtime.hooks() {
            match hook.kind {
                romevi_script::HookKind::Command => {
                    debug!("hook", "{} registered command {}", hook.resource, hook.name)
                }
            }
        }
        self.publish_presence();
        self.publish_pages();
        std::mem::take(&mut self.actions)
    }

    /// Logs the runtime's errors and clears them: the resource service's turn consumed them.
    pub(super) fn log_errors(&mut self) {
        for error in self.runtime.errors.drain(..) {
            error!("script", "{error}");
        }
    }

    /// Carry out one thing a resource asked for.
    fn carry(&mut self, item: Outbound) {
        match item {
            Outbound::Drop { player, reason } => self.drop_player(player, &reason),
            Outbound::Teleport { player, coords } => {
                let [x, y, z] = coords;
                let queued = Event::new(TELEPORT, vec![serde_json::json!([x, y, z])])
                    .is_ok_and(|event| self.enqueue(player, event));
                if queued {
                    self.actions.push(WorldAction::Teleport(player, coords));
                } else {
                    warn!(
                        "script",
                        "SetEntityCoords({player}) did nothing: no player {player} is on the server"
                    );
                }
            }
            Outbound::Spawn {
                player,
                position,
                heading,
            } => self.spawn(player, position, heading),
            Outbound::Despawn { player } => {
                players::despawned(&self.book, player);
                self.entries.remove(player);
                self.actions.push(WorldAction::Despawn(player));
            }
            // What a resource sets in its stop handler is not taken.
            Outbound::Fight { resource, rule } => {
                if self.running(&resource) {
                    players::rule(&self.book, &resource, &rule);
                    self.actions.push(WorldAction::Fight(resource, rule));
                }
            }
            // An order is carried out even from a stopping resource; a rule is not taken.
            Outbound::Blast { resource, blast } => {
                let order = matches!(
                    blast,
                    romevi_script::Blast::Explode { .. } | romevi_script::Blast::Ignite { .. }
                );
                if order || self.running(&resource) {
                    self.actions.push(WorldAction::Blast(resource, blast));
                }
            }
            Outbound::NuiMessage {
                target,
                resource,
                data,
            } => {
                if self.has_page(&resource, "SendNUIMessage") {
                    self.send(target, &ToClient::NuiMessage { resource, data });
                }
            }
            Outbound::NuiFocus {
                target,
                resource,
                focus,
                cursor,
            } => {
                if self.has_page(&resource, "SetNuiFocus") {
                    self.send(
                        target,
                        &ToClient::NuiFocus {
                            resource,
                            focus,
                            cursor,
                        },
                    );
                }
            }
            // The game looks a native up by its hash.
            Outbound::Native {
                target,
                id,
                hash,
                args,
                resource,
            } => self.send(
                target,
                &ToClient::Native {
                    id,
                    name: format!("0x{hash:016X}"),
                    args,
                    resource: Some(resource),
                },
            ),
            Outbound::NuiReply {
                player,
                id,
                status,
                body,
            } => {
                if let Ok(target) = i64::try_from(player) {
                    self.send(target, &ToClient::NuiReply { id, status, body });
                }
            }
            Outbound::Command {
                resource,
                line,
                player: None,
            } => self.resource_command(&resource, &line),
            // What a player typed into a page, run as that player.
            Outbound::Command {
                line,
                player: Some(player),
                ..
            } => {
                if self.players.contains_key(&player) {
                    self.player_command(player, &format!("/{line}"));
                }
            }
            Outbound::Reply { player, text, .. } => {
                if player == 0 || self.players.contains_key(&player) {
                    self.reply(player, &text);
                }
            }
            Outbound::Log { resource, message } => {
                info!("script", "{resource} · {message}");
                #[cfg(test)]
                self.printed.push((resource, message));
            }
            Outbound::Debug { resource, message } => {
                debug!("script", "{resource} · {message}");
            }
            Outbound::Define {
                target,
                resource,
                function,
            } => {
                if let Ok(target) = i64::try_from(target) {
                    self.send(target, &ToClient::Define { resource, function });
                }
            }
            Outbound::Forget { resource } => self.send(-1, &ToClient::Forget { resource }),
            Outbound::Run {
                player,
                resource,
                task,
                function,
                args,
            } => {
                let run = ToClient::Run {
                    resource,
                    task,
                    function,
                    args,
                };
                match i64::try_from(player) {
                    Ok(target) if run.encode().is_ok() => self.send(target, &run),
                    _ => self.runtime.function_failed(
                        player,
                        task,
                        &format!(
                            "the arguments are too large: at most {} KiB as JSON",
                            packet::MAX_PACKET / 1024
                        ),
                    ),
                }
            }
            Outbound::Send {
                player,
                resource,
                task,
                data,
            } => {
                if let Ok(target) = i64::try_from(player) {
                    self.send(
                        target,
                        &ToClient::Send {
                            resource,
                            task,
                            data,
                        },
                    );
                }
            }
            Outbound::Cancel {
                player,
                resource,
                task,
            } => {
                if let Ok(target) = i64::try_from(player) {
                    self.send(target, &ToClient::Cancel { resource, task });
                }
            }
            Outbound::Profile {
                player, id, fields, ..
            } => match self.world.as_ref().and_then(std::sync::Weak::upgrade) {
                Some(shared) => shared.profile_call(player, id, fields),
                None => {
                    self.runtime
                        .profile_result(player, id, &serde_json::Map::new());
                }
            },
        }
    }

    /// `DropPlayer`: the player is removed (kicked) for `reason`.
    fn drop_player(&mut self, player: u64, reason: &str) {
        let Some(connection) = self
            .connections
            .get(&player)
            .copied()
            .filter(|connection| *connection != 0)
        else {
            warn!(
                "script",
                "DropPlayer({player}) did nothing: no player {player} is connected"
            );
            return;
        };
        let text = if reason.is_empty() {
            "Removed by a server resource."
        } else {
            reason
        };
        let Some(reason) = crate::accounts::moderation::Reason::parse(text) else {
            warn!(
                "script",
                "a resource tried to drop a player with an invalid reason"
            );
            return;
        };
        players::kicked(&self.book, player);
        self.actions
            .push(WorldAction::Moderate(crate::moderation::Command {
                source: 0,
                connection: 0,
                action: crate::moderation::Action::Remove {
                    target: player,
                    connection,
                    removal: crate::moderation::Removal::Kick,
                    reason,
                },
            }));
    }

    /// `player:Spawn`: the player is out of the world until their game confirms the place,
    /// which it is sent once it is in free roam.
    fn spawn(&mut self, player: u64, position: [f32; 3], heading: f32) {
        self.actions.push(WorldAction::Despawn(player));
        players::despawned(&self.book, player);
        let Some(spawn) = entry::pose(position, heading) else {
            warn!(
                "script",
                "spawn refused: player {player} is not placed on the map"
            );
            return;
        };
        if !self.queues.contains_key(&player) {
            warn!(
                "script",
                "spawn refused: no player {player} is on the server"
            );
            return;
        }
        if let Err(error) = self.entries.prepare(player, spawn) {
            warn!("script", "spawn refused: {}", error.code());
            return;
        }
        let [x, y, z] = position;
        let name = self.name(player);
        if !self.in_world.contains(&player) {
            info!(
                "player",
                "{name} spawn ordered at {x:.1}, {y:.1}, {z:.1} · sent once in free roam · #{player}"
            );
            return;
        }
        if let Some(event) = self.entries.send(player, Instant::now()) {
            info!(
                "player",
                "{name} spawn ordered at {x:.1}, {y:.1}, {z:.1} · #{player}"
            );
            self.enqueue(player, event);
        }
    }
    /// Hands the players' Discord presence to the launcher leases (launcher.rs), when it changed.
    fn publish_presence(&mut self) {
        let now: BTreeMap<u64, serde_json::Value> = self
            .players
            .keys()
            .filter_map(|id| Some((*id, self.runtime.presence(*id)?.to_json())))
            .collect();
        if now == self.presence {
            return;
        }
        if let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade)
            && let Ok(mut board) = shared.presence.lock()
        {
            board.clone_from(&now);
        }
        self.presence = now;
    }

    /// The Discord presence the leases are handed now, by player.
    #[cfg(test)]
    pub fn presence(&self) -> &BTreeMap<u64, serde_json::Value> {
        &self.presence
    }

    /// One console line (also what a resource forwards): moderation, the commands on
    /// resources, `refresh`, or a resource's command run as the console.
    pub fn console(&mut self, line: &str) -> anyhow::Result<()> {
        if let Some(parsed) = crate::moderation::parse(line, 0, &self.connections) {
            let command = parsed.map_err(|why| anyhow::anyhow!("{why}"))?;
            self.moderate(command);
            return Ok(());
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            [
                command @ ("start" | "stop" | "restart" | "ensure"),
                category,
            ] if catalog::is_category(category) => self.category(command, category),
            ["stop", name] => self.stop_one(name),
            ["start", name] => self.start_one(name),
            ["restart", name] => {
                self.stop_one(name)?;
                self.start_one(name)
            }
            ["ensure", name] => {
                if self.running(name) {
                    self.stop_one(name)?;
                }
                self.start_one(name)
            }
            ["refresh"] => self.refresh(),
            _ => {
                self.runtime.command(0, line, true)?;
                info!("command", "console ran {line}");
                Ok(())
            }
        }
    }

    /// `refresh`: every resource restarts from its files; the players stay.
    fn refresh(&mut self) -> anyhow::Result<()> {
        info!(
            "resource",
            "refreshing: every resource restarts from its files"
        );
        warn_duplicates(&self.root);
        let loaded = catalog::load_with_assets(&self.root, &self.starts, &self.assets);
        let running: Vec<String> = self
            .bundles
            .iter()
            .rev()
            .map(|bundle| bundle.info.name.clone())
            .filter(|name| self.running(name))
            .collect();
        for name in running {
            self.runtime.stop(&name)?;
            self.stopped(&name);
            debug!("resource", "{name} stopped");
        }
        self.bundles.clear();
        self.start_loaded(loaded);
        let players: Vec<ScriptPlayer> = self.players.values().cloned().collect();
        self.runtime.set_players(&players);
        for id in self.players.keys() {
            self.runtime.player_joined(*id);
        }
        Ok(())
    }

    /// `start`, `stop`, `restart` or `ensure` for every resource in a category (`[core]`),
    /// nested categories included, in dependency order.
    fn category(&mut self, command: &str, category: &str) -> anyhow::Result<()> {
        let index = catalog::Index::scan(&self.root);
        let members: Vec<String> = index
            .members(category)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "there is no category folder called {category} in {} (categories are \
                     folders whose name is in brackets, such as resources/[core])",
                    self.root.display()
                )
            })?
            .to_vec();
        if members.is_empty() {
            anyhow::bail!("{category} has no resource folders in it");
        }
        let mut failures = Vec::new();
        let stopping: Vec<String> = match command {
            "start" => Vec::new(),
            _ => members
                .iter()
                .filter(|n| self.running(n))
                .cloned()
                .collect(),
        };
        match command {
            "restart" | "stop" if stopping.is_empty() => {
                anyhow::bail!("nothing in {category} is running; `start {category}` starts it")
            }
            "start" if members.iter().all(|n| self.running(n)) => {
                anyhow::bail!("everything in {category} is already running")
            }
            _ => {}
        }
        // Dependants first: the reverse of the order they started in.
        let order: Vec<String> = self
            .bundles
            .iter()
            .rev()
            .map(|b| b.info.name.clone())
            .filter(|name| stopping.contains(name))
            .collect();
        for name in &order {
            if let Err(error) = self.stop_one(name) {
                failures.push(format!("{error:#}"));
            }
        }
        let starting: Vec<String> = match command {
            "stop" => Vec::new(),
            "restart" => stopping
                .iter()
                .filter(|n| !self.running(n))
                .cloned()
                .collect(),
            _ => members
                .iter()
                .filter(|n| !self.running(n))
                .cloned()
                .collect(),
        };
        if !starting.is_empty() {
            failures.extend(self.start_many(&starting));
            if !self.starts.iter().any(|n| n == category) {
                self.starts.push(category.to_owned());
            }
        }
        if command == "stop" {
            self.starts.retain(|n| n != category);
        }
        if failures.is_empty() {
            info!(
                "resource",
                "{category}: {} resource{} {}",
                members.len(),
                if members.len() == 1 { "" } else { "s" },
                if command == "stop" {
                    "stopped"
                } else {
                    "running"
                }
            );
            return Ok(());
        }
        for failure in &failures {
            error!("resource", "{failure}");
        }
        anyhow::bail!(
            "{category}: {} of {} did not {command}; the reasons are above",
            failures.len(),
            members.len()
        )
    }

    /// Loads `names` and starts those that are not running, dependencies first (a dependency
    /// among them starts before what needs it). Returns why each that did not start did not.
    fn start_many(&mut self, names: &[String]) -> Vec<String> {
        let loaded = catalog::load_with_assets(&self.root, names, &self.assets);
        let mut failures: Vec<String> = Vec::new();
        for (name, why) in loaded.failed {
            if names.contains(&name) {
                failures.push(format!("{name} did not load: {why}"));
                self.failed.retain(|(n, _)| *n != name);
                self.failed.push((name, why));
            }
        }
        for bundle in loaded.bundles {
            let name = bundle.info.name.clone();
            if self.running(&name) || !names.contains(&name) {
                continue;
            }
            let started = match bundle
                .manifest
                .dependencies
                .iter()
                .find(|d| !self.running(d))
            {
                Some(missing) => Err(format!(
                    "it depends on `{missing}`, which is not running; start it first"
                )),
                None => self
                    .runtime
                    .start(&bundle.scripts)
                    .map_err(|error| romevi_script::describe_failure(&name, &error)),
            };
            self.failed.retain(|(n, _)| *n != name);
            match started {
                Ok(()) => {
                    info!("resource", "{name} started{}", describe(&bundle));
                    self.bundles.retain(|b| b.info.name != name);
                    self.bundles.push(bundle);
                }
                Err(why) => {
                    failures.push(format!("{name} did not start: {why}"));
                    self.failed.push((name, why));
                }
            }
        }
        self.runtime
            .set_players(&self.players.values().cloned().collect::<Vec<_>>());
        failures
    }

    /// What the ACEs say about `principals` and `object` (see `ace::Permissions::decision`).
    fn decision(&self, principals: &[String], object: &str) -> Option<bool> {
        self.runtime
            .permissions()
            .read()
            .ok()
            .and_then(|permissions| permissions.decision(principals, object))
    }

    /// A command line (`/kick 3`) run by player `source`: `command.<name>` decides, a deny
    /// wins, and a refused player is told.
    pub(super) fn player_command(&mut self, source: u64, command: &str) {
        let object = command_object(command);
        let principals = self
            .players
            .get(&source)
            .map(ace::player_principals)
            .unwrap_or_default();
        let decision = self.decision(&principals, &object);
        let authorized = decision == Some(true);
        if object == "command.money" {
            self.money_command(source, command, authorized);
            return;
        }
        if let Some(parsed) = crate::moderation::parse(command, source, &self.connections) {
            if !authorized {
                self.reply(source, NOT_PERMITTED);
                return;
            }
            match parsed {
                Ok(moderation) => self.moderate(moderation),
                Err(why) => self.reply(source, why),
            }
            return;
        }
        let who = self
            .players
            .get(&source)
            .map_or_else(|| format!("player {source}"), |player| player.name.clone());
        if decision == Some(false) {
            debug!(
                "command",
                "{who} · #{source} ran {command}: an ACE denies {object}"
            );
            self.reply(source, NOT_PERMITTED);
            return;
        }
        match self.runtime.command(source, command, authorized) {
            Ok(()) => info!("command", "{who} · #{source} ran {command}"),
            Err(error) => match romevi_script::refusal(&error) {
                Some(usage) => {
                    let usage = usage.to_owned();
                    debug!("command", "{who} · #{source} ran {command}: {usage}");
                    self.reply(source, &usage);
                }
                None => {
                    debug!(
                        "command",
                        "{who} · #{source} ran {command}: refused ({error})"
                    );
                    self.reply(source, NOT_PERMITTED);
                }
            },
        }
    }

    /// `/money ...` as player `source` ran it: the console's `money`, for a player allowed
    /// `command.money`.
    fn money_command(&mut self, source: u64, command: &str, authorized: bool) {
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let (Some(shared), true) = (shared, authorized) else {
            self.reply(source, NOT_PERMITTED);
            return;
        };
        let by = self.players.get(&source).map_or_else(
            || format!("player {source}"),
            |p| format!("{} · #{source}", p.name),
        );
        let args: Vec<&str> = command.split_whitespace().skip(1).collect();
        info!("command", "{by} ran {command}");
        let answer = crate::money::command(&shared, &args, &by).unwrap_or_else(|why| why);
        self.reply(source, &answer);
    }

    fn resource_command(&mut self, resource: &str, line: &str) {
        let principals = [ace::resource_principal(resource)];
        let typed = line
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_start_matches('/')
            .to_ascii_lowercase();
        let builtin = crate::console::builtin(&typed);
        let name = builtin.map_or(typed.as_str(), |b| b.name);
        let object = format!("command.{name}");
        let decision = self.decision(&principals, &object);
        let refuse = |why: &str| {
            warn!(
                "command",
                "{resource} ran Command.Run(\"{line}\"), refused: {why}"
            );
        };
        let not_allowed = || {
            if decision == Some(false) {
                format!("an ACE denies resource.{resource} {object}")
            } else {
                format!(
                    "it is not allowed {object}; server.cfg needs `add_ace resource.{resource} \
                     {object} allow`"
                )
            }
        };
        if let Some(change) = ace::Change::parse(line) {
            if decision != Some(true) {
                return refuse(&not_allowed());
            }
            let change = match change {
                Ok(change) => change,
                Err(why) => return refuse(&why),
            };
            let applied = self
                .runtime
                .permissions()
                .write()
                .map_err(|_| "the permissions are unavailable".to_owned())
                .and_then(|mut permissions| permissions.apply(&change));
            match applied {
                Ok(what) => info!("admin", "{resource}: {what}"),
                Err(why) => debug!("admin", "{resource} ran {line}: {why}"),
            }
            return;
        }
        let registered = self
            .runtime
            .commands()
            .into_iter()
            .find(|c| c.name == typed);
        let restricted = match (&builtin, &registered) {
            (Some(_), _) => true,
            (None, Some(command)) => command.restricted,
            (None, None) => return refuse(&format!("there is no command {typed}")),
        };
        let allowed = if restricted {
            decision == Some(true)
        } else {
            decision != Some(false)
        };
        if !allowed {
            return refuse(&not_allowed());
        }
        let rest = line
            .split_once(char::is_whitespace)
            .map_or("", |(_, rest)| rest.trim());
        match builtin {
            Some(b) if b.name == "quit" => refuse("resources cannot close the server"),
            Some(b) if b.forward => {
                if let Err(error) = self.console(&format!("{} {rest}", b.name)) {
                    refuse(&format!("{error:#}"));
                } else {
                    info!("command", "{resource} ran {line}");
                }
            }
            Some(_) => match self.world.as_ref().and_then(std::sync::Weak::upgrade) {
                Some(shared) => {
                    info!("command", "{resource} ran {line}");
                    crate::console::execute(&shared, line);
                }
                None => refuse("the server's own commands are not available here"),
            },
            None => match self.runtime.command(0, line, true) {
                Ok(()) => info!("command", "{resource} ran {line}"),
                Err(error) => refuse(&romevi_script::describe_failure(resource, &error)),
            },
        }
    }

    #[cfg(test)]
    pub fn running_names(&self) -> Vec<String> {
        self.runtime.names()
    }

    /// Whether the runtime runs a resource called `name`.
    fn running(&self, name: &str) -> bool {
        self.runtime.names().iter().any(|running| running == name)
    }

    /// Stops one resource; refused while a running resource depends on it.
    fn stop_one(&mut self, name: &str) -> anyhow::Result<()> {
        if !self.running(name) {
            anyhow::bail!("{name} is not running (`resources` lists what runs)");
        }
        let running = self.runtime.names();
        if let Some(dependant) = self.bundles.iter().find(|bundle| {
            running.contains(&bundle.info.name)
                && bundle.manifest.dependencies.iter().any(|d| d == name)
        }) {
            anyhow::bail!("{} depends on {name}; stop it first", dependant.info.name);
        }
        self.runtime.stop(name)?;
        self.stopped(name);
        self.starts.retain(|start| start != name);
        info!("resource", "{name} stopped");
        Ok(())
    }

    /// Loads one resource again from its files (or the portal's copy) and starts it.
    fn start_one(&mut self, name: &str) -> anyhow::Result<()> {
        if self.running(name) {
            anyhow::bail!("{name} is already running");
        }
        let loaded = catalog::load_with_assets(&self.root, &[name.to_owned()], &self.assets);
        if let Some((_, why)) = loaded.failed.iter().find(|(failed, _)| failed == name) {
            let why = why.clone();
            self.flag(name, &why);
            anyhow::bail!("{name} did not load: {why}");
        }
        let Some(bundle) = loaded
            .bundles
            .into_iter()
            .find(|bundle| bundle.info.name == name)
        else {
            anyhow::bail!("{name} did not load");
        };
        if let Some(missing) = bundle
            .manifest
            .dependencies
            .iter()
            .find(|dependency| !self.running(dependency))
        {
            anyhow::bail!("{name} depends on `{missing}`, which is not running; start it first");
        }
        if let Err(error) = self.runtime.start(&bundle.scripts) {
            let reason = romevi_script::describe_failure(name, &error);
            self.flag(name, &reason);
            anyhow::bail!("{name} did not start: {reason}");
        }
        let players: Vec<ScriptPlayer> = self.players.values().cloned().collect();
        self.runtime.set_players(&players);
        info!("resource", "{name} started{}", describe(&bundle));
        self.failed.retain(|(failed, _)| failed != name);
        self.bundles.retain(|kept| kept.info.name != name);
        self.bundles.push(bundle);
        if !self.starts.iter().any(|start| start == name) {
            self.starts.push(name.to_owned());
        }
        Ok(())
    }

    /// Resource `name` did not load or start, for `why`.
    fn flag(&mut self, name: &str, why: &str) {
        self.failed.retain(|(failed, _)| failed != name);
        self.failed.push((name.to_owned(), why.to_owned()));
    }

    /// Resource `name` stopped: the peds and objects it made leave the world (`crate::npcs`).
    fn stopped(&self, name: &str) {
        players::stopped(&self.book, name);
        super::ui_api::lock(&self.ui).registry.stopped(name);
        if let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) {
            shared.resource_stopped(name);
        }
    }

    /// A kick, a ban or an unban to carry out; a player removed leaves as `'kicked'`.
    fn moderate(&mut self, command: crate::moderation::Command) {
        if let crate::moderation::Action::Remove { target, .. } = &command.action {
            players::kicked(&self.book, *target);
        }
        self.actions.push(WorldAction::Moderate(command));
    }

    /// The balances that changed since the last turn, each with the player of its account. A
    /// change to an account nobody here plays is not heard.
    fn money_changes(&self) -> Vec<(u64, crate::money::Changed)> {
        let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) else {
            return Vec::new();
        };
        shared
            .money()
            .take_changed()
            .into_iter()
            .filter_map(|changed| {
                let player = self
                    .players
                    .values()
                    .find(|p| p.account.as_deref() == Some(changed.account.as_str()))?;
                Some((player.id, changed))
            })
            .collect()
    }

    /// Put a change a player's game made to its own money to the resources
    /// (`Player.OnMoneyChanging`, once for each balance it changes): whether they allowed it.
    /// One the server would refuse anyway is not put to them.
    pub(super) fn money_asked(&mut self, proposal: &crate::money::Proposal) -> bool {
        let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) else {
            return true;
        };
        let start = shared.money_settings().start;
        let Ok(old) = shared.money().seen(&proposal.account, start) else {
            return true;
        };
        let Ok(new) = proposal.change.apply(old) else {
            return true;
        };
        players::money_asked(&mut self.runtime, proposal.player, old, new, proposal.cause)
    }

    /// The answer to a command: the console logs it; resources show a player theirs
    /// (`Command.OnReply`).
    pub(super) fn reply(&mut self, player: u64, text: &str) {
        if player == 0 {
            info!("admin", "{text}");
        } else {
            players::reply(&mut self.runtime, player, text);
        }
    }
}

/// `command.<name>`: the ACE object that guards a command line such as `/kick 3`.
fn command_object(line: &str) -> String {
    let name = line
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_start_matches('/')
        .to_ascii_lowercase();
    format!("command.{name}")
}

/// Two resource folders of one name: neither loads until one is renamed. Said once per scan.
fn warn_duplicates(root: &std::path::Path) {
    let index = catalog::Index::scan(root);
    for (name, folders) in index.duplicates() {
        warn!(
            "resource",
            "{} folders are called {name}: {}; rename all but one",
            folders.len(),
            folders
                .iter()
                .map(|f| root.join(f).display().to_string())
                .collect::<Vec<_>>()
                .join(" and ")
        );
    }
}

/// " · 2 scripts": what a started resource runs, for the log.
fn describe(bundle: &Bundle) -> String {
    let scripts = match bundle.manifest.scripts.len() {
        0 => String::new(),
        1 => " · 1 script".to_owned(),
        n => format!(" · {n} scripts"),
    };
    match &bundle.ui {
        Some(ui) => format!(
            "{scripts} · page {} ({} files, {:.1} MiB)",
            ui.index.page,
            ui.index.files.len(),
            ui.index.size() as f64 / (1024.0 * 1024.0)
        ),
        None => scripts,
    }
}
