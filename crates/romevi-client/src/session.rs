// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Being online: the launcher link and the server connection, on their own threads.
//!
//! The game's frame tick never waits on the network. It publishes the local player's state here
//! and reads the other players back, interpolated ([`romevi_session::remote`]); the session
//! thread does the talking (one QUIC connection: requests on a stream, the players' state as
//! datagrams, binary views back the same way). Between two
//! synchronisations it waits on the server's push stream, so what the server sends this player
//! (events, packets) is handled the moment it arrives. Playing needs the
//! launcher: it signs the player in to the server and holds the server's lease, and the game
//! leaves the server as soon as the launcher stops answering.

use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use romevi_session::packet::ToServer;
use romevi_session::quic::{Fingerprint, Trust};
use romevi_session::remote::Remotes;
use romevi_session::{Connection, Listener, PLAYER_ROLE, PlayerId, Pushed, Snapshot, Transform};

use crate::platform::launcher::{self, Joined, Link, Request};
use crate::platform::settings;
use crate::reconnect::{self, Next, Way, Window};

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
/// What a player sees when the launcher gave no key for a server on another PC.
const UPDATE_LAUNCHER: &str = "Update the ROME VI launcher to join this server.";

/// Whom the game trusts as the server at `address`: the key the launcher was given for it (the
/// portal vouches for it). Without one, only a server on this PC: the game never connects to
/// another without a pin.
fn trust(address: SocketAddr, key: Option<&str>) -> Result<Trust, String> {
    match key {
        Some(key) => key
            .parse::<Fingerprint>()
            .map(Trust::Key)
            .map_err(|_| UPDATE_LAUNCHER.to_string()),
        None if address.ip().to_canonical().is_loopback() => Ok(Trust::Loopback),
        None => Err(UPDATE_LAUNCHER.to_string()),
    }
}

