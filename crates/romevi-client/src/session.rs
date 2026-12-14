//! Being online: the launcher link and the server connection, on their own threads.
//!
//! The game's frame tick never waits on the network. It publishes the local player's state here
//! and reads the other players back, interpolated ([`romevi_session::remote`]); the session
//! thread does the talking (binary views, over UDP when the server offers it). Between two
//! synchronisations it waits on the server's push stream, so what the server sends this player
//! (events, packets) is handled the moment it arrives. Playing needs the
//! launcher: it signs the player in to the server and holds the server's lease, and the game
//! leaves the server as soon as the launcher stops answering.

use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use romevi_session::packet::ToServer;
use romevi_session::remote::Remotes;
use romevi_session::{Connection, Listener, PLAYER_ROLE, PlayerId, Pushed, Snapshot, Transform};

use crate::launcher::{self, Joined, Link, Request};

/// How often the game sends its player's state and reads everyone else's.
const SYNC_EVERY: Duration = Duration::from_millis(50);
/// How often the roster is read when no view says it changed.
const ROSTER_EVERY: Duration = Duration::from_secs(10);

/// Milliseconds since the client started: the clock interpolation runs on.
pub(crate) fn clock() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}
/// How often the game tells the launcher it is still running.
const PING_EVERY: Duration = Duration::from_secs(2);
/// How long after a push stream ended, or could not be opened, the game opens it again.
const LISTEN_AGAIN: Duration = Duration::from_secs(1);
/// Attempts to take the seat back after the connection drops, a second apart.
const RESUME_ATTEMPTS: u32 = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Online {
        player: u64,
    },
    /// Not playing, and why, in words for the player.
    Offline(String),
}

#[derive(Default)]
struct State {
    pose: Option<Transform>,
    /// Who is on the server.
    roster: Option<Snapshot>,
    /// The players near this one, as the server's views gave them.
    remotes: Remotes,
    /// The server let this game into its world (it reported free roam there).
    in_world: bool,
    status: Option<Status>,
    /// The game's story is ended: the server may put the player in its world.
    free_roam: bool,
    /// Free roam cannot be reached in this game, and why.
    free_roam_failed: Option<String>,
    /// The game is ending itself: what to tell the server before leaving.
    ending: Option<ToServer>,
}

/// What the game tick and the session thread share.
#[derive(Clone, Default)]
pub struct Session {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
}

impl Session {
    /// Start connecting to the server the launcher chose (`ROMEVI_SERVER`).
    pub fn start() -> Session {
        let session = Session::default();
        session.set_status(Status::Connecting);
        let worker = session.clone();
        let spawned = std::thread::Builder::new()
            .name("romevi-session".into())
            .spawn(move || {
                let reason = match worker.run() {
                    Ok(()) => "You left the server.".to_string(),
                    Err(reason) => reason,
                };
                tracing::info!("offline: {reason}");
                worker.set_status(Status::Offline(reason));
            });
        if spawned.is_err() {
            session.set_status(Status::Offline("The session could not start.".into()));
        }
        session
    }

    /// The local player's latest state, from the frame tick.
    pub fn publish(&self, pose: Option<Transform>) {
        if let Ok(mut state) = self.state.lock() {
            state.pose = pose;
        }
    }

