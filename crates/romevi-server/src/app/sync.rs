// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The games' syncs, answered with their views. The world takes a sync (`crate::world::sync`);
//! this is what cannot be pure: the sync read with the player's viewer, the view made under the
//! viewer's own lock after the world's is let go (so views are made side by side), and the
//! load's account.
//!
//! A lane answers the syncs waiting for it together, and takes the world's lock once for all of
//! them: each one's datagram number, launcher lease and state are taken, then what the views
//! are made of is read, so a view has every pose taken before it and none newer than its time.
//! What was decided is carried out in the order it was decided under the lock, whichever lane
//! did ([`crate::app::turnstile`]).
use crate::app::{Hub, Lobby, Requester};
use crate::net::traffic::Lane;
use crate::world::decisions::Decisions;
use crate::world::sync::{Applied, ViewParts};
use crate::world::{Moment, views::Viewer};
use romevi_session::{Error, PlayerId, state::Sync};
use std::{
    sync::{Arc, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

/// A sync that came as a datagram: its number and when it came, taken by the seat's
/// `crate::net::datagrams::Peer` in the sync's own lock.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Arrival {
    pub(crate) sequence: u32,
    pub(crate) at: Instant,
}

/// A sync that waits for its answer: whose it is, its bytes, and the datagram it came as (none:
/// a test's).
pub(crate) struct Waiting<'a> {
    pub(crate) member: Requester,
    pub(crate) bytes: &'a [u8],
    pub(crate) arrival: Option<Arrival>,
}

/// A sync's answer: the view, and the other players it shows with how far each is from the
/// viewer, in metres (what the body poses passed with it are ranked by).
pub(crate) struct Answered {
    pub(crate) view: Vec<u8>,
    pub(crate) nearby: Vec<(PlayerId, f32)>,
}

/// What came of a sync: its answer, or that it was taken and a newer one of the same player,
/// which waited beside it, has the view for both.
pub(crate) enum Outcome {
    Answered(Answered),
    Superseded,
    /// The next one is answered: nothing near its player moves enough to be shown twice as often.
    /// The players it shows still, as [`Answered::nearby`].
    Waits(Vec<(PlayerId, f32)>),
}

/// What a sync leaves when the world's lock is let go.
struct Taken {
    id: PlayerId,
    /// The sync as the viewer read it.
    sync: Sync,
    /// The player's viewer, which makes the view under its own lock.
    viewer: Arc<Mutex<Viewer>>,
    /// Whether the player sees the world.
    seeing: bool,
    /// What its view is made of; none when a newer sync of the same player has the view.
    view: Option<ViewParts>,
    /// When it came.
    came: Instant,
    /// The sample as the anti-cheat is told it, when one listens.
    sample: Option<crate::guard::samples::Sample>,
}

/// The server's clock, in milliseconds since `started` (wrapping at 2^32): what views carry, and
/// what `Timer.ServerNow` gives resources.
pub(crate) fn clock_since(started: Instant) -> u32 {
    started.elapsed().as_millis() as u32
}

impl Hub {
    /// The server's clock, in milliseconds since it started (wrapping): what views carry.
    pub(crate) fn clock(&self) -> u32 {
        clock_since(self.started)
    }

    /// A game's sync (its player's state, as bytes), not over a datagram: for the tests.
    #[cfg(test)]
    pub(crate) fn sync(&self, member: &Requester, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        let waiting = Waiting {
            member: *member,
            bytes,
            arrival: None,
        };
        match self.answer_syncs(&[waiting]).remove(0)? {
            Outcome::Answered(answered) => Ok(answered.view),
            Outcome::Superseded | Outcome::Waits(_) => {
                unreachable!("one alone, not sooner than the pace")
            }
        }
    }

