// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The connection to the server is lost: what the player sees of it, whatever the session thread does
//! ([`rule`], [`words`]), and what they answer. Not on the server for good (the join failed, the server
//! removed the player, the launcher was lost, or the player leaves), the game goes back to single player
//! rather than going on alone (`crate::frame::switch::drop_from_server`).

mod rule;
pub(super) mod words;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::game::Game;
use crate::net::reconnect::{self, LOST, Over};
use crate::pages::card::{self, Answer};
use crate::pages::notice;
use crate::platform::join;
use crate::platform::server_watch::Loss;
use crate::platform::session::{FrameView, Session, Status};

use super::switch::{self, Still};
use rule::{AWAY_AFTER, Act, Facts, Rule, Tell};

/// How long the player's answer is waited for when no card can be seen or answered (a safe start draws
/// nothing over the game): the game leaves by itself then.
const UNSEEN: Duration = Duration::from_secs(4);

struct Away {
    rule: Rule,
    still: Still,
    /// A card of this module's is up.
    told: bool,
    /// Since when the time to get back is over and no card that works was up.
    unseen: Option<Instant>,
}

static AWAY: Mutex<Away> = Mutex::new(Away {
    rule: Rule::new(),
    still: Still::new(),
    told: false,
    unseen: None,
});

fn away() -> MutexGuard<'static, Away> {
    AWAY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Once a frame. A switch under way says for itself what goes on.
pub(super) fn tick(game: &Game, session: &Session, view: &FrameView) {
    let mut away = away();
    if switch::under_way() {
        return away.forget();
    }
    if let Status::Offline(reason) = &view.status {
        away.forget();
        drop(away);
        return switch::drop_from_server(game, session, reason);
    }
    let now = Instant::now();
    let loss = session.watch.look(now);
    let over = loss
        .as_ref()
        .and_then(|loss| reconnect::over_now(loss, notice::holding(), now));
    let facts = Facts {
        lost: loss.as_ref().map(|loss| loss.since),
        over: over.is_some(),
        loading: join::loading(),
        online: view.me.is_some(),
    };
    let (tell, act) = away.rule.step(&facts, now);
    away.act(game, act, now);
    away.tell(tell, loss.as_ref().zip(Some(over.as_ref())), now);
    let leaves = away.leaves(session, over.as_ref(), now);
    if let Some(reason) = leaves {
        away.forget();
        drop(away);
        switch::leave_server(game, session, &reason);
    }
}

impl Away {
    fn act(&mut self, game: &Game, act: Option<Act>, now: Instant) {
        match act {
            None => {}
            Some(Act::Rise) => {
                tracing::info!("the connection is lost for longer: the camera goes up meanwhile");
                switch::close_menus();
                self.still.hold(game);
                switch::cover_for_a_card(game);
            }
            Some(Act::Return) => {
                tracing::info!("back on the server: the camera comes down where the player stands");
                self.still.let_go(game);
                super::join_hold::arm_for_switch(now);
            }
        }
    }

    /// Say what is to be said of `lost`: the loss, and whether its time is over.
    fn tell(&mut self, tell: Tell, lost: Option<(&Loss, Option<&Over>)>, now: Instant) {
        let said = match (tell, lost) {
            (Tell::Nothing, _) | (_, None) => {
                return self.hush();
            }
            (Tell::Line, _) => words::line(),
            (Tell::Card, Some((_, Some(over)))) => words::over(over),
            (Tell::Card, Some((loss, None))) => {
                let left = (loss.since + reconnect::WINDOW).saturating_duration_since(now);
                words::trying(reconnect::seconds(left), notice::held())
            }
        };
        self.told = true;
        card::show(said);
    }

    /// What the player answered: tried again, or why the game leaves the server now.
    fn leaves(&mut self, session: &Session, over: Option<&Over>, now: Instant) -> Option<String> {
        if !self.told {
            return None;
        }
        match card::answer() {
            Some(Answer::TryAgain) => {
                session.watch.again(now);
                return None;
            }
            Some(Answer::Leave) => {
                tracing::info!("the player leaves the server they lost the connection to");
                return Some(over.map_or(LOST, |over| &over.reason).to_owned());
            }
            // Only the card of a join has it.
            Some(Answer::Cancel) | None => {}
        }
        let over = over.filter(|_| !card::works(now));
        let Some(over) = over else {
            self.unseen = None;
            return None;
        };
        let since = *self.unseen.get_or_insert(now);
        (now.saturating_duration_since(since) >= UNSEEN).then(|| over.reason.clone())
    }

    fn hush(&mut self) {
        if std::mem::take(&mut self.told) {
            card::hide();
        }
    }

    /// Another part of the framework has the screen and the player now.
    fn forget(&mut self) {
        self.hush();
        self.rule = Rule::new();
        self.still = Still::new();
        self.unseen = None;
    }
}

/// From the launcher's line, about once a second: the game's own menu pauses the game, and with it this
/// module's frame, so it closes once the player has to see what became of the connection.
pub(super) fn close_menus_when_lost(session: &Session, now: Instant) {
    let lost = session.watch.loss();
    if needs_the_screen(&session.status(), lost.as_ref(), now) && switch::menu_open() {
        switch::close_menus();
    }
}

fn needs_the_screen(status: &Status, loss: Option<&Loss>, now: Instant) -> bool {
    let long = |loss: &Loss| now.saturating_duration_since(loss.since) >= AWAY_AFTER;
    matches!(status, Status::Offline(_)) || loss.is_some_and(long)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_s_menu_closes_only_for_what_the_player_has_to_see() {
        let now = Instant::now();
        let online = Status::Online { player: 1 };
        let loss = Loss {
            since: now,
            returning: true,
            gave_up: None,
        };
        assert!(!needs_the_screen(&online, None, now));
        assert!(!needs_the_screen(&online, Some(&loss), now));
        assert!(needs_the_screen(&online, Some(&loss), now + AWAY_AFTER));
        let gone = Status::Offline("Kicked.".to_owned());
        assert!(needs_the_screen(&gone, None, now));
    }
}
