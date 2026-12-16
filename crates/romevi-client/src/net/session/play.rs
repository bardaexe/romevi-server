// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Playing on the server: a synchronisation every [`SYNC_EVERY`], and what the server pushes in
//! between.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use romevi_session::packet::ToServer;
use romevi_session::{Connection, Listener, Pushed};

use crate::net::reconnect;
use crate::platform::launcher;
use crate::platform::session::{Session, Status};

use super::inbox::{ViewLog, turn};
use super::seat::Seat;

/// How often the game sends its player's state and reads everyone else's.
const SYNC_EVERY: Duration = Duration::from_millis(50);

/// How long after a push stream ended, or could not be opened, the game opens it again.
const LISTEN_AGAIN: Duration = Duration::from_secs(1);

impl Session {
    pub(super) fn play(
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

/// The server removed the player: taking the seat back would not help.
pub(super) fn final_error(error: &romevi_session::Error) -> bool {
    use romevi_session::Error;
    matches!(error, Error::Story | Error::Kicked | Error::Banned)
}
