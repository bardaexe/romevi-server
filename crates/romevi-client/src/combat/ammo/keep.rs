// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's rounds kept in step with the server's: pure, with the game behind [`Quiver`].
//!
//! - **The server's word** changes the rounds by so many, never to a total: the shots on their way
//!   are in this game's count already. Only a session starts from totals (`fresh`), with the
//!   game's own ammunition gone first. After a spawn the rounds the player had are put back.
//! - **Shots** are known from the hooks ([`Keeper::pulled`], [`Keeper::launched`]), and the server
//!   is told of each; they are taken off here, so what is left over in the game's count is what
//!   its own world did: more is told as gained, less as a new total.
//! - **While the player fires** the game's count and the shots do not change in one moment, so a
//!   difference of the shots just fired says nothing: less is told once they stopped for
//!   [`CALM`], and more only beyond them. The game's count may also have a shot before this side
//!   hears of it, so less is told only when it is read twice.
//! - **What a weapon takes** is said once for each weapon in hand, before its shots are told.
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use romevi_session::order::Ammo;
use romevi_session::packet::ToServer;

/// How often the game's rounds are read.
pub(super) const POLL_EVERY: Duration = Duration::from_millis(250);
/// How long after a shot the game's count has it, at the latest.
pub(super) const CALM: Duration = Duration::from_millis(500);
/// A launch this soon after a shot with the same weapon, or before it, is that shot: as the
/// server has it.
const SAME_SHOT: Duration = Duration::from_millis(250);

/// A lower count is told a second time this long after the first: a server that just changed the
/// rounds takes no word on them for 5 seconds, as its order may still be on its way. The game holds
/// only so many of a type (100 for a pistol), so an order for more ends lower at once.
pub(super) const TOLD_AGAIN: Duration = Duration::from_secs(7);

/// The game's ammunition.
pub(super) trait Quiver {
    /// The weapon in the player's hand.
    fn in_hand(&mut self) -> Option<u32>;
    /// The ammunition type `weapon` takes; 0 for none, no answer when it cannot be read.
    fn type_of(&mut self, weapon: u32) -> Option<u32>;
    /// The rounds of type `ammo` the player has, the clip's with the reserve's.
    fn rounds(&mut self, ammo: u32) -> Option<u32>;
    fn set(&mut self, ammo: u32, rounds: u32);
    /// Whatever keeps rounds from being spent is switched off.
    fn no_endless(&mut self);
}

/// The rounds of one type.
#[derive(Debug, Default)]
struct Kind {
    /// What the player has, as the server has it once it heard of every shot.
    total: u32,
    /// When the latest shots were, that the game's count may not have yet.
    recent: VecDeque<Instant>,
    /// The game had fewer when they were last read: a shot this side has not heard of yet, or a
    /// loss, which the next reading tells.
    fewer: bool,
    /// When a lower count is told a second time.
    again: Option<Instant>,
}

#[derive(Debug, Default)]
pub(super) struct Keeper {
    /// The server's orders not put in the game yet.
    pending: VecDeque<Ammo>,
    /// The session started from the server's totals.
    open: bool,
    /// The player was in the world, landed and alive, at the last frame.
    watched: bool,
    kinds: BTreeMap<u32, Kind>,
    /// What each weapon takes, once it was said.
    types: BTreeMap<u32, u32>,
    /// Shots with weapons whose type is not known yet.
    early: Vec<(u32, Instant)>,
    pull: u8,
    /// The last shot or launch of each weapon: when, and whether it was a launch.
    last: BTreeMap<u32, (Instant, bool)>,
    next_poll: Option<Instant>,
}

impl Keeper {
    /// An order of the server's.
    pub(super) fn told(&mut self, ammo: Ammo) {
        if ammo.fresh {
            self.pending.clear();
        }
        self.pending.push_back(ammo);
    }

    /// One pull of the trigger with `weapon`: its number.
    pub(super) fn pulled(&mut self, weapon: u32, now: Instant) -> u8 {
        self.pull = self.pull.checked_add(1).unwrap_or(1);
        self.spent(weapon, false, now);
        self.pull
    }

    pub(super) fn last_pull(&self) -> u8 {
        self.pull
    }

    /// A projectile of `weapon` left.
    pub(super) fn launched(&mut self, weapon: u32, now: Instant) {
        self.spent(weapon, true, now);
    }

    /// A round of `weapon`'s is spent, unless the shot and the launch are one.
    fn spent(&mut self, weapon: u32, launch: bool, now: Instant) {
        let same = self.last.get(&weapon).is_some_and(|(at, before)| {
            *before != launch && now.saturating_duration_since(*at) < SAME_SHOT
        });
        if same {
            return;
        }
        self.last.insert(weapon, (now, launch));
        match self.types.get(&weapon).copied() {
            Some(ammo) => self.take(ammo, now),
            None => self.early.push((weapon, now)),
        }
    }

    fn take(&mut self, ammo: u32, at: Instant) {
        if ammo != 0 {
            let kind = self.kinds.entry(ammo).or_default();
            kind.total = kind.total.saturating_sub(1);
            kind.recent.push_back(at);
        }
    }