    /// Whether the game's story is ended (the frame tick's free roam).
    pub fn free_roam(&self, isolated: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.free_roam = isolated;
        }
    }

    /// Free roam cannot be reached: leave the server with `reason`.
    pub fn free_roam_failed(&self, reason: String) {
        if let Ok(mut state) = self.state.lock() {
            state.free_roam_failed = Some(reason);
        }
    }

    /// The other players near this one, where they are shown now (interpolated).
    pub fn others(&self) -> Vec<(PlayerId, Transform)> {
        self.state
            .lock()
            .map(|state| state.remotes.poses(clock()))
            .unwrap_or_default()
    }

    /// The shared vehicles near this player, where they are shown now (interpolated), with the
    /// server's decisions as its newest view has them.
    pub(crate) fn entities(&self) -> Vec<romevi_session::entity::Shared> {
        self.state
            .lock()
            .map(|state| state.remotes.entities(clock()))
            .unwrap_or_default()
    }

    /// The server's time (its milliseconds) of what is shown now: what a hit report names.
    pub fn shown_at(&self) -> Option<u32> {
        self.state.lock().ok()?.remotes.shown_at(clock())
    }

    /// Whether this game is in the server's world: others are shown only then.
    pub fn in_world(&self) -> bool {
        self.state.lock().is_ok_and(|state| state.in_world)
    }

    /// Who is on the server, as last read.
    pub fn roster(&self) -> Option<Snapshot> {
        self.state.lock().ok()?.roster.clone()
    }

    pub fn status(&self) -> Status {
        self.state
            .lock()
            .ok()
            .and_then(|s| s.status.clone())
            .unwrap_or(Status::Connecting)
    }

    /// Leave the server and give the lease back.
    pub fn leave(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// The game is ending itself: send the server `notice` (once, if the connection allows),
    /// then leave as [`Session::leave`] does. The session goes offline with the notice's
    /// reason.
    pub fn end(&self, notice: ToServer) {
        if let Ok(mut state) = self.state.lock() {
            state.ending = Some(notice);
        }
        self.stop.store(true, Ordering::Relaxed);
    }

    fn take_ending(&self) -> Option<ToServer> {
        self.state.lock().ok()?.ending.take()
    }

    fn set_status(&self, status: Status) {
        if let Ok(mut state) = self.state.lock() {
            state.status = Some(status);
        }
    }

    fn pose(&self) -> Option<Transform> {
        self.state.lock().ok().and_then(|s| s.pose)
    }

    /// Take the server's views in; read the roster again when they say it changed.
    fn received(
        &self,
        connection: &mut Connection,
        updates: Vec<romevi_session::Update>,
        roster: &mut (u64, Option<Instant>),
    ) {
        let Some(newest) = updates.last().map(|update| update.revision) else {
            return;
        };
        if let Ok(mut state) = self.state.lock() {
            let now = clock();
            for update in &updates {
                state
                    .remotes
                    .receive(update.time, now, &update.players, &update.entities);
            }
        }
        if newest != roster.0 || roster.1.is_none_or(|at| at.elapsed() >= ROSTER_EVERY) {
            if let Ok(snapshot) = connection.snapshot() {
                roster.0 = snapshot.revision;
                if let Ok(mut state) = self.state.lock() {
                    state.roster = Some(snapshot);
                }
            }
            roster.1 = Some(Instant::now());
        }
    }

    fn set_in_world(&self, in_world: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.in_world = in_world;
            if !in_world {
                state.remotes.clear();
            }
        }
    }

    /// Whether the story is ended, or why it never will be.
    fn story(&self) -> Result<bool, String> {
        let state = self
            .state
            .lock()
            .map_err(|_| "The session stopped.".to_string())?;
        match &state.free_roam_failed {
            Some(reason) => Err(reason.clone()),
            None => Ok(state.free_roam),
        }
    }

    fn run(&self) -> Result<(), String> {
        let link = Link::from_env().map_err(|_| launcher::REQUIRED.to_string())?;
        let server = std::env::var("ROMEVI_SERVER")
            .map_err(|_| "No server was chosen in the launcher.".to_string())?;
        let address = resolve(&server)
            .ok_or_else(|| format!("The server address {server} could not be found."))?;

        // The launcher has to stay with the game: lose it, and the game goes offline.
        let mut presence = link
            .presence()
            .map_err(|_| launcher::REQUIRED.to_string())?;
        presence
            .ping(None)
            .map_err(|_| launcher::REQUIRED.to_string())?;
        let launcher_lost = Arc::new(AtomicBool::new(false));
        {
            let (lost, stop) = (launcher_lost.clone(), self.stop.clone());
            std::thread::Builder::new()
                .name("romevi-launcher".into())
                .spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(PING_EVERY);
                        if presence.ping(None).is_err() {
                            lost.store(true, Ordering::Relaxed);
                            return;
                        }
                    }
                })
                .map_err(|_| "The session could not start.".to_string())?;
        }

        // Requests to the launcher are numbered, and the numbers only go up.
        let counter = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let reply = link
            .request(
                1,
                &Request::Join {
                    address: server.clone(),
                    role: PLAYER_ROLE.into(),
                },
            )
            .map_err(|error| match error {
                launcher::Error::Refused(reason) if !reason.is_empty() => reason,
                _ => launcher::REQUIRED.to_string(),
            })?;
        let joined: Joined =
            serde_json::from_value(reply).map_err(|_| launcher::REQUIRED.to_string())?;
        let mut connection = Connection::join_with_launcher(
            address,
            &joined.name,
            "",
            joined.ticket.as_deref(),
            joined.lease.as_deref(),
        )
        .map_err(|error| match error {
            romevi_session::Error::Io(error) => format!(
                "Could not reach the server at {address} ({error}). It may be off, or not open to the internet on that port."
            ),
            error => format!("The server refused to let you in: {error}."),
        })?;
        tracing::info!("joined {server} as player {}", connection.player_id);
        self.set_status(Status::Online {
            player: connection.player_id.get(),
        });

        // Telemetry, straight to the portal, while the server and the player allow it.
        let telemetry = crate::telemetry::start(link.clone(), counter.clone());
        // A server's profile prompts, shown here as the launcher shows them.
        let prompts = crate::profile_prompt::start(link.clone(), counter.clone());
        let mut pages =
            crate::pages::Pages::new(crate::settings::home().as_deref(), &address.to_string());
        crate::scripts::register_logger();
        let result = self.play(&mut connection, &launcher_lost, &mut pages);
        pages.close();
        self.stop.store(true, Ordering::Relaxed);
        telemetry.finish();
        prompts.finish();
        if let Some(lease) = joined.lease {
            let counter = counter.fetch_add(1, Ordering::AcqRel) + 1;
            let _ = link.request(counter, &Request::Leave { lease });
        }
        result
    }

    fn play(
        &self,
        connection: &mut Connection,
        launcher_lost: &AtomicBool,
        pages: &mut crate::pages::Pages,
    ) -> Result<(), String> {
        let mut sequence = 0u32;
        let mut epoch = 0u64;
        // The world the server was last told this game is in free roam in.
        let mut reported: Option<u64> = None;
        // What the server sends this player on its own; opened again when it ends, at most
        // once a second.
        let mut listener: Option<Listener> = None;
        let mut listened: Option<Instant> = None;
        // The roster's revision as last read, and when.
        let mut roster: (u64, Option<Instant>) = (0, None);
        // When this game last told the server it is there (the connection ends when quiet).
        let mut kept_alive = Instant::now();
        // Over UDP when the server offers it; TCP otherwise.
        if let Err(error) = connection.enable_datagrams() {
            tracing::info!("players' state goes over TCP: {error}");
        }
        while !self.stop.load(Ordering::Relaxed) {
            if launcher_lost.load(Ordering::Relaxed) {
                return Err(launcher::REQUIRED.to_string());
            }
            if listener.is_none() && listened.is_none_or(|at| at.elapsed() >= LISTEN_AGAIN) {
                listened = Some(Instant::now());
                match connection.listen() {
                    Ok(opened) => listener = Some(opened),
                    Err(error) if final_error(&error) => return Err(error.to_string()),
                    // The next synchronisation finds out whether the connection is gone.
                    Err(error) => tracing::warn!("the server's push stream: {error}"),
                }
            }
            // The server lets the player into its world only once the game's story is ended.
            if self.story()? && reported != Some(epoch) {
                match connection.report_loaded(epoch) {
                    Ok(()) => {
                        tracing::info!("in the server's world (epoch {epoch}) in free roam");
                        reported = Some(epoch);
                        self.set_in_world(true);
                    }
                    Err(error) if final_error(&error) => return Err(error.to_string()),
                    Err(error) => tracing::warn!("reporting free roam failed: {error}"),
                }
            }
            let started = Instant::now();
            sequence = sequence.wrapping_add(1);
            // The state is sent only once the game is in the server's world.
            let pose = self.pose().filter(|_| reported == Some(epoch));
            // With it, the state of the shared vehicles this game simulates.
            let simulated = if pose.is_some() {
                let mut reports = crate::vehicles::reports();
                reports.extend(crate::peds::reports());
                reports.extend(crate::objects::reports());
                // A sync carries at most `MAX_REPORTS`: more take turns.
                let limit = romevi_session::state::MAX_REPORTS;
                if reports.len() > limit {
                    let turn = (sequence as usize).wrapping_mul(limit) % reports.len();
                    reports.rotate_left(turn);
                }
                reports
            } else {
                Vec::new()
            };
            match connection.synchronize_with(epoch, sequence, pose, &simulated) {
                Ok(updates) => {
                    if let Some(update) = updates.last()
                        && update.world_epoch != epoch
                    {
                        epoch = update.world_epoch;
                        self.set_in_world(false);
                    }
                    self.received(connection, updates, &mut roster);
                    // The resources' pages (NUI): their files, and their talk with the server.
                    match pages.turn(connection) {
                        Ok(()) => {}
                        Err(error) if final_error(&error) => return Err(error.to_string()),
                        // The next synchronisation finds out whether the connection is gone.
                        Err(error) => tracing::warn!("pages (NUI): {error}"),
                    }
                    turn(connection, &[], self.shown_at())?;
                    if kept_alive.elapsed() >= romevi_session::KEEPALIVE_EVERY {
                        kept_alive = Instant::now();
                        match connection.keep_alive() {
                            Ok(()) => {}
                            Err(error) if final_error(&error) => return Err(error.to_string()),
                            // The next synchronisation finds out whether the connection is gone.
                            Err(error) => tracing::warn!("keeping the connection: {error}"),
                        }
                    }
                }
                Err(error) if final_error(&error) => return Err(error.to_string()),
                Err(error) => {
                    tracing::warn!("connection lost ({error}); taking the seat back");
                    self.set_status(Status::Connecting);
                    self.set_in_world(false);
                    (listener, listened) = (None, None);
                    resume(connection, &self.stop)?;
                    if let Err(error) = connection.enable_datagrams() {
                        tracing::info!("players' state goes over TCP: {error}");
                    }
                    // A seat taken back starts outside the world again.
                    reported = None;
                    pages.reconnected();
                    crate::world::clear();
                    crate::fight::clear();
                    crate::vehicles::clear();
                    crate::peds::clear();
                    crate::objects::clear();
                    crate::streets::clear();
                    crate::blasts::clear();
                    romevi_session::shared_world::clear();
                    self.set_status(Status::Online {
                        player: connection.player_id.get(),
                    });
                }
            }
            // Until the next synchronisation: what the server pushes, as it arrives.
            let next = started + SYNC_EVERY;
            loop {
                let left = next.saturating_duration_since(Instant::now());
                let Some(stream) = &listener else {
                    std::thread::sleep(left);
                    break;
                };
                match stream.wait(left) {
                    None => break,
                    Some(Pushed::Events(events)) => turn(connection, &events, self.shown_at())?,
                    Some(Pushed::Packets(packets)) => crate::pages::deliver(packets),
                    Some(Pushed::Closed(error)) => {
                        tracing::warn!("the server's push stream ended ({error})");
                        listener = None;
                    }
                }
            }
        }
        if let Some(notice) = self.take_ending() {
            let reason = match &notice {
                ToServer::Ended { reason, .. } => reason.clone(),
                _ => "The game ended.".to_owned(),
            };
            if let Err(error) = connection.push(&notice) {
                tracing::warn!("the server could not be told why the game ends: {error}");
            }
            return Err(reason);
        }
        Ok(())
    }
}

