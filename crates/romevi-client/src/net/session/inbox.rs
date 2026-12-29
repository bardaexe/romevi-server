// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server sends this player: its views (with their log line), the roster, and its events.

use romevi_session::Order;
use std::time::{Duration, Instant};

use romevi_link::Connection;
use romevi_session::remote::Arrivals;

use crate::platform::session::{Session, Shown, clock};

use super::play::final_error;

/// How often the roster is read when no view says it changed.
const ROSTER_EVERY: Duration = Duration::from_secs(10);

impl Session {
    /// Take the server's views in; read the roster again when they say it changed. `views`
    /// counts them for the log.
    pub(super) fn received(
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
                Line::Info(line) => {
                    tracing::info!("{line}");
                    // With the minute's views line, how far behind each player is drawn.
                    if let Some(delays) = delays_line(&self.drawn()) {
                        tracing::info!("{delays}");
                    }
                }
                Line::Warn(line) => tracing::warn!("{line}"),
            }
        }
        let Some(newest) = updates.last().map(|update| update.revision) else {
            return;
        };
        if let Some(round_trip) = connection.round_trip() {
            self.round_trip(round_trip);
        }
        if let Ok(mut state) = self.state.lock() {
            let now = clock();
            for update in &updates {
                state
                    .remotes
                    .receive(update.time, now, &update.players, &update.entities);
            }
        }
        if newest != roster.0 || roster.1.is_none_or(|at| at.elapsed() >= ROSTER_EVERY) {
            match connection.snapshot() {
                Ok(snapshot) => {
                    roster.0 = snapshot.revision;
                    if let Ok(mut state) = self.state.lock() {
                        state.roster = Some(snapshot);
                    }
                }
                // The next synchronisation finds out whether the connection is gone.
                Err(error) => tracing::warn!("reading who is on the server: {error}"),
            }
            roster.1 = Some(Instant::now());
        }
    }
}

/// How often the views' line is written.
const VIEWS_EVERY: Duration = Duration::from_secs(60);

/// Views in a row that cannot be read before the game warns that other players stand still.
const UNREAD_IN_A_ROW: u64 = 40;

/// A line for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Line {
    Info(String),
    Warn(String),
}

