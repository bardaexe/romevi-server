// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players connecting while resources decide, on the running server: the arrivals
//! (`identity::arrivals`, the rules) with the control stream each one waits on, and the calls
//! the resources make about them. Lock order: the desk, then the world's lock; never the other
//! way round.
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use romevi_session::{Error, Held, PlayerId};

use crate::app::Hub;
use crate::identity::arrivals::{self, Allowed, Arrivals, Newcomer, Refusal, Released};

/// The most arrivals whose player is remembered for `arrival:GetPlayer()` after they joined,
/// and the most ended waits kept for the resources to hear.
const MAX_REMEMBERED: usize = 4096;

/// What a waiting control stream is told.
#[derive(Debug)]
pub(crate) enum Answer {
    /// Show this (`HELD`).
    Held(Held),
    /// They took a seat: its player, its connection's number and its resume token.
    Seated(PlayerId, u64, String),
    /// They are not let in.
    Refused(Error),
}

/// How a wait that resources decided on ended (`Player.OnConnectingEnded`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Joined(PlayerId),
    Refused,
    /// Their game went away while they waited.
    Left,
}

impl Outcome {
    /// The word a script reads.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Outcome::Joined(_) => "joined",
            Outcome::Refused => "refused",
            Outcome::Left => "left",
        }
    }
}

/// One wait that ended, for the resources' hook.
#[derive(Clone, Debug)]
pub(crate) struct Ending {
    pub(crate) arrival: u64,
    pub(crate) who: Newcomer,
    pub(crate) outcome: Outcome,
}

/// The arrivals, the control stream each waits on, and what the resources are still to hear.
#[derive(Default)]
pub(crate) struct Desk {
    book: Arrivals,
    answers: BTreeMap<u64, mpsc::Sender<Answer>>,
    /// The arrival `Player.OnConnecting` is being fired for: the only one a resource may hold.
    asking: Option<u64>,
    ended: Vec<Ending>,
    /// The player each arrival became, the newest [`MAX_REMEMBERED`].
    became: BTreeMap<u64, PlayerId>,
    /// How many launchers have announced a game that is starting for this server.
    starting: Arc<AtomicUsize>,
}

impl Desk {
    /// Tell arrival `id`'s control stream `answer`; false when nobody waits on it any more.
    fn tell(&self, id: u64, answer: Answer) -> bool {
        self.answers
            .get(&id)
            .is_some_and(|stream| stream.send(answer).is_ok())
    }

    fn tell_held(&self, id: u64, held: Option<Held>) {
        if let Some(held) = held {
            self.tell(id, Answer::Held(held));
        }
    }

    /// Arrival `id` stops waiting with `outcome`; its end is heard when a resource decided.
    fn end(&mut self, id: u64, outcome: Outcome) {
        self.answers.remove(&id);
        let Some(arrival) = self.book.take(id) else {
            return;
        };
        if let Outcome::Joined(player) = outcome {
            self.became.insert(id, player);
            while self.became.len() > MAX_REMEMBERED {
                self.became.pop_first();
            }
        }
        if arrival.decided {
            // A seat freed before the resources ever saw it is never heard: the oldest go.
            if self.ended.len() >= MAX_REMEMBERED {
                self.ended.remove(0);
            }
            self.ended.push(Ending {
                arrival: id,
                who: arrival.who,
                outcome,
            });
        }
    }
}

/// One arrival as the resources read it.
pub(crate) struct Listed {
    pub(crate) arrival: u64,
    pub(crate) who: Newcomer,
}

impl Hub {
    fn desk(&self) -> std::sync::MutexGuard<'_, Desk> {
        self.arrivals.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `who` waits for the resources: their number and what their control stream hears. A
    /// profile already seated or waiting is refused, as a second join of a seated one is.
    pub(crate) fn arrive(&self, who: Newcomer) -> Result<(u64, mpsc::Receiver<Answer>), Error> {
        let mut desk = self.desk();
        if let Some(profile) = who.profile {
            let seated = self.world(|lobby| {
                lobby
                    .seats
                    .values()
                    .any(|seat| seat.profile == Some(profile))
            });
            if seated || desk.book.has_profile(profile) {
                return Err(Error::Ticket);
            }
        }
        let id = desk.book.arrive(who);
        let (send, answers) = mpsc::channel();
        desk.answers.insert(id, send);
        Ok((id, answers))
    }