/// The server's events for this player: its orders (spawn, teleport) and their answers.
fn turn(
    connection: &mut Connection,
    events: &[romevi_session::resource::Event],
    seen: Option<u32>,
) -> Result<(), String> {
    // The server's clock, weather, population and telemetry settings: those of the player's
    // routing bucket, which a resource may change.
    let world = events.iter().any(|event| event.name == "romevi:world");
    let before = world.then(romevi_session::shared_world::current).flatten();
    if let Err(error) = romevi_session::shared_world::receive(events) {
        tracing::warn!("the server's world settings were not understood: {error}");
    }
    if world
        && let Some(to) = changed_bucket(
            before.as_ref(),
            romevi_session::shared_world::current().as_ref(),
        )
    {
        // Another world: what the game brought into the old bucket's stays there.
        tracing::info!("in routing bucket {to} now");
        crate::vehicles::moved();
        crate::streets::moved();
    }
    crate::world::orders(events);
    crate::fight::orders(events);
    crate::vehicles::orders(events);
    crate::peds::orders(events);
    crate::objects::orders(events);
    crate::streets::orders(events);
    crate::blasts::orders(events);
    // This player's shots, and what exploded, was launched or caught fire here, with the
    // server's time of what the game shows; once a session, whether the game hooks are on.
    let mut shots: Vec<_> = crate::blasts::hooks_status().into_iter().collect();
    shots.extend(crate::fight::reports(seen.unwrap_or(0)));
    shots.extend(crate::blasts::claims(seen.unwrap_or(0)));
    if !shots.is_empty() {
        match connection.push_all(&shots) {
            Ok(_) => {}
            Err(error) if final_error(&error) => return Err(error.to_string()),
            Err(error) => tracing::warn!("reporting shots: {error}"),
        }
    }
    // Seats and vehicles this game asks for, the peds' tasks that ended here, pickups.
    let mut asked = crate::vehicles::requests();
    asked.extend(crate::peds::requests());
    asked.extend(crate::objects::requests());
    asked.extend(crate::streets::requests());
    if !asked.is_empty() {
        match connection.push_all(&asked) {
            Ok(_) => {}
            Err(error) if final_error(&error) => return Err(error.to_string()),
            Err(error) => tracing::warn!("asking for a vehicle or a seat: {error}"),
        }
    }
    for answer in crate::world::answers() {
        match connection.send_event(&answer) {
            Ok(()) => {}
            Err(error) if final_error(&error) => return Err(error.to_string()),
            Err(error) => tracing::warn!("answering a spawn: {error}"),
        }
    }
    Ok(())
}

