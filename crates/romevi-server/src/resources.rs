// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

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

/// How many requests wait for the resource service at most.
const QUEUE: usize = 128;
/// How long a caller waits for the service's answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(2);
/// How long `send_within` waits between two tries.
const RETRY: Duration = Duration::from_millis(5);
/// How often the console's catalog is published when no console line asks for it sooner.
const PUBLISH_EVERY: Duration = Duration::from_secs(2);
/// The scripts' time each turn.
const TICK_BUDGET: Duration = Duration::from_millis(5);
/// How long a turn waits for its first request.
const WAIT: Duration = Duration::from_millis(10);
/// The most requests one turn handles.
const MAX_REQUESTS: usize = 32;

/// What the resource service is asked.
enum Request {
    /// `RESOURCES`, `EVENT` or `UI` from a player: the seat, its connection, the frame.
    Frame(u64, u64, String, mpsc::SyncSender<Result<String, Error>>),
    /// A player's push stream opened, on that connection.
    Listen(u64, u64, mpsc::Sender<Outgoing>),
    /// `PUSH`: packets from a player's game.
    Push(u64, u64, Vec<u8>, mpsc::SyncSender<Result<Vec<u8>, Error>>),
    /// What the server tells resources on its own: each with the player it concerns.
    Events(Vec<(u64, romevi_session::resource::Event)>),
    /// A decision resources may refuse.
    Decide(crate::driving::Pending),
    /// A game's street proposals.
    Street(crate::streets::Asked),
    /// A change a game made to its own money.
    Money(crate::money::Proposal),
    /// A console line.
    Console(String),
    /// Stop every resource, then answer.
    Shutdown(mpsc::SyncSender<()>),
}

/// The handle to the resource service: the sending side of its queue.
pub(crate) struct Service(mpsc::SyncSender<Request>);

impl Service {
    /// Answer a player's text request (`RESOURCES`, `EVENT`, `UI`) for the seat `id` that
    /// `connection` holds.
    pub fn frame(&self, id: PlayerId, connection: u64, frame: &str) -> Result<String, Error> {
        self.call(|reply| Request::Frame(id.get(), connection, frame.to_owned(), reply))
    }

    /// Queue a request without waiting, then wait a while for its answer.
    fn call<T>(
        &self,
        build: impl FnOnce(mpsc::SyncSender<Result<T, Error>>) -> Request,
    ) -> Result<T, Error> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.0.try_send(build(reply)).map_err(|_| Error::Resource)?;
        answer
            .recv_timeout(ANSWER_WITHIN)
            .map_err(|_| Error::Resource)?
    }

    fn call_bytes(
        &self,
        build: impl FnOnce(mpsc::SyncSender<Result<Vec<u8>, Error>>) -> Request,
    ) -> Result<Vec<u8>, Error> {
        self.call(build)
    }

    /// Player `id`'s push stream opened on `connection`: it reads from `send`.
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

/// Queue `request`, trying again until `timeout` passed: false when the service is gone or its
/// queue stayed full.
fn send_within(send: &mpsc::SyncSender<Request>, request: Request, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let mut request = request;
    loop {
        match send.try_send(request) {
            Ok(()) => return true,
            Err(mpsc::TrySendError::Disconnected(_)) => return false,
            Err(mpsc::TrySendError::Full(back)) => {
                if Instant::now() >= deadline {
                    return false;
                }
                request = back;
                // The service empties its queue every few milliseconds.
                thread::sleep(RETRY);
            }
        }
    }
}

impl Server {
    /// Starts the resources of `starts` from `root`, with their database at `database`.
    pub fn set_resource_list(
        &self,
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
    ) -> anyhow::Result<()> {
        self.set_resources_with_assets(root, database, starts, Assets::new())
    }

    /// Starts the resource service, once: its thread builds the host (the start list's
    /// resources started) and runs it until the server is dropped.
    pub fn set_resources_with_assets(
        &self,
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
        assets: Assets,
    ) -> anyhow::Result<()> {
        const TAKEN: &str = "resource host already configured";
        if self.shared.resources.get().is_some() {
            anyhow::bail!(TAKEN);
        }
        let (send, requests) = mpsc::sync_channel(QUEUE);
        let (report, outcome) = mpsc::sync_channel::<anyhow::Result<()>>(1);
        let world = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("romevi-resources".into())
            .spawn(move || {
                match host::Host::with_assets(root, database, starts, assets, Some(world.clone())) {
                    // Run only while someone is there to hear that it started.
                    Ok(host) => {
                        if report.send(Ok(())).is_ok() {
                            run(&world, host, &requests);
                        }
                    }
                    Err(error) => {
                        if report.send(Err(error)).is_err() {
                            error!("resource", "the resource host stopped during startup");
                        }
                    }
                }
            })?;
        match outcome.recv() {
            Err(_) => anyhow::bail!("resource worker stopped during startup"),
            Ok(Err(error)) => return Err(error),
            Ok(Ok(())) => {}
        }
        self.shared
            .resources
            .set(Service(send))
            .map_err(|_| anyhow::anyhow!(TAKEN))
    }