    /// Games' syncs, in the order they came: each is checked and kept, and of each player's the
    /// newest is answered with the view of the players near them. What came of each, in the
    /// same order.
    pub(crate) fn answer_syncs(&self, waiting: &[Waiting<'_>]) -> Vec<Result<Outcome, Error>> {
        let started = Instant::now();
        let (taken, decided, ticket) = self.world(|lobby| {
            let held = Instant::now();
            let (taken, decided) = self.take_together(lobby, waiting);
            let ticket = (!decided.is_empty()).then(|| self.turnstile.ticket());
            self.load.held(held);
            (taken, decided, ticket)
        });
        if let Some(ticket) = ticket {
            ticket.wait();
            for decisions in decided {
                self.dispatch(decisions);
            }
        }
        let viewed: Vec<Result<(Taken, Outcome), Error>> = taken
            .into_iter()
            .map(|one| {
                let mut taken = one?;
                let outcome = self.view_of(&mut taken);
                Ok((taken, outcome))
            })
            .collect();
        self.observe_syncs(&viewed);
        let outcomes: Vec<Result<Outcome, Error>> = viewed
            .into_iter()
            .map(|one| one.map(|(_, outcome)| outcome))
            .collect();
        self.count_syncs(started, waiting, &outcomes);
        outcomes
    }

    /// The syncs' part under the world's lock: each taken, then the street events looked after,
    /// then what each player's view is made of read, then what those who died or stand in a fire
    /// bring about. And everything that was decided, in the order it was.
    fn take_together(
        &self,
        lobby: &mut Lobby,
        waiting: &[Waiting<'_>],
    ) -> (Vec<Result<Taken, Error>>, Vec<Decisions>) {
        // Read under the lock: nothing the views show is newer than their time.
        let moment = self.moment();
        let many = self.many.load(Ordering::Relaxed);
        self.many.store(
            crate::world::pace::many(lobby.seats.len(), many),
            Ordering::Relaxed,
        );
        let (mut decided, mut deaths) = (Vec::new(), Vec::new());
        let mut taken = Vec::with_capacity(waiting.len());
        for one in waiting {
            taken.push(self.take_locked(lobby, one, moment).map(|(one, applied)| {
                decided.push(applied.decisions);
                deaths.extend(applied.death.map(|death| (one.id, death)));
                one
            }));
        }
        // The street events' round, when one is due: once for the whole turn, as the settings it
        // reads are the same for all of them.
        if taken.iter().any(Result::is_ok) {
            decided.push(lobby.event_round(|| self.event_settings(), moment));
        }
        let mut viewed: Vec<PlayerId> = Vec::with_capacity(taken.len());
        for one in taken.iter_mut().rev().flatten() {
            if !viewed.contains(&one.id) {
                viewed.push(one.id);
                one.view = Some(lobby.view_parts(one.id, one.seeing, moment));
            }
        }
        for (id, death) in deaths {
            decided.push(lobby.reported_death(id, death));
        }
        if !lobby.blasts.quiet() {
            for id in viewed {
                decided.push(lobby.exposure(id, moment));
            }
        }
        decided.retain(|decisions| !decisions.is_empty());
        (taken, decided)
    }

    /// One sync taken under the world's lock: the datagram's number (when it came as one) and
    /// the launcher lease looked at, the lobby expired, the sync read with the player's viewer
    /// and taken by the world; and what the world made of it.
    fn take_locked(
        &self,
        lobby: &mut Lobby,
        waiting: &Waiting<'_>,
        moment: Moment,
    ) -> Result<(Taken, Applied), Error> {
        let (member, id) = (&waiting.member, waiting.member.id);
        match waiting.arrival {
            Some(arrival) => {
                let seat = lobby
                    .seats
                    .get_mut(&id)
                    .filter(|seat| seat.held_by(member))
                    .ok_or(Error::Key)?;
                if self.requires_launcher() && !self.lease_live(seat) {
                    return Err(Error::Launcher);
                }
                let spacing = Duration::from_millis(u64::from(self.sync_spacing()));
                seat.link
                    .datagram
                    .take((arrival.sequence, arrival.at), spacing)?;
            }
            None if self.requires_launcher()
                && !lobby
                    .seats
                    .get(&id)
                    .is_some_and(|seat| self.lease_live(seat)) =>
            {
                return Err(Error::Launcher);
            }
            None => {}
        }
        self.expire_for_sync(lobby, moment.now);
        let seat = lobby
            .seats
            .get_mut(&id)
            .filter(|seat| seat.held_by(member))
            .ok_or(Error::Key)?;
        let sync = seat
            .link
            .viewer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .read(waiting.bytes)?;
        let viewer = Arc::clone(&seat.link.viewer);
        // How fast someone went is judged by when their syncs came, not by when a lane got to
        // them.
        let came = waiting.arrival.map_or(moment.now, |arrival| arrival.at);
        let applied = lobby.apply_sync(id, (&sync, came), moment, self.sync_rules(), || {
            self.lifetimes()
        })?;
        let taken = Taken {
            id,
            sample: self.sample_of(lobby, id, &sync, came),
            sync,
            viewer,
            seeing: applied.seeing,
            view: None,
            came,
        };
        Ok((taken, applied))
    }

    /// The view of a sync that was taken, when it is the one that gets it: made under the
    /// viewer's own lock, and the looks of what came into it told.
    fn view_of(&self, taken: &mut Taken) -> Outcome {
        let Some(mut parts) = taken.view.take() else {
            return Outcome::Superseded;
        };
        let sight = self.sight_settings();
        let (view, nearby, listed) = {
            let mut viewer = taken.viewer.lock().unwrap_or_else(|e| e.into_inner());
            if !parts.due(&mut viewer, taken.came) {
                return Outcome::Waits(crate::world::body_poses::distances(
                    parts.at,
                    &parts.others,
                    viewer.shown(),
                ));
            }
            let view = parts.view(&mut viewer, &sight, taken.sync.ack);
            self.count_view(&viewer, &view, &parts.held);
            // Body poses go only with the players this view shows: one it leaves out is not
            // passed on, whatever its distance.
            let nearby =
                crate::world::body_poses::distances(parts.at, &parts.others, viewer.shown());
            (view, nearby, viewer.listed())
        };
        // The looks of what came into the view, after the viewer's lock is let go.
        self.scope_view(taken.id, listed);
        self.tell_spared(taken.id, parts.spared);
        Outcome::Answered(Answered { view, nearby })
    }

    /// Each sync's sample told to the anti-cheat, with the players its player was shown.
    fn observe_syncs(&self, viewed: &[Result<(Taken, Outcome), Error>]) {
        if !self.guard.feed.is_open() {
            return;
        }
        let shown = |player: PlayerId| {
            viewed
                .iter()
                .flatten()
                .find_map(|(taken, outcome)| match outcome {
                    Outcome::Answered(answer) if taken.id == player => Some(&answer.nearby[..]),
                    Outcome::Waits(nearby) if taken.id == player => Some(&nearby[..]),
                    _ => None,
                })
        };
        for (taken, _) in viewed.iter().flatten() {
            let (sample, nearby) = (taken.sample, shown(taken.id).unwrap_or_default());
            self.observe_sample(taken.id, sample, &taken.sync.reports, nearby);
        }
    }

    /// What the syncs of one turn cost, and what they carried.
    fn count_syncs(
        &self,
        started: Instant,
        waiting: &[Waiting<'_>],
        outcomes: &[Result<Outcome, Error>],
    ) {
        let received = waiting.iter().map(|one| one.bytes.len()).sum();
        let (mut answered, mut superseded, mut sent) = (0, 0, 0);
        for outcome in outcomes.iter().flatten() {
            match outcome {
                Outcome::Answered(answer) => {
                    answered += 1;
                    sent += answer.view.len();
                }
                Outcome::Superseded => superseded += 1,
                Outcome::Waits(_) => {}
            }
        }
        self.load.count(started, (received, sent), waiting.len());
        self.load.views(answered, superseded);
    }

    /// The bytes of a view `viewer` made, by lane, and the still players it showed as before.
    fn count_view(&self, viewer: &Viewer, view: &[u8], held: &[PlayerId]) {
        let players = viewer.players_bytes().min(view.len());
        self.traffic.sent(Lane::Players, players);
        self.traffic.sent(Lane::Entities, view.len() - players);
        let shown = viewer.shown();
        self.traffic
            .held(held.iter().filter(|id| shown.contains(id)).count());
    }
}
