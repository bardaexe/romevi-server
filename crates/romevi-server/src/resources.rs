// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Private resource service. Lua and SQLite live on a single bounded-tick worker.
use crate::{Server, Shared};
use romevi_script::ScriptPlayer;
use romevi_session::{Error, PlayerId};
use std::{
    path::PathBuf,
    sync::{Arc, Weak, mpsc},
    thread,
    time::{Duration, Instant},
};
mod buckets;
mod catalog;
pub use catalog::Assets;
pub(crate) use catalog::is_category;
mod entity_api;
#[cfg(test)]
mod entity_tests;
mod entry;
#[cfg(test)]
mod examples_tests;
mod host;
pub(crate) use host::Outgoing;
mod players;
mod storage;
#[cfg(test)]
mod streams_tests;
#[cfg(test)]
mod tests;
mod ui_api;
#[cfg(test)]
mod ui_tests;

/// Start each resource of `names` in `root` alone, as the server starts resources, with `world`'s
/// entity functions; tick it once and stop it (`crate::surface::start_scripts`). For each, none
/// when it started, ran its first tick and stopped without an error, or what went wrong.
pub(crate) fn try_resources(
    root: PathBuf,
    database: PathBuf,
    world: Weak<Shared>,
    names: &[String],
) -> anyhow::Result<Vec<Option<String>>> {
    let mut host = host::Host::with_assets(root, database, Vec::new(), Assets::new(), Some(world))?;
    let mut results = Vec::with_capacity(names.len());
    for (at, name) in names.iter().enumerate() {
        host.runtime.errors.clear();
        if let Err(error) = host.console(&format!("start {name}")) {
            results.push(Some(format!("{error:#}")));
            continue;
        }
        // A top level that waits goes on in the next tick.
        let now = Duration::from_secs(at as u64 + 1);
        host.runtime.tick(now, Duration::from_millis(100));
        host.outgoing();
        let stopped = host.console(&format!("stop {name}"));
        let mut errors: Vec<String> = host.runtime.errors.drain(..).collect();
        if let Err(error) = stopped {
            errors.push(format!("{error:#}"));
        }
        results.push((!errors.is_empty()).then(|| errors.join("\n")));
    }
    Ok(results)
}

/// What a server script sees (`crate::surface`): the globals of the resource `probe` in `root`,
/// started as the server starts resources, with `world`'s entity functions, and the classes its
/// class helper recorded.
pub(crate) fn surface(
    root: PathBuf,
    database: PathBuf,
    world: Weak<Shared>,
) -> anyhow::Result<(
    Vec<romevi_script::surface::Global>,
    Vec<romevi_script::surface::ClassRecord>,
)> {
    let probe = romevi_script::surface::PROBE.to_owned();
    let mut host = host::Host::with_assets(
        root,
        database,
        vec![probe.clone()],
        Assets::new(),
        Some(world),
    )?;
    if let Some((_, why)) = host.failed.first() {
        anyhow::bail!("the probe resource did not start: {why}");
    }
    let globals = host
        .runtime
        .surface(&probe)
        .ok_or_else(|| anyhow::anyhow!("the probe resource is not running"))?
        .map_err(|error| anyhow::anyhow!("{error}"));
    let classes = host
        .runtime
        .records(&probe)
        .ok_or_else(|| anyhow::anyhow!("the probe resource is not running"))?
        .map_err(|error| anyhow::anyhow!("{error}"));
    host.stop_all();
    Ok((globals?, classes?))
}

enum Request {
    Frame(u64, u64, String, mpsc::SyncSender<Result<String, Error>>),
    Console(String),
    /// `LISTEN`: this player's push stream, on this connection.
    Listen(u64, u64, mpsc::Sender<Outgoing>),
    /// `PUSH`: a packet from this player's game.
    Push(u64, u64, Vec<u8>, mpsc::SyncSender<Result<Vec<u8>, Error>>),
    /// What the server tells resources on its own (`romevi:playerDamaged`,
    /// `romevi:enteredVehicle`...): each event with its source player.
    Events(Vec<(u64, romevi_session::resource::Event)>),
    /// A decision resources may refuse (`CancelEvent`): asked here, then settled.
    Decide(crate::driving::Pending),
    /// What a game's population made, for the shared streets: each put to the resources
    /// (`romevi:streetEntity`, when one listens), then settled.
    Street(crate::streets::Asked),
    /// A change a player's game made to its own money: put to the resources
    /// (`Player.OnMoneyChanging`), then settled.
    Money(crate::money::Proposal),
    /// Stop every resource, then answer: the server is closing.
    Shutdown(mpsc::SyncSender<()>),
}

