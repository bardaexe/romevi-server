// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where players sit (`romevi_session::sit`): the seat each player's game says they settled on,
//! checked against the state the server keeps of them, kept while they stay there, and told to
//! every game ([`Order::Sits`]) when it starts or ends, all of them to a game whose push stream
//! opens. Each game sits that player's stand-in on it.
//!
//! A sit is taken only from a player on foot and alive, within
//! [`romevi_session::sit::HELD_WITHIN`] of their own place, and at most [`STARTS_MAX`] new seats
//! in [`STARTS_WINDOW`]: a game that keeps changing its seat cannot have every other game start
//! and stop its stand-in's scenario over and over. Standing up is always taken. The server ends a
//! sit itself when the player's state leaves the seat (they walked off, were moved, got in a
//! vehicle or died) and when the player is gone.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::order::Sits as SitsOrder;
use romevi_session::sit::{Sit, SitProblem};
use romevi_session::{Order, PlayerId, Transform, action};

/// The most new seats one player's sits start within [`STARTS_WINDOW`].
pub(crate) const STARTS_MAX: u8 = 4;
/// The window [`STARTS_MAX`] counts in.
pub(crate) const STARTS_WINDOW: Duration = Duration::from_secs(10);
/// The most players' sits one order carries: each is under 100 bytes of text, so an order stays
/// well under a packet's limit.
pub(crate) const SITS_PER_ORDER: usize = 64;

/// Why a sit was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// It is no sit ([`Sit::check`]).
    Shape(SitProblem),
    /// The player has no place yet, is in a vehicle or is dead.
    NotOnFoot,
    /// The seat is further from the player's place than a sit holds.
    Far,
    /// More new seats than [`STARTS_MAX`] in [`STARTS_WINDOW`].
    TooOften,
}

/// Every player's sit, and each player's recent starts.
#[derive(Debug, Default)]
pub(crate) struct Sits {
    seated: BTreeMap<PlayerId, Sit>,
    /// When a player's window of starts began, and how many it holds.
    starts: BTreeMap<PlayerId, (Instant, u8)>,
}

fn order(players: Vec<(u64, Option<Sit>)>) -> Order {
    Order::Sits(SitsOrder { players })
}

/// Whether a player in `pose` can sit: on foot and alive.
fn on_foot(pose: &Transform) -> bool {
    let act = pose.action();
    pose.ride().is_none() && !act.has(action::IN_VEHICLE) && !act.has(action::DEAD)
}

impl Sits {
    /// Player `id`'s sit, if they sit: what the tests read.
    #[cfg(test)]
    pub(crate) fn get(&self, id: PlayerId) -> Option<Sit> {
        self.seated.get(&id).copied()
    }

    /// `id`'s game says they sit at `sit` (none: they stood up), their state being `pose`: what
    /// every game is told, none when nothing changed. A refused sit leaves the one before as it
    /// was.
    pub(crate) fn report(
        &mut self,
        id: PlayerId,
        sit: Option<Sit>,
        pose: Option<Transform>,
        now: Instant,
    ) -> Result<Option<Order>, Refusal> {
        let Some(sit) = sit else {
            return Ok(self.end(id));
        };
        sit.check().map_err(Refusal::Shape)?;
        let pose = pose.filter(on_foot).ok_or(Refusal::NotOnFoot)?;
        if !sit.holds_at(pose.position()) {
            return Err(Refusal::Far);
        }
        if self.seated.get(&id) == Some(&sit) {
            return Ok(None);
        }
        self.count_start(id, now)?;
        self.seated.insert(id, sit);
        Ok(Some(order(vec![(id.get(), Some(sit))])))
    }

    /// One more start of `id`'s at `now`, unless their window is full.
    fn count_start(&mut self, id: PlayerId, now: Instant) -> Result<(), Refusal> {
        let window = self.starts.entry(id).or_insert((now, 0));
        if now.saturating_duration_since(window.0) >= STARTS_WINDOW {
            *window = (now, 0);
        }
        if window.1 >= STARTS_MAX {
            return Err(Refusal::TooOften);
        }
        window.1 += 1;
        Ok(())
    }

    /// `id`'s sit ends: what every game is told, none when they sat nowhere.
    fn end(&mut self, id: PlayerId) -> Option<Order> {
        self.seated
            .remove(&id)
            .map(|_| order(vec![(id.get(), None)]))
    }

    /// `id`'s state is `pose` now (none: they have no place): a sit it no longer holds (off the
    /// seat, moved, in a vehicle, dead, out of the world) ends. What every game is told.
    pub(crate) fn follow(&mut self, id: PlayerId, pose: Option<Transform>) -> Option<Order> {
        let sit = self.seated.get(&id)?;
        let holds = pose.is_some_and(|pose| on_foot(&pose) && sit.holds_at(pose.position()));
        if holds { None } else { self.end(id) }
    }

    /// The players that are gone (`here` false), forgotten: what every game is told, none when
    /// none of them sat.
    pub(crate) fn forget_gone(&mut self, here: impl Fn(PlayerId) -> bool) -> Option<Order> {
        self.starts.retain(|id, _| here(*id));
        let gone: Vec<PlayerId> = self
            .seated
            .keys()
            .filter(|id| !here(**id))
            .copied()
            .collect();
        if gone.is_empty() {
            return None;
        }
        for id in &gone {
            self.seated.remove(id);
        }
        Some(order(gone.iter().map(|id| (id.get(), None)).collect()))
    }

    /// Every sit, for a game whose push stream opened: as few orders as fit.
    pub(crate) fn everyone(&self) -> Vec<Order> {
        let all: Vec<(u64, Option<Sit>)> = self
            .seated
            .iter()
            .map(|(id, sit)| (id.get(), Some(*sit)))
            .collect();
        all.chunks(SITS_PER_ORDER)
            .map(|chunk| order(chunk.to_vec()))
            .collect()
    }
}

#[cfg(test)]
mod tests;