/// The views taken and those that could not be read, for the log: a line once a minute, and a
/// warning when many in a row cannot be read (the game would then stop taking the server's
/// views, and every other player would stand still). It changes nothing.
#[derive(Default)]
pub(super) struct ViewLog {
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
    pub(super) fn turn(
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

/// How another player is drawn: their id, how far behind the newest state (milliseconds), and how
/// their samples have been arriving, once enough came.
pub(super) type Drawn = (romevi_session::PlayerId, f64, Option<Arrivals>);

/// The line of how far behind the newest state each player in range is drawn, and what of it is
/// their connection's: how often their samples come and how much later than that. None with no
/// one in range.
pub(super) fn delays_line(players: &[Drawn]) -> Option<String> {
    if players.is_empty() {
        return None;
    }
    let each: Vec<String> = players
        .iter()
        .map(|(id, delay, arrivals)| {
            let samples = arrivals.map_or(String::new(), |Arrivals { every, late }| {
                format!(" (a sample every {every:.0} ms, up to {late:.0} ms late)")
            });
            format!("player {} {delay:.0} ms{samples}", id.get())
        })
        .collect();
    Some(format!("playback delay: {}", each.join(", ")))
}

/// What the fight has for the server: whether the hooks are on, what the weapons take and what was
/// gained before the shots with them, then the shots and the blasts.
fn shots(seen: &Shown) -> Vec<romevi_session::packet::ToServer> {
    let mut shots: Vec<_> = crate::combat::blasts::hooks_status().into_iter().collect();
    shots.extend(crate::combat::ammo::requests());
    shots.extend(crate::combat::fight::reports(|target| seen.of(target)));
    shots.extend(crate::combat::aim::reports());
    shots.extend(crate::combat::blasts::claims(seen.of(None)));
    shots
}

/// The server's orders for this player (spawn, teleport, answers) carried out, and what this
/// game has to tell the server sent.
pub(super) fn turn(
    connection: &mut Connection,
    orders: &[Order],
    seen: &Shown,
) -> Result<(), String> {
    // The server's clock, weather, population and telemetry settings: those of the player's
    // routing bucket, which a resource may change.
    let world = orders.iter().any(|order| matches!(order, Order::World(_)));
    let before = world.then(crate::platform::shared_world::current).flatten();
    if let Err(error) = crate::platform::shared_world::receive(orders) {
        tracing::warn!("the server's world settings were not understood: {error}");
    }
    if world
        && let Some(to) = changed_bucket(
            before.as_ref(),
            crate::platform::shared_world::current().as_ref(),
        )
    {
        // Another world: what the game brought into the old bucket's stays there.
        tracing::info!("in routing bucket {to} now");
        crate::world::moved();
    }
    // The server's console asked for the flight recorder: written off this thread.
    if orders
        .iter()
        .any(|order| matches!(order, Order::FlightRecord(_)))
    {
        crate::platform::recorder::write_in_background(crate::platform::recorder::Reason::Asked);
    }
    hand_out(orders);
    send_shots(connection, seen)?;
    // Seats and vehicles this game asks for, the peds' tasks that ended here, pickups.
    // What the player did with the game's UI for resources among them.
    let asked = crate::world::requests();
    if !asked.is_empty() {
        match connection.tell_every(&asked) {
            Ok(()) => {}
            Err(error) if final_error(&error) => return Err(error.to_string()),
            Err(error) => tracing::warn!("asking for a vehicle or a seat: {error}"),
        }
    }
    send_photos(connection)?;
    send_recordings(connection)?;
    // Each answer to a spawn on its own: one the server refuses does not take the others along.
    for answer in crate::world::answers() {
        match connection.tell_every(&[romevi_session::packet::ToServer::Spawned(answer)]) {
            Ok(()) => {}
            Err(error) if final_error(&error) => return Err(error.to_string()),
            Err(error) => tracing::warn!("answering a spawn: {error}"),
        }
    }
    refusals(connection)
}

/// This player's shots, and what exploded, was launched or caught fire here, with the server's
/// time of what the game shows; once a session, whether the game hooks are on. Sent as soon as
/// they are made: they do not wait for a synchronisation, nor for the server's word.
pub(super) fn send_shots(connection: &mut Connection, seen: &Shown) -> Result<(), String> {
    let shots = shots(seen);
    if shots.is_empty() {
        return Ok(());
    }
    match connection.tell_every(&shots) {
        Ok(()) => Ok(()),
        Err(error) if final_error(&error) => Err(error.to_string()),
        Err(error) => {
            tracing::warn!("reporting shots: {error}");
            Ok(())
        }
    }
}

/// What the server refused of what this game told it since the last look.
fn refusals(connection: &mut Connection) -> Result<(), String> {
    for error in connection.refused() {
        if final_error(&error) {
            return Err(error.to_string());
        }
        tracing::warn!("the server refused what this game told it: {error}");
    }
    Ok(())
}

/// Each order handed to the module it is for.
fn hand_out(orders: &[Order]) {
    // What exists in this game: the map, the places. Kept for the main thread (`places`).
    crate::world::features(orders);
    // The server's own radio station, played when a car near is tuned to it.
    crate::pages::radio::receive(orders);
    crate::pages::radio::tick();
    // The voice effects resources defined: the frames of speech name them.
    crate::voice::receive_effects(orders);
    // Photos of the frame the server asked for, once the player shares screenshots with it.
    crate::pages::photo::receive(orders);
    // Recordings the server asked for, once the player allowed them.
    crate::capture::receive(orders);
    crate::world::orders(orders);
    // The server's map of textures replaced in this game.
    crate::assets::orders(orders);
}

/// The parts of the photos the server asked for, a few at a time.
fn send_photos(connection: &mut Connection) -> Result<(), String> {
    let photos = crate::pages::photo::requests();
    if photos.is_empty() {
        return Ok(());
    }
    match connection.tell_every(&photos) {
        Ok(()) => Ok(()),
        Err(error) if final_error(&error) => Err(error.to_string()),
        Err(error) => {
            tracing::warn!("sending a photo: {error}");
            Ok(())
        }
    }
}

/// What the game says of the recordings the server asked for: started, refused, ended.
fn send_recordings(connection: &mut Connection) -> Result<(), String> {
    let told = crate::capture::requests(|| connection.capture_link());
    if told.is_empty() {
        return Ok(());
    }
    match connection.tell_every(&told) {
        Ok(()) => Ok(()),
        Err(error) if final_error(&error) => Err(error.to_string()),
        Err(error) => {
            tracing::warn!("telling the server of a recording: {error}");
            Ok(())
        }
    }
}

/// The routing bucket the player is in now, when it is not the one before (on the same
/// server's world).
pub(super) fn changed_bucket(
    before: Option<&romevi_session::shared_world::Environment>,
    now: Option<&romevi_session::shared_world::Environment>,
) -> Option<u32> {
    let (before, now) = (before?, now?);
    (before.id == now.id && before.bucket != now.bucket).then_some(now.bucket)
}