    /// One frame: the server's orders put in the game, and what the game's own world did, to
    /// tell. `watching`: the player is in the world, landed and alive.
    pub(super) fn frame(
        &mut self,
        quiver: &mut impl Quiver,
        watching: bool,
        now: Instant,
    ) -> Vec<ToServer> {
        let mut said = Vec::new();
        if !watching {
            self.watched = false;
            return said;
        }
        let due = self.next_poll.is_none_or(|next| now >= next);
        if due || !self.early.is_empty() {
            if let Some(weapon) = quiver.in_hand() {
                self.learn(quiver, weapon, &mut said);
            }
            for (weapon, at) in std::mem::take(&mut self.early) {
                self.learn(quiver, weapon, &mut said);
                let ammo = self.types.get(&weapon).copied().unwrap_or(0);
                self.take(ammo, at);
            }
        }
        if !self.watched {
            self.watched = true;
            // A new character: the rounds the player had, not what it came with.
            if self.open {
                self.put_all(quiver);
            }
        }
        while let Some(order) = self.pending.pop_front() {
            self.carry_out(quiver, &order, &mut said);
        }
        if due && self.open {
            self.next_poll = Some(now + POLL_EVERY);
            quiver.no_endless();
            self.compare(quiver, now, &mut said);
        }
        said
    }

    /// What `weapon` takes, said the first time. One that cannot be read takes none.
    fn learn(&mut self, quiver: &mut impl Quiver, weapon: u32, said: &mut Vec<ToServer>) {
        if weapon == 0 || self.types.contains_key(&weapon) {
            return;
        }
        let ammo = quiver.type_of(weapon).unwrap_or(0);
        self.types.insert(weapon, ammo);
        if ammo != 0 {
            self.kinds.entry(ammo).or_default();
        }
        said.push(ToServer::AmmoType { weapon, ammo });
    }

    /// The player's rounds into the game.
    fn put_all(&mut self, quiver: &mut impl Quiver) {
        for (ammo, kind) in &mut self.kinds {
            kind.recent.clear();
            quiver.set(*ammo, kind.total);
        }
    }

    /// One order of the server's.
    fn carry_out(&mut self, quiver: &mut impl Quiver, order: &Ammo, said: &mut Vec<ToServer>) {
        if order.fresh {
            self.open = true;
            // What the game has of a type not known yet shows as a gain once a weapon takes it.
            for (ammo, kind) in &mut self.kinds {
                kind.total = 0;
                quiver.set(*ammo, 0);
            }
        }
        let mut changes: BTreeMap<u32, i64> = BTreeMap::new();
        for (weapon, by) in &order.weapons {
            self.learn(quiver, *weapon, said);
            let ammo = self.types.get(weapon).copied().unwrap_or(0);
            *changes.entry(ammo).or_default() += i64::from(*by);
        }
        for (ammo, by) in &order.types {
            *changes.entry(*ammo).or_default() += i64::from(*by);
        }
        changes.remove(&0);
        for (ammo, by) in changes {
            let kind = self.kinds.entry(ammo).or_default();
            let changed = |rounds: u32| u32::try_from((i64::from(rounds) + by).max(0));
            // What the game holds changes by as much, whatever else is under way in it.
            let held = if order.fresh {
                0
            } else {
                quiver.rounds(ammo).unwrap_or(kind.total)
            };
            kind.total = changed(kind.total).unwrap_or(u32::MAX);
            quiver.set(ammo, changed(held).unwrap_or(u32::MAX));
        }
    }

    /// The game's rounds against the player's: what its own world gave or took.
    fn compare(&mut self, quiver: &mut impl Quiver, now: Instant, said: &mut Vec<ToServer>) {
        let kinds: BTreeSet<u32> = self.kinds.keys().copied().collect();
        for ammo in kinds {
            let (Some(held), Some(kind)) = (quiver.rounds(ammo), self.kinds.get_mut(&ammo)) else {
                continue;
            };
            while kind
                .recent
                .front()
                .is_some_and(|at| now.saturating_duration_since(*at) >= CALM)
            {
                kind.recent.pop_front();
            }
            let unsure = u32::try_from(kind.recent.len()).unwrap_or(u32::MAX);
            let most = kind.total.saturating_add(unsure);
            let fewer = held < kind.total && kind.recent.is_empty();
            let stood = std::mem::replace(&mut kind.fewer, fewer);
            if held > most {
                let rounds = held - most;
                kind.total += rounds;
                said.push(ToServer::AmmoGained { ammo, rounds });
            } else if fewer && stood {
                kind.fewer = false;
                kind.total = held;
                kind.again = Some(now + TOLD_AGAIN);
                said.push(ToServer::AmmoReport { ammo, rounds: held });
            } else if held == kind.total
                && kind.recent.is_empty()
                && kind.again.is_some_and(|at| now >= at)
            {
                kind.again = None;
                said.push(ToServer::AmmoReport { ammo, rounds: held });
            }
        }
    }
}