    /// Everyone a restart would disturb: who plays, whose seat is kept for them to come back, who
    /// waits to be let in, and whose game is starting for this server.
    pub(crate) fn present(&self) -> usize {
        let coming = {
            let desk = self.desk();
            desk.book.len() + desk.starting.load(Ordering::Acquire)
        };
        let seated = self.world(|lobby| {
            self.expire_lobby(lobby);
            lobby.seats.len()
        });
        coming + seated
    }

    /// The count of the games that are starting for this server ([`crate::app::comings::Starting`]).
    pub(crate) fn games_starting(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.desk().starting)
    }

    /// Whether someone of this profile is waiting.
    pub(crate) fn arriving(&self, profile: u64) -> bool {
        self.desk().book.has_profile(profile)
    }

    /// Arrival `id`'s game went away while they waited (or their request never reached the
    /// resources): they stop waiting.
    pub(crate) fn arrival_left(&self, id: u64) {
        self.desk().end(id, Outcome::Left);
    }

    /// Who arrival `id` is, while they wait.
    pub(crate) fn arrival(&self, id: u64) -> Option<Newcomer> {
        self.desk().book.get(id).map(|arrival| arrival.who.clone())
    }

    /// Everyone waiting, the oldest first.
    pub(crate) fn arrivals_listed(&self) -> Vec<Listed> {
        self.desk()
            .book
            .all()
            .map(|(arrival, waiting)| Listed {
                arrival,
                who: waiting.who.clone(),
            })
            .collect()
    }

    /// How many are connecting now.
    pub(crate) fn connecting(&self) -> usize {
        self.desk().book.len()
    }

    /// Whether arrival `id` still waits.
    pub(crate) fn arrival_waiting(&self, id: u64) -> bool {
        self.desk().book.get(id).is_some()
    }

    /// The player arrival `id` became, once they joined.
    pub(crate) fn arrival_player(&self, id: u64) -> Option<PlayerId> {
        self.desk().became.get(&id).copied()
    }

    /// `Player.OnConnecting` is being fired for `id` (or for nobody any more).
    pub(crate) fn arrival_asking(&self, id: Option<u64>) {
        self.desk().asking = id;
    }

    /// The resources answered `Player.OnConnecting` for `id`: a refusal (`false`,
    /// `Event.Cancel()`) ends the wait; nobody holding lets them in now.
    pub(crate) fn arrival_asked(&self, id: u64, allowed: bool) {
        let mut desk = self.desk();
        let Some(arrival) = desk.book.get(id) else {
            return;
        };
        if !allowed {
            desk.tell(id, Answer::Refused(Error::Refused(String::new())));
            desk.book.mark_decided(id);
            desk.end(id, Outcome::Refused);
        } else if !arrival.is_held() {
            self.let_in(&mut desk, id);
        }
    }

    /// `resource` holds arrival `id`, showing `held`. Only while `Player.OnConnecting` is fired
    /// for them (`not-asking` otherwise).
    pub(crate) fn arrival_hold(
        &self,
        (id, resource): (u64, &str),
        held: Held,
    ) -> Result<(), &'static str> {
        let cap = self
            .convars
            .read()
            .map_or(0, |convars| arrivals::cap(&convars));
        let mut desk = self.desk();
        if desk.asking != Some(id) {
            return Err("not-asking");
        }
        let sent = desk
            .book
            .hold((id, resource), held, cap, Instant::now())
            .map_err(Refusal::word)?;
        desk.tell_held(id, sent);
        Ok(())
    }

    /// `resource`, which holds arrival `id`, shows them `held` now.
    pub(crate) fn arrival_show(
        &self,
        (id, resource): (u64, &str),
        held: Held,
    ) -> Result<(), &'static str> {
        let mut desk = self.desk();
        let sent = desk
            .book
            .show((id, resource), held, Instant::now())
            .map_err(Refusal::word)?;
        desk.tell_held(id, sent);
        Ok(())
    }

    /// `resource` lets arrival `id` go; the last to let go seats them (`full` when the server
    /// has no free seat: the hold stays).
    pub(crate) fn arrival_allow(&self, (id, resource): (u64, &str)) -> Result<(), &'static str> {
        let mut desk = self.desk();
        match desk
            .book
            .allow((id, resource), Instant::now())
            .map_err(Refusal::word)?
        {
            Allowed::Others(sent) => {
                desk.tell_held(id, sent);
                Ok(())
            }
            Allowed::Last => self
                .seat_waiting(&mut desk, id)
                .map_err(|error| match error {
                    Error::Full => "full",
                    _ => "gone",
                }),
        }
    }

    /// Arrival `id` is not let in; the launcher shows `text` (the general words when empty).
    /// False when they no longer wait.
    pub(crate) fn arrival_refuse(&self, id: u64, text: &str) -> bool {
        let mut desk = self.desk();
        if desk.book.get(id).is_none() {
            return false;
        }
        let text = romevi_session::text::shown(text, romevi_session::text::MAX_TEXT);
        desk.tell(id, Answer::Refused(Error::Refused(text)));
        desk.book.mark_decided(id);
        desk.end(id, Outcome::Refused);
        true
    }

    /// Resource `name` stopped: it lets go of everyone it held.
    pub(crate) fn arrivals_stopped(&self, name: &str) {
        let mut desk = self.desk();
        for (id, released) in desk.book.stopped(name, Instant::now()) {
            match released {
                Released::Others(sent) => desk.tell_held(id, sent),
                Released::Free => self.let_in(&mut desk, id),
            }
        }
    }

    /// Send what is due, and every minute name the held arrivals in the debug log.
    pub(crate) fn arrivals_maintain(&self, now: Instant) {
        let mut desk = self.desk();
        for (id, held) in desk.book.flush(now) {
            desk.tell(id, Answer::Held(held));
        }
        for line in desk.book.report(now).into_iter().flatten() {
            debug!("player", "connecting: {line}");
        }
    }

    /// The waits that ended without a seat since the last call, for
    /// `Player.OnConnectingEnded` (one that ended with a seat is heard with its player's join:
    /// [`Hub::take_joined_ending`]).
    pub(crate) fn take_arrival_endings(&self) -> Vec<Ending> {
        let mut desk = self.desk();
        let (joined, ended) = std::mem::take(&mut desk.ended)
            .into_iter()
            .partition(|ending| matches!(ending.outcome, Outcome::Joined(_)));
        desk.ended = joined;
        ended
    }

    /// The wait that ended with `player`'s seat, heard just before their join.
    pub(crate) fn take_joined_ending(&self, player: PlayerId) -> Option<Ending> {
        let mut desk = self.desk();
        let at = desk
            .ended
            .iter()
            .position(|ending| ending.outcome == Outcome::Joined(player))?;
        Some(desk.ended.remove(at))
    }

    /// Arrival `id` takes a seat now, or is refused with why not (a server with no free seat
    /// refuses as a full server does).
    fn let_in(&self, desk: &mut Desk, id: u64) {
        if let Err(error) = self.seat_waiting(desk, id) {
            desk.tell(id, Answer::Refused(error));
            desk.end(id, Outcome::Refused);
        }
    }

    /// Seat arrival `id`: their control stream is told, or, when it is gone, the seat is freed
    /// at once and they left.
    fn seat_waiting(&self, desk: &mut Desk, id: u64) -> Result<(), Error> {
        let who = desk.book.get(id).ok_or(Error::Key)?.who.clone();
        let (player, connection, token) = self.seat(&who)?;
        if let Some(account) = &who.account {
            self.money_seen(account);
        }
        if desk.tell(id, Answer::Seated(player, connection, token)) {
            desk.end(id, Outcome::Joined(player));
        } else {
            self.world(|lobby| lobby.remove(player));
            desk.end(id, Outcome::Left);
        }
        Ok(())
    }
}
