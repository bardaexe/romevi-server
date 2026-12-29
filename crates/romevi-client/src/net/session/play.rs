// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Playing on the server: a synchronisation every so often (as the server
//! takes them, 50 ms from one that does not say), and what the server pushes in
//! between.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use romevi_link::{Connection, Listener};
use romevi_session::Pushed;
use romevi_session::datagram;
use romevi_session::packet::ToServer;

use crate::net::reconnect;
use crate::platform::launcher;
use crate::platform::session::{Session, Status};

use super::inbox::{ViewLog, send_shots, turn};
use super::seat::Seat;

/// How often, between two synchronisations, the game looks whether a page made a callback, a shot
/// was fired or a view came: each goes on its way then, not at the next synchronisation.
pub(super) const CALLBACK_LOOK: Duration = Duration::from_millis(2);

/// How long the next wait for a push may be, with `left` until the next synchronisation: at
/// most [`CALLBACK_LOOK`], so a page's callback or a shot waits no longer than that.
pub(super) fn look(left: Duration) -> Duration {
    left.min(CALLBACK_LOOK)
}

/// How long after a push stream ended, or could not be opened, the game opens it again.
const LISTEN_AGAIN: Duration = Duration::from_secs(1);

/// What the play loop keeps from one synchronisation to the next.
#[derive(Default)]
struct Playing {
    sequence: u32,
    epoch: u64,
    /// When the next synchronisation is due.
    due: Option<Instant>,
    /// The world the server was last told this game is in free roam in.
    reported: Option<u64>,
    /// What the server sends this player on its own; opened again when it ends, at most once a
    /// second.
    listener: Option<Listener>,
    listened: Option<Instant>,
    /// The roster's revision as last read, and when.
    roster: (u64, Option<Instant>),
    views: ViewLog,
    /// Views of another world read between two synchronisations, for the next one.
    early: Vec<romevi_session::Update>,
}

impl Session {
    pub(super) fn play(
        &self,
        connection: &mut Connection,
        seat: &mut Seat,
        launcher_lost: &AtomicBool,
        pages: &mut crate::pages::files::Pages,
    ) -> Result<(), String> {
        let mut playing = Playing::default();
        while !self.stop.load(Ordering::Relaxed) {
            if launcher_lost.load(Ordering::Relaxed) {
                return Err(launcher::REQUIRED.to_string());
            }
            listen(connection, &mut playing)?;
            self.report_free_roam(connection, &mut playing)?;
            let every = crate::platform::features::current()
                .map_or(datagram::SPACING, |features| features.sync_spacing());
            connection.sync_every(every);
            let next = next_due(playing.due, Instant::now(), every);
            playing.due = Some(next);
            playing.sequence = playing.sequence.wrapping_add(1);
            // The state is sent only once the game is in the server's world.
            let pose = self
                .pose()
                .filter(|_| playing.reported == Some(playing.epoch));
            // With it, the state of the shared vehicles this game simulates, and the body's pose.
            let simulated = simulated(pose.is_some(), playing.sequence);
            send_body_pose(connection, pose.is_some())?;
            match connection.synchronize_with(playing.epoch, playing.sequence, pose, &simulated) {
                Ok(newer) => {
                    let mut updates = std::mem::take(&mut playing.early);
                    updates.extend(newer);
                    if !updates.is_empty() {
                        self.watch.heard(Instant::now());
                    }
                    self.synchronized(connection, updates, pages, &mut playing)?;
                }
                Err(error) if final_error(&error) => return Err(error.to_string()),
                Err(error) => {
                    self.take_back(connection, seat, launcher_lost, pages, &mut playing, &error)?;
                }
            }
            self.pushes(connection, pages, &mut playing, next)?;
        }
        self.ending(connection)
    }

    /// The server lets the player into its world only once the game's story is ended.
    fn report_free_roam(
        &self,
        connection: &mut Connection,
        playing: &mut Playing,
    ) -> Result<(), String> {
        let epoch = playing.epoch;
        if self.story()? && playing.reported != Some(epoch) {
            match connection.report_loaded(epoch) {
                Ok(()) => {
                    tracing::info!("in the server's world (epoch {epoch}) in free roam");
                    playing.reported = Some(epoch);
                    self.set_in_world(true);
                }
                Err(error) if final_error(&error) => return Err(error.to_string()),
                Err(error) => tracing::warn!("reporting free roam failed: {error}"),
            }
        }
        Ok(())
    }

