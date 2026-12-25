// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the local player aims at, for the server (`fight.aim`): while they aim, the entity the
//! game says they aim at (`GET_ENTITY_PLAYER_IS_FREE_AIMING_AT`) turned into the shared thing it
//! stands for (`world::registry::shared_of`), sent only when it changes and at most every
//! [`REPORT_EVERY`]. The rule ([`Aim`]) is pure; the game is behind [`Sight`].

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_session::action;
use romevi_session::packet::ToServer;
use serde_json::{Value, json};

use crate::game::local::Reading;
use crate::game::{Game, native};

/// The least time between two reports: at most 10 a second.
pub(crate) const REPORT_EVERY: Duration = Duration::from_millis(100);

/// The game, as the aim needs it.
pub(crate) trait Sight {
    /// The shared thing (a player's id or an entity's) the local player aims at; none for
    /// nothing, the map, or the game's own.
    fn aimed_at(&self) -> Option<u64>;
}

/// What was last sent, and when.
#[derive(Debug, Default)]
pub(crate) struct Aim {
    sent: Option<u64>,
    sent_at: Option<Instant>,
}

impl Aim {
    /// This frame at `now`: while `aiming`, what `sight` says they aim at; the report to send
    /// when it changed and the last one is [`REPORT_EVERY`] old (a change held back goes later).
    pub(crate) fn frame(
        &mut self,
        aiming: bool,
        sight: &impl Sight,
        now: Instant,
    ) -> Option<ToServer> {
        let wanted = if aiming { sight.aimed_at() } else { None };
        let ready = self
            .sent_at
            .is_none_or(|at| now.saturating_duration_since(at) >= REPORT_EVERY);
        if wanted == self.sent || !ready {
            return None;
        }
        (self.sent, self.sent_at) = (wanted, Some(now));
        Some(ToServer::Aim { target: wanted })
    }
}

static AIM: Mutex<Option<Aim>> = Mutex::new(None);
static OUTBOX: Mutex<Vec<ToServer>> = Mutex::new(Vec::new());

/// The game's answer to what the local player aims at.
struct GameSight<'g, 'a> {
    game: &'g Game<'a>,
}

impl Sight for GameSight<'_, '_> {
    fn aimed_at(&self) -> Option<u64> {
        let player = self.game.int(native!("PLAYER_ID"), &[])?;
        let results = self.game.call(
            native!("GET_ENTITY_PLAYER_IS_FREE_AIMING_AT"),
            &[json!(player), json!({"out": "entity"})],
        )?;
        if results.first().and_then(Value::as_bool) != Some(true) {
            return None;
        }
        let guid = u128::from_str_radix(results.get(1)?.as_str()?, 16).ok()?;
        crate::world::registry::shared_of(guid)
    }
}

/// Once a frame: the local player's aim, with the frame's reading.
pub(crate) fn tick(game: &Game, reading: Option<&Reading>) {
    let aiming = reading.is_some_and(|reading| reading.flags & action::AIMING != 0);
    let sight = GameSight { game };
    let report = AIM.lock().ok().and_then(|mut aim| {
        aim.get_or_insert_with(Aim::default)
            .frame(aiming, &sight, Instant::now())
    });
    if let Some(report) = report
        && let Ok(mut outbox) = OUTBOX.lock()
    {
        outbox.push(report);
    }
}

/// For the session thread: the aim reports to send.
pub(crate) fn reports() -> Vec<ToServer> {
    OUTBOX
        .lock()
        .map(|mut outbox| std::mem::take(&mut *outbox))
        .unwrap_or_default()
}

/// A new session: the server knows of no aim; nothing waits to be sent.
pub(crate) fn clear() {
    if let Ok(mut aim) = AIM.lock() {
        *aim = None;
    }
    if let Ok(mut outbox) = OUTBOX.lock() {
        outbox.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_session_hears_again_what_the_player_aims_at() {
        let sent = Aim {
            sent: Some(7),
            sent_at: Some(Instant::now()),
        };
        *AIM.lock().unwrap() = Some(sent);
        clear();
        assert!(AIM.lock().unwrap().is_none());
    }
}
