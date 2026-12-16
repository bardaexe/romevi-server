// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server sends this player: its views (with their log line), the roster, and its events.

use std::time::{Duration, Instant};

use romevi_session::Connection;

use crate::platform::session::{Session, clock};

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

/// The server's events for this player: its orders (spawn, teleport) and their answers.
pub(super) fn turn(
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
pub(super) fn changed_bucket(
    before: Option<&romevi_session::shared_world::Environment>,
    now: Option<&romevi_session::shared_world::Environment>,
) -> Option<u32> {
    let (before, now) = (before?, now?);
    (before.id == now.id && before.bucket != now.bucket).then_some(now.bucket)
}