/// What a player sees when the server could not be reached.
fn unreachable(address: SocketAddr, error: &std::io::Error) -> String {
    format!(
        "Could not reach the server at {address} ({error}). It may be off, or its UDP port is not open to the internet. Some networks block UDP."
    )
}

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

    /// How old the newest sample of `player` is, in milliseconds (the stand-ins' check line).
    pub(crate) fn sample_age(&self, player: PlayerId) -> Option<f64> {
        self.state.lock().ok()?.remotes.age(player, clock())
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

    /// Take the server's views in; read the roster again when they say it changed. `views`
    /// counts them for the log.
    fn received(
        &self,
        connection: &mut Connection,
        updates: Vec<romevi_session::Update>,
        roster: &mut (u64, Option<Instant>),
        views: &mut ViewLog,
    ) {
        let listed = updates
            .last()
            .map(|update| (update.players.len(), update.entities.len()));
        for line in views.turn(
            Instant::now(),
            updates.len(),
            connection.skipped_views(),
            listed,
        ) {
            match line {
                Line::Info(line) => tracing::info!("{line}"),
                Line::Warn(line) => tracing::warn!("{line}"),
            }
        }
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
        let server = settings::server()
            .ok_or_else(|| "No server was chosen in the launcher.".to_string())?;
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
        let counter = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let mut seat = Seat {
            link: link.clone(),
            counter: counter.clone(),
            server: server.clone(),
            address,
            lease: None,
        };
        let joined = seat.ask().map_err(|error| match error {
            launcher::Error::Refused(reason) if !reason.is_empty() => reason,
            _ => launcher::REQUIRED.to_string(),
        })?;
        if let Some(path) = romevi_session::quic::keylog::path() {
            tracing::warn!("{}", romevi_session::quic::keylog::warning(&path));
        }
        let mut connection = seat.enter(joined).map_err(|error| match error {
            Entry::Trust(message) => message,
            Entry::Session(romevi_session::Error::Io(error)) => unreachable(address, &error),
            Entry::Session(error @ romevi_session::Error::Identity) => error.to_string(),
            Entry::Session(error) => format!("The server refused to let you in: {error}."),
        })?;
        tracing::info!("joined {server} as player {}", connection.player_id);
        self.set_status(Status::Online {
            player: connection.player_id.get(),
        });

        // Telemetry, straight to the portal, while the server and the player allow it.
        let telemetry = crate::telemetry::start(link.clone(), counter.clone());
        // A server's profile prompts, shown here as the launcher shows them.
        let prompts = crate::profile_prompt::start(link.clone(), counter.clone());
        let mut pages = crate::pages::Pages::new(settings::home().as_deref(), &address.to_string());
        crate::scripts::register_logger();
        let result = self.play(&mut connection, &mut seat, &launcher_lost, &mut pages);
        reconnect::hide();
        pages.close();
        self.stop.store(true, Ordering::Relaxed);
        telemetry.finish();
        prompts.finish();
        let lease = seat.lease.take();
        seat.give_back(lease);
        result
    }

    fn play(
        &self,
        connection: &mut Connection,
        seat: &mut Seat,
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
        let mut views = ViewLog::default();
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
                let mut reports = crate::world::vehicles::reports();
                reports.extend(crate::world::peds::reports());
                reports.extend(crate::world::objects::reports());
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
                    self.received(connection, updates, &mut roster, &mut views);
                    // The resources' pages (NUI): their files, and their talk with the server.
                    match pages.turn(connection) {
                        Ok(()) => {}
                        Err(error) if final_error(&error) => return Err(error.to_string()),
                        // The next synchronisation finds out whether the connection is gone.
                        Err(error) => tracing::warn!("pages (NUI): {error}"),
                    }
                    turn(connection, &[], self.shown_at())?;
                }
                Err(error) if final_error(&error) => return Err(error.to_string()),
                Err(error) => {
                    tracing::warn!(
                        "connection lost ({error}); taking the seat back within {} s",
                        reconnect::WINDOW.as_secs()
                    );
                    self.set_status(Status::Connecting);
                    self.set_in_world(false);
                    (listener, listened) = (None, None);
                    self.reconnect(connection, seat, launcher_lost)?;
                    roster = (0, None);
                    // A seat taken back starts outside the world again.
                    reported = None;
                    pages.reconnected();
                    crate::world::spawn::clear();
                    crate::combat::fight::clear();
                    crate::world::vehicles::clear();
                    crate::world::peds::clear();
                    crate::world::objects::clear();
                    crate::world::streets::clear();
                    crate::ui::clear();
                    crate::combat::blasts::clear();
                    romevi_session::shared_world::clear();
                    romevi_session::features::clear();
                    crate::world::places::clear();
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
                    // The server removed the player: the connection closed with why.
                    Some(Pushed::Closed(error)) if final_error(&error) => {
                        return Err(error.to_string());
                    }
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

/// How often the views' line is written.
const VIEWS_EVERY: Duration = Duration::from_secs(60);
/// Views in a row that cannot be read before the game warns that other players stand still.
const UNREAD_IN_A_ROW: u64 = 40;

/// A line for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    Info(String),
    Warn(String),
}

/// The views taken and those that could not be read, for the log: a line once a minute, and a
/// warning when many in a row cannot be read (the game would then stop taking the server's
/// views, and every other player would stand still). It changes nothing.
#[derive(Default)]
struct ViewLog {
    /// Since when this minute's views are counted.
    since: Option<Instant>,
    taken: u64,
    unread: u64,
    /// The connection's count of views it could not read, as last seen.
    skipped: u64,
    /// Views in a row that could not be read, and whether that was warned of.
    in_a_row: u64,
    warned: bool,
    /// Players and entities the newest view listed.
    listed: (usize, usize),
}

impl ViewLog {
    /// One synchronisation: `taken` views read, the connection's count of views it could not
    /// read (`skipped`, since it was made: a new connection starts again from 0), and what the
    /// newest view read listed. The lines to write.
    fn turn(
        &mut self,
        now: Instant,
        taken: usize,
        skipped: u64,
        listed: Option<(usize, usize)>,
    ) -> Vec<Line> {
        let mut lines = Vec::new();
        let unread = if skipped >= self.skipped {
            skipped - self.skipped
        } else {
            skipped
        };
        self.skipped = skipped;
        self.taken = self.taken.saturating_add(taken as u64);
        self.unread = self.unread.saturating_add(unread);
        if let Some(listed) = listed {
            self.listed = listed;
        }
        if taken > 0 {
            self.in_a_row = 0;
            if self.warned {
                self.warned = false;
                lines.push(Line::Info(
                    "the server's views can be read again".to_owned(),
                ));
            }
        } else {
            self.in_a_row = self.in_a_row.saturating_add(unread);
        }
        if self.in_a_row > UNREAD_IN_A_ROW && !self.warned {
            self.warned = true;
            lines.push(Line::Warn(format!(
                "the server's views cannot be read ({} in a row): other players stand still",
                self.in_a_row
            )));
        }
        let since = *self.since.get_or_insert(now);
        if now.saturating_duration_since(since) >= VIEWS_EVERY {
            lines.push(Line::Info(format!(
                "views: {} taken in the last minute, {} could not be read; {} players and {} entities listed",
                self.taken, self.unread, self.listed.0, self.listed.1
            )));
            self.since = Some(now);
            self.taken = 0;
            self.unread = 0;
        }
        lines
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
        crate::world::vehicles::moved();
        crate::world::streets::moved();
    }
    // What exists in this game: the map, the places. Kept for the main thread (`places`).
    let before = romevi_session::features::current();
    if let Err(error) = romevi_session::features::receive(events) {
        tracing::warn!("the server's features were not understood: {error}");
    }
    crate::world::places::received(
        before.as_ref(),
        romevi_session::features::current().as_ref(),
    );
    crate::world::spawn::orders(events);
    crate::combat::fight::orders(events);
    crate::world::vehicles::orders(events);
    crate::world::peds::orders(events);
    crate::world::objects::orders(events);
    crate::world::streets::orders(events);
    crate::combat::blasts::orders(events);
    // This player's shots, and what exploded, was launched or caught fire here, with the
    // server's time of what the game shows; once a session, whether the game hooks are on.
    let mut shots: Vec<_> = crate::combat::blasts::hooks_status().into_iter().collect();
    shots.extend(crate::combat::fight::reports(seen.unwrap_or(0)));
    shots.extend(crate::combat::blasts::claims(seen.unwrap_or(0)));
    if !shots.is_empty() {
        match connection.push_all(&shots) {
            Ok(_) => {}
            Err(error) if final_error(&error) => return Err(error.to_string()),
            Err(error) => tracing::warn!("reporting shots: {error}"),
        }
    }
    // Seats and vehicles this game asks for, the peds' tasks that ended here, pickups.
    let mut asked = crate::world::vehicles::requests();
    asked.extend(crate::world::peds::requests());
    asked.extend(crate::world::objects::requests());
    asked.extend(crate::world::streets::requests());
    // What the player did with the game's UI for resources.
    asked.extend(crate::ui::requests());
    if !asked.is_empty() {
        match connection.push_all(&asked) {
            Ok(_) => {}
            Err(error) if final_error(&error) => return Err(error.to_string()),
            Err(error) => tracing::warn!("asking for a vehicle or a seat: {error}"),
        }
    }
    for answer in crate::world::spawn::answers() {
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

/// Why joining failed: no key to trust the server by, or the server's answer.
enum Entry {
    /// The words for the player.
    Trust(String),
    Session(romevi_session::Error),
}

/// What the game joined the server with, and how it joins again when its seat is gone.
struct Seat {
    link: Link,
    /// Requests to the launcher are numbered, and the numbers only go up.
    counter: Arc<std::sync::atomic::AtomicU64>,
    server: String,
    address: SocketAddr,
    /// The launcher's lease the game is on the server with, given back when it leaves.
    lease: Option<String>,
}

impl Seat {
    fn next(&self) -> u64 {
        self.counter.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Ask the launcher to sign in to the server and open its lease.
    fn ask(&self) -> Result<Joined, launcher::Error> {
        let reply = self.link.request(
            self.next(),
            &Request::Join {
                address: self.server.clone(),
                role: PLAYER_ROLE.into(),
            },
        )?;
        serde_json::from_value(reply).map_err(|_| launcher::Error::Protocol)
    }

    /// Join with what the launcher gave, trusting the server by the key it gave; the lease is
    /// kept while on the server, and given back when the join fails.
    fn enter(&mut self, joined: Joined) -> Result<Connection, Entry> {
        let trust = match trust(self.address, joined.key.as_deref()) {
            Ok(trust) => trust,
            Err(message) => {
                self.give_back(joined.lease);
                return Err(Entry::Trust(message));
            }
        };
        match Connection::join_with_launcher(
            self.address,
            trust,
            &joined.name,
            "",
            joined.ticket.as_deref(),
            joined.lease.as_deref(),
        ) {
            Ok(connection) => {
                let before = std::mem::replace(&mut self.lease, joined.lease);
                self.give_back(before);
                Ok(connection)
            }
            Err(error) => {
                self.give_back(joined.lease);
                Err(Entry::Session(error))
            }
        }
    }

    /// The seat is gone: join again as a new player, with a new sign-in and lease (and the
    /// server's key as the portal lists it now).
    fn join_again(&mut self) -> Result<Connection, Entry> {
        let joined = self.ask().map_err(|error| {
            tracing::warn!("the launcher could not join again: {error}");
            Entry::Session(romevi_session::Error::Io(std::io::Error::other(
                "the launcher could not join",
            )))
        })?;
        self.enter(joined)
    }

    /// Give a lease back to the launcher.
    fn give_back(&self, lease: Option<String>) {
        if let Some(lease) = lease {
            let _ = self.link.request(self.next(), &Request::Leave { lease });
        }
    }
}

impl Session {
    /// The connection to the server dropped: get back on within [`reconnect::WINDOW`], with the
    /// notice over the game counting down, or give up and say why.
    fn reconnect(
        &self,
        connection: &mut Connection,
        seat: &mut Seat,
        launcher_lost: &AtomicBool,
    ) -> Result<(), String> {
        let window = Window::new(Instant::now());
        reconnect::show(window.deadline());
        let result = self.get_back(connection, seat, launcher_lost, window);
        reconnect::hide();
        result
    }

    fn get_back(
        &self,
        connection: &mut Connection,
        seat: &mut Seat,
        launcher_lost: &AtomicBool,
        window: Window,
    ) -> Result<(), String> {
        let mut way = Way::Resume;
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            if launcher_lost.load(Ordering::Relaxed) {
                return Err(launcher::REQUIRED.to_string());
            }
            let Some(left) = window.left(Instant::now()) else {
                tracing::warn!(
                    "not back on the server within {} s",
                    reconnect::WINDOW.as_secs()
                );
                return Err(reconnect::LOST.to_string());
            };
            std::thread::sleep(reconnect::RETRY_EVERY.min(left));
            let tried = match way {
                Way::Resume => connection.resume(),
                Way::Join => match seat.join_again() {
                    Ok(joined) => {
                        *connection = joined;
                        Ok(())
                    }
                    // No key to trust the server by: trying again would not help.
                    Err(Entry::Trust(message)) => return Err(message),
                    Err(Entry::Session(error)) => Err(error),
                },
            };
            let error = match tried {
                Ok(()) => {
                    match way {
                        Way::Resume => tracing::info!("took the seat back"),
                        Way::Join => tracing::info!(
                            "joined again as player {} (the seat was gone)",
                            connection.player_id
                        ),
                    }
                    return Ok(());
                }
                Err(error) => error,
            };
            match reconnect::after(way, &error) {
                Next::End(reason) => return Err(reason),
                Next::Again(next) => {
                    if next != way {
                        tracing::info!(
                            "the server no longer has the seat ({error}); joining again"
                        );
                    } else {
                        tracing::debug!("not back on the server yet: {error}");
                    }
                    way = next;
                }
            }
        }
    }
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
    fn the_game_trusts_the_key_the_launcher_gave_and_without_one_only_this_pc() {
        let far: SocketAddr = "203.0.113.5:46060".parse().unwrap();
        let near: SocketAddr = "127.0.0.1:46060".parse().unwrap();
        let key = "ab".repeat(32);
        assert_eq!(trust(far, Some(&key)), Ok(Trust::Key(key.parse().unwrap())));
        assert_eq!(
            trust(near, Some(&key.to_uppercase())),
            Ok(Trust::Key(key.parse().unwrap()))
        );
        // No key (an older launcher): only a server on this PC.
        assert_eq!(trust(near, None), Ok(Trust::Loopback));
        assert_eq!(
            trust("[::1]:46060".parse().unwrap(), None),
            Ok(Trust::Loopback)
        );
        assert_eq!(trust(far, None), Err(UPDATE_LAUNCHER.to_string()));
        // A key that is not one: never connected.
        assert_eq!(trust(far, Some("abc")), Err(UPDATE_LAUNCHER.to_string()));
        assert_eq!(
            trust(near, Some(&"zz".repeat(32))),
            Err(UPDATE_LAUNCHER.to_string())
        );
    }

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
    fn the_views_are_counted_once_a_minute_and_unreadable_ones_warned_of() {
        let start = Instant::now();
        let second = |n: u64| start + Duration::from_secs(n);
        let mut views = ViewLog::default();
        assert!(views.turn(start, 1, 0, Some((1, 3))).is_empty());
        assert!(views.turn(second(30), 2, 1, Some((2, 4))).is_empty());
        assert_eq!(
            views.turn(second(60), 1, 1, None),
            [Line::Info(
                "views: 4 taken in the last minute, 1 could not be read; 2 players and 4 entities listed"
                    .to_owned()
            )]
        );
        // Counted again from there.
        assert!(views.turn(second(61), 0, 1, None).is_empty());
        // Many in a row unread: warned once, and told when they read again.
        assert!(views.turn(second(62), 0, 21, None).is_empty());
        let warned = views.turn(second(63), 0, 42, None);
        assert_eq!(
            warned,
            [Line::Warn(
                "the server's views cannot be read (41 in a row): other players stand still"
                    .to_owned()
            )]
        );
        assert!(views.turn(second(64), 0, 50, None).is_empty());
        assert_eq!(
            views.turn(second(65), 1, 50, Some((1, 0))),
            [Line::Info(
                "the server's views can be read again".to_owned()
            )]
        );
        // A new connection counts from 0 again.
        assert!(views.turn(second(66), 1, 2, None).is_empty());
        assert_eq!(
            views.turn(second(121), 0, 2, None),
            [Line::Info(
                "views: 2 taken in the last minute, 51 could not be read; 1 players and 0 entities listed"
                    .to_owned()
            )]
        );
    }

    #[test]
    fn offline_without_the_launcher() {
        // No ROMEVI_LAUNCHER_PIPE in the test environment.
        let session = Session::default();
        assert_eq!(session.run(), Err(launcher::REQUIRED.to_string()));
    }
}