/// The routing bucket the player is in now, when it is not the one before (on the same
/// server's world).
fn changed_bucket(
    before: Option<&romevi_session::shared_world::Environment>,
    now: Option<&romevi_session::shared_world::Environment>,
) -> Option<u32> {
    let (before, now) = (before?, now?);
    (before.id == now.id && before.bucket != now.bucket).then_some(now.bucket)
}

/// The server removed the player: taking the seat back would not help.
fn final_error(error: &romevi_session::Error) -> bool {
    use romevi_session::Error;
    matches!(error, Error::Story | Error::Kicked | Error::Banned)
}

fn resume(connection: &mut Connection, stop: &AtomicBool) -> Result<(), String> {
    for _ in 0..RESUME_ATTEMPTS {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
        if connection.resume().is_ok() {
            return Ok(());
        }
    }
    Err("The connection to the server was lost.".into())
}

/// The server as `host:port`, as the launcher passes it.
fn resolve(server: &str) -> Option<SocketAddr> {
    let (_, port) = server.rsplit_once(':')?;
    port.parse::<u16>().ok().filter(|&port| port != 0)?;
    server.to_socket_addrs().ok()?.next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_only_host_and_port() {
        assert_eq!(
            resolve("127.0.0.1:4000"),
            Some("127.0.0.1:4000".parse().unwrap())
        );
        assert_eq!(resolve("[::1]:4000"), Some("[::1]:4000".parse().unwrap()));
        assert_eq!(resolve("127.0.0.1"), None);
        assert_eq!(resolve("127.0.0.1:0"), None);
    }

    #[test]
    fn a_routing_bucket_change_is_noticed() {
        let world = |bucket: u32| {
            romevi_session::shared_world::Environment::parse(&serde_json::json!({
                "schema": 2, "id": "a".repeat(32), "seconds": 10, "weather": 0,
                "revision": 1, "crowd": 1.0, "traffic": 1.0, "telemetry": true,
                "bucket": bucket
            }))
            .unwrap()
        };
        assert_eq!(changed_bucket(Some(&world(0)), Some(&world(4))), Some(4));
        assert_eq!(changed_bucket(Some(&world(4)), Some(&world(0))), Some(0));
        assert_eq!(changed_bucket(Some(&world(4)), Some(&world(4))), None);
        // The first reading, and another server's world, are no change of bucket.
        assert_eq!(changed_bucket(None, Some(&world(4))), None);
        let other = romevi_session::shared_world::Environment {
            id: "b".repeat(32),
            ..world(4)
        };
        assert_eq!(changed_bucket(Some(&world(0)), Some(&other)), None);
    }

    #[test]
    fn offline_without_the_launcher() {
        // No ROMEVI_LAUNCHER_PIPE in the test environment.
        let session = Session::default();
        assert_eq!(session.run(), Err(launcher::REQUIRED.to_string()));
    }
}