pub(crate) struct Service(mpsc::SyncSender<Request>);

impl Service {
    fn call(
        &self,
        build: impl FnOnce(mpsc::SyncSender<Result<String, Error>>) -> Request,
    ) -> Result<String, Error> {
        let (send, receive) = mpsc::sync_channel(1);
        self.0.try_send(build(send)).map_err(|_| Error::Resource)?;
        receive
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| Error::Resource)?
    }

    pub fn frame(&self, id: PlayerId, connection: u64, frame: &str) -> Result<String, Error> {
        self.call(|reply| Request::Frame(id.get(), connection, frame.into(), reply))
    }

    fn call_bytes(
        &self,
        build: impl FnOnce(mpsc::SyncSender<Result<Vec<u8>, Error>>) -> Request,
    ) -> Result<Vec<u8>, Error> {
        let (send, receive) = mpsc::sync_channel(1);
        self.0.try_send(build(send)).map_err(|_| Error::Resource)?;
        receive
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| Error::Resource)?
    }

    /// Player `id`'s push stream on `connection`: what waits for it, and then everything the
    /// resources send it, goes to `send` as soon as it is ready. The resources drop it when the
    /// player leaves or a newer stream replaces it.
    pub fn listen(
        &self,
        id: PlayerId,
        connection: u64,
        send: mpsc::Sender<Outgoing>,
    ) -> Result<(), Error> {
        self.0
            .try_send(Request::Listen(id.get(), connection, send))
            .map_err(|_| Error::Resource)
    }

    /// Tell the resources what the server did or saw. False when their queue is full.
    pub fn events(&self, events: Vec<(u64, romevi_session::resource::Event)>) -> bool {
        events.is_empty() || self.0.try_send(Request::Events(events)).is_ok()
    }

    /// Ask the resources about a decision; it is settled once they answered. False (the
    /// decision is handed back) when their queue is full.
    pub fn decide(&self, pending: crate::driving::Pending) -> Result<(), crate::driving::Pending> {
        self.0
            .try_send(Request::Decide(pending))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(Request::Decide(pending))
                | mpsc::TrySendError::Disconnected(Request::Decide(pending)) => pending,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// Ask the resources about a game's street proposals; they are settled once the resources
    /// answered. The proposals are handed back when the resources' queue is full.
    pub(crate) fn street(&self, asked: crate::streets::Asked) -> Result<(), crate::streets::Asked> {
        self.0
            .try_send(Request::Street(asked))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(Request::Street(asked))
                | mpsc::TrySendError::Disconnected(Request::Street(asked)) => asked,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// Ask the resources about a change a player's game made to its own money; it is settled
    /// once they answered. It is handed back when the resources' queue is full.
    #[allow(
        dead_code,
        reason = "the players' games report their own changes later"
    )]
    pub(crate) fn money(
        &self,
        proposal: crate::money::Proposal,
    ) -> Result<(), crate::money::Proposal> {
        self.0
            .try_send(Request::Money(proposal))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(Request::Money(proposal))
                | mpsc::TrySendError::Disconnected(Request::Money(proposal)) => proposal,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// A packet from the player's game.
    pub fn push(&self, id: PlayerId, connection: u64, packet: Vec<u8>) -> Result<(), Error> {
        self.call_bytes(|reply| Request::Push(id.get(), connection, packet, reply))
            .map(|_| ())
    }

    /// A console line for the resources (start, stop, kick, a resource's command...).
    pub fn console(&self, line: String) -> bool {
        self.0.try_send(Request::Console(line)).is_ok()
    }

    /// Stops every resource, waiting at most `timeout`. False when they did not all stop in time.
    pub fn shutdown(&self, timeout: Duration) -> bool {
        let (send, receive) = mpsc::sync_channel(1);
        send_within(&self.0, Request::Shutdown(send), timeout)
            && receive.recv_timeout(timeout).is_ok()
    }
}