    /// A synchronisation answered: another world's epoch, the views, the pages' turn, and the
    /// server's events for this player.
    fn synchronized(
        &self,
        connection: &mut Connection,
        updates: Vec<romevi_session::Update>,
        pages: &mut crate::pages::files::Pages,
        playing: &mut Playing,
    ) -> Result<(), String> {
        if let Some(update) = updates.last()
            && update.world_epoch != playing.epoch
        {
            playing.epoch = update.world_epoch;
            self.set_in_world(false);
        }
        self.received(connection, updates, &mut playing.roster, &mut playing.views);
        // The resources' pages (NUI): their files, and their talk with the server.
        match pages.turn(connection) {
            Ok(()) => {}
            Err(error) if final_error(&error) => return Err(error.to_string()),
            // The next synchronisation finds out whether the connection is gone.
            Err(error) => tracing::warn!("pages (NUI): {error}"),
        }
        turn(connection, &[], &self.shown())
    }

    /// The connection was lost: take the seat back (or join again), and start outside the
    /// world again, with what the server ordered before forgotten.
    fn take_back(
        &self,
        connection: &mut Connection,
        seat: &mut Seat,
        launcher_lost: &AtomicBool,
        pages: &mut crate::pages::files::Pages,
        playing: &mut Playing,
        error: &romevi_session::Error,
    ) -> Result<(), String> {
        tracing::warn!(
            "connection lost ({error}); taking the seat back within {} s",
            reconnect::WINDOW.as_secs()
        );
        self.set_status(Status::Connecting);
        self.set_in_world(false);
        (playing.listener, playing.listened) = (None, None);
        self.reconnect(connection, seat, launcher_lost)?;
        playing.roster = (0, None);
        // A seat taken back starts outside the world again.
        playing.reported = None;
        pages.reconnected();
        crate::world::clear();
        crate::pages::radio::clear();
        crate::pages::photo::clear();
        crate::capture::clear();
        // Joined again, the connection is a new one, with a new voice lane.
        self.seated(connection);
        Ok(())
    }

    /// Until the next synchronisation at `next`: what the server pushes, as it arrives, and the
    /// pages' callbacks and this player's shots as soon as they are made (looked for every
    /// [`CALLBACK_LOOK`]).
    fn pushes(
        &self,
        connection: &mut Connection,
        pages: &mut crate::pages::files::Pages,
        playing: &mut Playing,
        next: Instant,
    ) -> Result<(), String> {
        loop {
            let left = next.saturating_duration_since(Instant::now());
            let pushed = match &playing.listener {
                Some(stream) => stream.wait(look(left)),
                None => {
                    std::thread::sleep(look(left));
                    None
                }
            };
            match pushed {
                None => {}
                Some(Pushed::Packets(packets)) => {
                    self.watch.heard(Instant::now());
                    self.pushed(connection, packets)?;
                }
                // The server removed the player: the connection closed with why.
                Some(Pushed::Closed(error)) if final_error(&error) => {
                    return Err(error.to_string());
                }
                Some(Pushed::Closed(error)) => {
                    tracing::warn!("the server's push stream ended ({error})");
                    playing.listener = None;
                }
            }
            self.views_now(connection, playing)?;
            take_body_poses(connection);
            if crate::combat::fight::waiting() || crate::combat::blasts::waiting() {
                send_shots(connection, &self.shown())?;
            }
            if crate::pages::host::callbacks_waiting() {
                callbacks_now(connection, pages)?;
            }
            if Instant::now() >= next {
                return Ok(());
            }
        }
    }

    /// The views that came since the last look, taken in now and not at the next synchronisation:
    /// that would draw the others later than they need to be.
    fn views_now(&self, connection: &mut Connection, playing: &mut Playing) -> Result<(), String> {
        match connection.arrived_views() {
            Ok(updates) if updates.is_empty() => Ok(()),
            // Another world's view waits for the synchronisation, which leaves the old one.
            Ok(updates)
                if updates
                    .iter()
                    .any(|update| update.world_epoch != playing.epoch) =>
            {
                playing.early.extend(updates);
                Ok(())
            }
            Ok(updates) => {
                self.watch.heard(Instant::now());
                self.received(connection, updates, &mut playing.roster, &mut playing.views);
                Ok(())
            }
            Err(error) if final_error(&error) => Err(error.to_string()),
            // The next synchronisation finds out whether the connection is gone.
            Err(_) => Ok(()),
        }
    }