    /// Reads console commands from `input`, one a line, for the resources. Nothing happens
    /// when no resource service runs.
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
                        // A console line waits for room rather than being dropped.
                        Ok(line) => {
                            if send.send(Request::Console(line)).is_err() {
                                return;
                            }
                        }
                        Err(error) => {
                            error!("server", "reading console input failed: {error}");
                            return;
                        }
                    }
                }
            })?;
        Ok(())
    }
}

/// The resource service's loop: until the server is dropped or nobody can send it a request.
fn run(world: &Weak<Shared>, mut host: host::Host, requests: &mpsc::Receiver<Request>) {
    let started = Instant::now();
    let mut entity_hooks = entity_api::EntityHooks::default();
    let mut published: Option<Instant> = None;
    let mut console_ran = false;
    loop {
        // Held strongly for this turn only.
        let Some(server) = world.upgrade() else {
            return;
        };
        if console_ran || published.is_none_or(|at| at.elapsed() >= PUBLISH_EVERY) {
            publish(&server, &host);
            published = Some(Instant::now());
            console_ran = false;
        }
        let players = {
            let mut lobby = server.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby.expire(Instant::now());
            script_players(&server, &lobby)
        };
        host.players(players);
        synchronize_connections(&server, &mut host);
        server.close_idle_buckets(Instant::now());
        host.runtime.tick(started.elapsed(), TICK_BUDGET);
        for answer in server.profiles.take_done() {
            match &answer.unreachable {
                Some(why) => {
                    host.runtime
                        .profile_unreachable(answer.player, answer.id, why);
                }
                None => {
                    host.runtime
                        .profile_result(answer.player, answer.id, &answer.profile);
                }
            }
        }
        let mut batch = Vec::new();
        match requests.recv_timeout(WAIT) {
            Ok(request) => batch.push(request),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        while batch.len() < MAX_REQUESTS {
            match requests.try_recv() {
                Ok(request) => batch.push(request),
                Err(_) => break,
            }
        }
        for request in batch {
            // A JOIN or RESUME may have happened while the thread waited.
            let players = {
                let lobby = server.lobby.lock().unwrap_or_else(|e| e.into_inner());
                script_players(&server, &lobby)
            };
            host.players(players);
            synchronize_connections(&server, &mut host);
            if handle(&server, &mut host, &mut entity_hooks, request) {
                console_ran = true;
            }
            apply(&server, &mut host);
        }
        host.ui_maintain(Instant::now());
        apply(&server, &mut host);
    }
}

/// One request of the service; true when it was a console line (the console's catalog is
/// published on the next turn).
fn handle(
    server: &Shared,
    host: &mut host::Host,
    entity_hooks: &mut entity_api::EntityHooks,
    request: Request,
) -> bool {
    match request {
        Request::Frame(id, connection, frame, reply) => {
            let answer = if seated(server, id, connection) {
                host.connection(id, connection);
                host.frame(id, &frame)
            } else {
                Err(Error::Key)
            };
            if reply.send(answer).is_err() {
                debug!("resource", "a player's request timed out before its answer");
            }
        }
        Request::Listen(id, connection, sender) => {
            // Otherwise the sender is dropped, which ends the stream at once.
            if seated(server, id, connection) {
                host.connection(id, connection);
                host.listen(id, connection, sender);
            }
        }
        Request::Push(id, connection, bytes, reply) => {
            let answer = if seated(server, id, connection) {
                host.connection(id, connection);
                host.push(id, &bytes).map(|()| Vec::new())
            } else {
                Err(Error::Key)
            };
            if reply.send(answer).is_err() {
                debug!("nui", "a player's packet timed out before its answer");
            }
        }
        Request::Events(events) => {
            for (source, event) in events {
                host.lifecycle(&event, source);
                buckets::hooks(&mut host.runtime, &event);
                entity_hooks.told(&mut host.runtime, Some(server), &event, source);
            }
        }
        Request::Decide(pending) => {
            let allowed = entity_hooks.asked(
                &mut host.runtime,
                Some(server),
                &pending.event(),
                pending.player().get(),
            );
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
            return true;
        }
        Request::Shutdown(done) => {
            host.stop_all();
            publish(server, host);
            let _ = done.send(());
        }
    }
    false
}

/// Whether `connection` holds player `id`'s seat, and the seat has not left.
fn seated(server: &Shared, id: u64, connection: u64) -> bool {
    server.lobby.lock().is_ok_and(|lobby| {
        lobby
            .seats
            .get(&PlayerId::new(id))
            .is_some_and(|seat| seat.connection == connection && seat.left.is_none())
    })
}

/// Tell the host which connection holds each seat, and whether its game is in free roam in
/// the current world.
fn synchronize_connections(server: &Shared, host: &mut host::Host) {
    let Ok(lobby) = server.lobby.lock() else {
        return;
    };
    for (id, seat) in &lobby.seats {
        if seat.left.is_some() || seat.connection == 0 {
            continue;
        }
        host.connection(id.get(), seat.connection);
        host.in_world(id.get(), seat.loaded == Some(lobby.world_epoch));
    }
}

/// Carry out what the resources asked of the world, hand the push streams what the resources
/// sent, and log what failed in the scripts.
fn apply(server: &Shared, host: &mut host::Host) {
    use host::WorldAction;
    let mut moderation = Vec::new();
    let mut blasts = Vec::new();
    let mut confirmed = Vec::new();
    {
        let mut lobby = server.lobby.lock().unwrap_or_else(|e| e.into_inner());
        for action in host.outgoing() {
            match action {
                WorldAction::Moderate(command) => moderation.push(command),
                WorldAction::Enter {
                    player,
                    connection,
                    prepared,
                } => {
                    if enter(&mut lobby, player, connection, &prepared) {
                        confirmed.push((player, prepared));
                    }
                }
                WorldAction::Despawn(player) => {
                    let id = PlayerId::new(player);
                    if let Some(seat) = lobby.seats.get_mut(&id) {
                        seat.spawned = false;
                        seat.motion.restart();
                    }
                    if let Some(listed) = lobby.players.get_mut(&id) {
                        listed.motion = None;
                    }
                }
                WorldAction::Fight(resource, rule) => {
                    if let Ok(mut rules) = server.rules.lock() {
                        rules.change(&resource, rule);
                    }
                }
                WorldAction::Blast(resource, blast) => blasts.push((resource, blast)),
                WorldAction::Teleport(player, coords) => {
                    let Ok(pose) = romevi_session::Transform::new(coords, 0.0) else {
                        continue;
                    };
                    let id = PlayerId::new(player);
                    let allowed = lobby
                        .seats
                        .get_mut(&id)
                        .is_some_and(|seat| seat.motion.authorize_teleport(pose, Instant::now()));
                    if !allowed {
                        continue;
                    }
                    if let Some(motion) = lobby
                        .players
                        .get_mut(&id)
                        .and_then(|listed| listed.motion.as_mut())
                    {
                        motion.transform = Some(pose);
                    }
                }
            }
        }
    }
    // The blast referee locks the lobby itself.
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
    for (player, prepared) in confirmed {
        host.entered(player, &prepared);
    }
    host.flush();
    // Everything of this step ran: what failed in it is logged, once.
    host.log_errors();
}

/// A game confirmed player `player`'s spawn on `connection`: whether the world takes it. A
/// player not yet in the world is put there.
fn enter(
    lobby: &mut crate::Lobby,
    player: u64,
    connection: u64,
    prepared: &entry::Prepared,
) -> bool {
    let id = PlayerId::new(player);
    let name = lobby.name(id);
    let refusal = match lobby.seats.get(&id) {
        None => Some("they left"),
        Some(seat) if seat.left.is_some() || seat.connection != connection => {
            Some("their game reconnected")
        }
        Some(seat) if seat.profile.is_none() => {
            Some("they are not signed in with a ROME VI profile")
        }
        Some(seat) if seat.loaded != Some(lobby.world_epoch) => {
            Some("their game answered before it was in free roam")
        }
        Some(_) => None,
    };
    if let Some(why) = refusal {
        warn!("player", "{name} · #{player} was not spawned: {why}");
        return false;
    }
    let spawn = prepared.pose();
    let Some(seat) = lobby.seats.get_mut(&id) else {
        return false;
    };
    if !seat.spawned {
        if !seat.motion.authorize_teleport(spawn, Instant::now()) {
            warn!(
                "player",
                "{name} · #{player} was not spawned: the movement check refused the place"
            );
            return false;
        }
        seat.spawned = true;
        seat.standing.respawn();
        if let Some(listed) = lobby.players.get_mut(&id) {
            listed.motion = Some(romevi_session::Motion {
                sequence: 0,
                transform: Some(spawn),
            });
        }
    }
    true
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

/// The players as resources see them: every lobby player whose seat is held, in the lobby's
/// order.
fn script_players(server: &Shared, lobby: &crate::Lobby) -> Vec<ScriptPlayer> {
    lobby
        .players
        .iter()
        .filter_map(|(id, listed)| {
            let seat = lobby.seats.get(id).filter(|seat| seat.left.is_none())?;
            let pose = lobby.pose(*id);
            let combat = pose.and_then(romevi_session::Transform::combat);
            let dead = pose.map(|pose| {
                seat.standing.dead()
                    || pose.action().has(romevi_session::action::DEAD)
                    || combat.is_some_and(|combat| combat.health == 0)
            });
            Some(ScriptPlayer {
                id: id.get(),
                name: listed.name.clone(),
                identifier: seat.profile.map(|profile| format!("romevi:{profile}")),
                coords: pose.map(romevi_session::Transform::position),
                dead,
                admin: server.is_admin(*id, seat),
                account: seat.account.clone(),
                health: combat.map(|_| seat.standing.health().0),
            })
        })
        .collect()
}