/// `try_send` until `timeout`: the worker drains its queue every few milliseconds.
fn send_within(send: &mpsc::SyncSender<Request>, mut request: Request, timeout: Duration) -> bool {
    let until = Instant::now() + timeout;
    loop {
        match send.try_send(request) {
            Ok(()) => return true,
            Err(mpsc::TrySendError::Disconnected(_)) => return false,
            Err(mpsc::TrySendError::Full(back)) => {
                if Instant::now() >= until {
                    return false;
                }
                request = back;
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

impl Server {
    /// Starts the resources server.cfg lists (`ensure`), in order, from `root`.
    pub fn set_resource_list(
        &self,
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
    ) -> anyhow::Result<()> {
        self.set_resources_with_assets(root, database, starts, Assets::new())
    }

    /// As `set_resource_list`; a name in `assets` (assets from the portal, kept only
    /// in memory) is used before a folder of the same name.
    pub fn set_resources_with_assets(
        &self,
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
        assets: Assets,
    ) -> anyhow::Result<()> {
        if self.shared.resources.get().is_some() {
            anyhow::bail!("resource host already configured");
        }
        let (send, receive) = mpsc::sync_channel(128);
        let (ready, startup) = mpsc::sync_channel(1);
        let shared = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("romevi-resources".into())
            .spawn(move || {
                let host =
                    host::Host::with_assets(root, database, starts, assets, Some(shared.clone()));
                match host {
                    Ok(host) => {
                        if ready.send(Ok(())).is_ok() {
                            run(host, receive, shared);
                        }
                    }
                    Err(error) => {
                        if ready.send(Err(error)).is_err() {
                            error!("resource", "the resource host stopped during startup");
                        }
                    }
                }
            })?;
        startup
            .recv()
            .map_err(|_| anyhow::anyhow!("resource worker stopped during startup"))??;
        self.shared
            .resources
            .set(Service(send))
            .map_err(|_| anyhow::anyhow!("resource host already configured"))?;
        Ok(())
    }

    /// Read console commands from `input`, one per line, until it ends.
    pub fn resource_console_from(
        &self,
        input: impl std::io::BufRead + Send + 'static,
    ) -> std::io::Result<()> {
        let Some(service) = self.shared.resources.get() else {
            return Ok(());
        };
        let send = service.0.clone();
        thread::Builder::new()
            .name("romevi-console".into())
            .spawn(move || {
                for line in input.lines() {
                    match line {
                        Ok(line) => {
                            if send.send(Request::Console(line)).is_err() {
                                break;
                            }
                        }
                        Err(error) => {
                            error!("server", "reading console input failed: {error}");
                            break;
                        }
                    }
                }
            })?;
        Ok(())
    }
}

fn run(mut host: host::Host, receive: mpsc::Receiver<Request>, shared: Weak<Shared>) {
    let start = Instant::now();
    let mut listed: Option<Instant> = None;
    // The entity classes' hooks, fired from the events below (entity_api.rs).
    let mut entity_hooks = entity_api::EntityHooks::default();
    loop {
        // What the console completes and lists: after every console line, else every 2 s.
        if listed.is_none_or(|at| at.elapsed() >= Duration::from_secs(2))
            && let Some(server) = shared.upgrade()
        {
            publish(&server, &host);
            listed = Some(Instant::now());
        }
        let Some(server) = shared.upgrade() else {
            break;
        };
        let players = {
            let mut lobby = server.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby.expire(Instant::now());
            script_players(&server, &lobby)
        };
        host.players(players);
        synchronize_connections(&server, &mut host);
        // Routing buckets nobody was in for the owner's time close (`crate::buckets`).
        server.close_idle_buckets(Instant::now());
        host.runtime.tick(start.elapsed(), Duration::from_millis(5));
        // What the portal answered the scripts' `GetPlayerProfile` calls (profiles.rs).
        for answer in server.profiles.take_done() {
            match &answer.unreachable {
                Some(why) => host
                    .runtime
                    .profile_unreachable(answer.player, answer.id, why),
                None => host
                    .runtime
                    .profile_result(answer.player, answer.id, &answer.profile),
            };
        }
        let requests = receive.recv_timeout(Duration::from_millis(10));
        let mut batch = Vec::new();
        match requests {
            Ok(request) => batch.push(request),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        batch.extend(receive.try_iter().take(31));
        for request in batch {
            // JOIN/RESUME may arrive while the worker was waiting for this request.
            // Refresh identities before dispatching any player event.
            let current = {
                let lobby = server.lobby.lock().unwrap_or_else(|e| e.into_inner());
                script_players(&server, &lobby)
            };
            host.players(current);
            synchronize_connections(&server, &mut host);
            match request {
                Request::Frame(id, connection, frame, reply) => {
                    let current = server.lobby.lock().is_ok_and(|lobby| {
                        lobby.seats.get(&PlayerId::new(id)).is_some_and(|seat| {
                            seat.connection == connection && seat.left.is_none()
                        })
                    });
                    let response = if current {
                        host.connection(id, connection);
                        host.frame(id, &frame)
                    } else {
                        Err(Error::Key)
                    };
                    if reply.send(response).is_err() {
                        debug!("resource", "a player's request timed out before its answer");
                    }
                }
                Request::Listen(id, connection, to) => {
                    // A stream for a seat this connection does not hold ends at once.
                    if seated(&server, id, connection) {
                        host.connection(id, connection);
                        host.listen(id, connection, to);
                    }
                }
                Request::Events(events) => {
                    for (source, event) in events {
                        // Player and World, Bucket, then the entities' hooks.
                        host.lifecycle(&event, source);
                        buckets::hooks(&mut host.runtime, &event);
                        entity_hooks.told(&mut host.runtime, Some(&server), &event, source);
                    }
                }
                Request::Decide(pending) => {
                    let (event, player) = (pending.event(), pending.player().get());
                    let allowed =
                        entity_hooks.asked(&mut host.runtime, Some(&server), &event, player);
                    server.settle(pending, !allowed);
                }
                Request::Street(asked) => {
                    let mut refused = std::collections::BTreeSet::new();
                    if host.street_heard() {
                        for (reference, event) in server.street_events(&asked) {
                            if host.street(&event, asked.player.get()) {
                                refused.insert(reference);
                            }
                        }
                    }
                    server.settle_street(asked, &refused);
                }
                Request::Money(proposal) => {
                    let allowed = host.money_asked(&proposal);
                    let _ = server.settle_money(proposal, !allowed);
                }
                Request::Push(id, connection, packet, reply) => {
                    let response = if seated(&server, id, connection) {
                        host.connection(id, connection);
                        host.push(id, &packet).map(|()| Vec::new())
                    } else {
                        Err(Error::Key)
                    };
                    if reply.send(response).is_err() {
                        debug!("nui", "a player's packet timed out before its answer");
                    }
                }
                Request::Console(line) => {
                    if let Err(error) = host.console(&line) {
                        match error
                            .downcast_ref::<romevi_script::mlua::Error>()
                            .and_then(romevi_script::refusal)
                        {
                            Some(usage) => warn!("command", "{usage}"),
                            None => error!("command", "{line}: {error:#}"),
                        }
                    }
                    listed = None;
                }
                Request::Shutdown(done) => {
                    host.stop_all();
                    publish(&server, &host);
                    let _ = done.send(());
                }
            }
            apply(&server, &mut host);
        }
        // The game's own UI: interactions near each player, menus and dialogs that end.
        host.ui_maintain(Instant::now());
        apply(&server, &mut host);
        drop(server);
    }
}

/// Whether `connection` is the one that holds player `id`'s seat.
fn seated(server: &Shared, id: u64, connection: u64) -> bool {
    server.lobby.lock().is_ok_and(|lobby| {
        lobby
            .seats
            .get(&PlayerId::new(id))
            .is_some_and(|seat| seat.connection == connection && seat.left.is_none())
    })
}

/// Resources and their commands, for the console.
fn publish(server: &Shared, host: &host::Host) {
    let (resources, categories) = host.states();
    let catalog = crate::console::Catalog {
        resources,
        categories,
        commands: host.runtime.commands(),
    };
    if let Ok(mut slot) = server.console.write() {
        *slot = catalog;
    }
}

/// The players as resources see them.
fn script_players(server: &Shared, lobby: &crate::Lobby) -> Vec<ScriptPlayer> {
    lobby
        .players
        .values()
        .filter_map(|player| {
            let seat = lobby.seats.get(&player.id)?;
            if seat.left.is_some() {
                return None;
            }
            let pose = player.motion.and_then(|m| m.transform);
            Some(ScriptPlayer {
                id: player.id.get(),
                name: player.name.clone(),
                identifier: seat.profile.map(|id| format!("romevi:{id}")),
                coords: pose.map(|p| p.position()),
                dead: pose.map(|pose| {
                    seat.standing.dead()
                        || pose.action().has(romevi_session::action::DEAD)
                        || pose.combat().is_some_and(|combat| combat.health == 0)
                }),
                health: pose
                    .and_then(|pose| pose.combat())
                    .map(|_| seat.standing.health().0),
                admin: server.is_admin(player.id, seat),
                account: seat.account.clone(),
            })
        })
        .collect()
}

/// The seats' connections, and whether each game is in free roam in the server's world (a
/// spawn is sent only then).
fn synchronize_connections(server: &Shared, host: &mut host::Host) {
    let connections = server
        .lobby
        .lock()
        .map(|lobby| {
            lobby
                .seats
                .iter()
                .filter(|(_, seat)| seat.left.is_none() && seat.connection != 0)
                .map(|(id, seat)| {
                    (
                        id.get(),
                        seat.connection,
                        seat.loaded == Some(lobby.world_epoch),
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for (id, connection, loaded) in connections {
        host.connection(id, connection);
        host.in_world(id, loaded);
    }
}

fn apply(server: &Shared, host: &mut host::Host) {
    let actions = host.outgoing();
    let mut confirmations = Vec::new();
    let mut moderation = Vec::new();
    let mut blasts = Vec::new();
    let mut lobby = server.lobby.lock().unwrap_or_else(|e| e.into_inner());
    for action in actions {
        match action {
            host::WorldAction::Moderate(command) => moderation.push(command),
            host::WorldAction::Enter {
                player,
                connection,
                prepared,
            } => {
                let id = PlayerId::new(player);
                let epoch = lobby.world_epoch;
                let name = lobby.name(id);
                // Said on the console when it is not taken: nothing else would show it.
                let refused = match lobby.seats.get(&id) {
                    None => Some("they left"),
                    Some(seat) if seat.left.is_some() || seat.connection != connection => {
                        Some("their game reconnected")
                    }
                    Some(seat) if seat.profile.is_none() => {
                        Some("they are not signed in with a ROME VI profile")
                    }
                    Some(seat) if seat.loaded != Some(epoch) => {
                        Some("their game answered before it was in free roam")
                    }
                    Some(_) => None,
                };
                if let Some(why) = refused {
                    warn!("player", "{name} · #{player} was not spawned: {why}");
                    continue;
                }
                if let Some(seat) = lobby.seats.get_mut(&id) {
                    if !seat.spawned {
                        if !seat
                            .motion
                            .authorize_teleport(prepared.spawn, Instant::now())
                        {
                            warn!(
                                "player",
                                "{name} · #{player} was not spawned: the movement check refused the place"
                            );
                            continue;
                        }
                        seat.spawned = true;
                        // Spawned (again): alive, with all their health.
                        seat.standing.respawn();
                        if let Some(player) = lobby.players.get_mut(&id) {
                            player.motion = Some(romevi_session::Motion {
                                sequence: 0,
                                transform: Some(prepared.spawn),
                            });
                        }
                    }
                    confirmations.push((player, prepared));
                }
            }
            host::WorldAction::Despawn(id) => {
                let id = PlayerId::new(id);
                if let Some(seat) = lobby.seats.get_mut(&id) {
                    seat.spawned = false;
                    seat.motion.restart();
                }
                if let Some(player) = lobby.players.get_mut(&id) {
                    player.motion = None;
                }
            }
            host::WorldAction::Fight(resource, rule) => {
                if let Ok(mut rules) = server.rules.lock() {
                    rules.change(&resource, rule);
                }
            }
            // Decided once the lobby is free (the blast referee takes it itself).
            host::WorldAction::Blast(resource, blast) => blasts.push((resource, blast)),
            host::WorldAction::Teleport(id, coords) => {
                let id = PlayerId::new(id);
                let Ok(pose) = romevi_session::Transform::new(coords, 0.0) else {
                    continue;
                };
                if !lobby
                    .seats
                    .get_mut(&id)
                    .is_some_and(|seat| seat.motion.authorize_teleport(pose, Instant::now()))
                {
                    continue;
                }
                if let Some(player) = lobby.players.get_mut(&id)
                    && let Some(motion) = &mut player.motion
                {
                    motion.transform = Some(pose);
                }
            }
        }
    }
    drop(lobby);
    for (resource, blast) in blasts {
        server.blast_order(&resource, blast);
    }
    for command in moderation {
        let source = command.source;
        match server.moderate(command) {
            Ok(message) => host.reply(source, &message),
            Err(error) => {
                warn!("admin", "moderation failed: {error:#}");
                host.reply(
                    source,
                    "Moderation failed; check the target and server console.",
                );
            }
        }
    }
    for (id, prepared) in confirmations {
        host.entered(id, &prepared);
    }
    // What the resources sent this turn, on its way to the players at once.
    host.flush();
}