    /// Packets the server pushed: its orders are the session's; the rest go to the pages, the
    /// natives, the in-game functions and the game's UI.
    fn pushed(
        &self,
        connection: &mut Connection,
        packets: Vec<romevi_session::packet::ToClient>,
    ) -> Result<(), String> {
        let mut orders = Vec::new();
        let others: Vec<romevi_session::packet::ToClient> = packets
            .into_iter()
            .filter_map(|packet| match packet {
                romevi_session::packet::ToClient::Order(order) => {
                    orders.push(order);
                    None
                }
                other => Some(other),
            })
            .collect();
        if !orders.is_empty() {
            turn(connection, &orders, &self.shown())?;
        }
        crate::pages::files::deliver(others);
        Ok(())
    }

    /// The loop ended: when the game is ending itself, the server is told why first.
    fn ending(&self, connection: &mut Connection) -> Result<(), String> {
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

/// When the synchronisation after the one that goes `now` is due, which itself was `due` then: the
/// pace holds however late the look at the clock came. After a stall it starts anew.
pub(super) fn next_due(due: Option<Instant>, now: Instant, every: Duration) -> Instant {
    due.filter(|due| now.saturating_duration_since(*due) < every)
        .unwrap_or(now)
        + every
}

/// The pages' callbacks, sent between two synchronisations. Errors are handled as the
/// synchronisation handles the pages' turn's.
fn callbacks_now(
    connection: &mut Connection,
    pages: &mut crate::pages::files::Pages,
) -> Result<(), String> {
    match pages.talk_now(connection) {
        Ok(()) => Ok(()),
        Err(error) if final_error(&error) => Err(error.to_string()),
        // The next synchronisation finds out whether the connection is gone.
        Err(error) => {
            tracing::warn!("pages (NUI): {error}");
            Ok(())
        }
    }
}

/// The server's push stream, opened again when it ended, at most once every [`LISTEN_AGAIN`].
fn listen(connection: &mut Connection, playing: &mut Playing) -> Result<(), String> {
    if playing.listener.is_none()
        && playing
            .listened
            .is_none_or(|at| at.elapsed() >= LISTEN_AGAIN)
    {
        playing.listened = Some(Instant::now());
        match connection.listen() {
            Ok(opened) => playing.listener = Some(opened),
            Err(error) if final_error(&error) => return Err(error.to_string()),
            // The next synchronisation finds out whether the connection is gone.
            Err(error) => tracing::warn!("the server's push stream: {error}"),
        }
    }
    Ok(())
}

/// The local player's newest body pose, sent while the game is in the server's world
/// (`sending`). A pose that cannot go is dropped: the next replaces it.
fn send_body_pose(connection: &mut Connection, sending: bool) -> Result<(), String> {
    let Some(pose) = crate::world::body_poses::outgoing().filter(|_| sending) else {
        return Ok(());
    };
    match connection.send_body_pose(&pose) {
        Ok(()) => Ok(()),
        Err(error) if final_error(&error) => Err(error.to_string()),
        // The synchronisation right after finds out whether the connection is gone.
        Err(_) => Ok(()),
    }
}

/// The other players' body poses that came, for the frame.
fn take_body_poses(connection: &mut Connection) {
    if let Ok(poses) = connection.body_poses() {
        crate::world::body_poses::arrived(poses);
    }
}

/// The state of the shared entities this game simulates, sent with the player's (`sending`). A
/// sync carries at most `MAX_REPORTS`: more take turns, by `sequence`.
fn simulated(sending: bool, sequence: u32) -> Vec<romevi_session::entity::Report> {
    if sending {
        let mut reports = crate::world::reports();
        let limit = romevi_session::state::MAX_REPORTS;
        if reports.len() > limit {
            let turn = (sequence as usize).wrapping_mul(limit) % reports.len();
            reports.rotate_left(turn);
        }
        reports
    } else {
        Vec::new()
    }
}

/// The server removed the player: taking the seat back would not help.
pub(super) fn final_error(error: &romevi_session::Error) -> bool {
    use romevi_session::Error;
    matches!(error, Error::Story | Error::Kicked(_) | Error::Banned)
}
