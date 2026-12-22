// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A door of the map as the server has it: locked, and held open.
//!
//! **Open** ([`Held`]). A door with a time of its own is moved here, evenly and in every frame, from
//! where it is to where the server holds it: the same way in every game. Without one the game moves
//! it, with its own speed and sound. A game that comes to a door that was opened before finds it open.
//! A held door is looked at every [`LOOK_EVERY`]: where the game let it go (it shuts doors behind
//! people, and forgets those far away) it is put back.
//!
//! **Locked.** The game refuses to open a locked door (`+0x2C17F30`), so the lock counts only while
//! the door is held shut or not held; the story's own lock is taken off a door while it is held.
//!
//! Given back, a door that was held shuts as the game shuts it, and the story's lock comes back.

use std::time::{Duration, Instant};

use romevi_session::entity::{ObjectDetail, object_flag};
use romevi_session::held_door::{Held, Pace};

/// How often a door that rests is looked at, and one not found yet is looked for.
pub(super) const LOOK_EVERY: Duration = Duration::from_millis(500);
/// Two shares of a door's way that are the same.
const SAME: f32 = 0.02;
const PERCENT: f32 = 100.0;

/// What a door needs of the game. A door is the game's own number for it.
pub(super) trait Doors {
    /// The door, when it is in this game's world now.
    fn find(&mut self) -> Option<i64>;
    /// How far open it is, and how far it is on its way to be.
    fn open(&mut self, door: i64) -> Option<f32>;
    fn goal(&mut self, door: i64) -> Option<f32>;
    /// Open it so far, at once or as the game moves it.
    fn put(&mut self, door: i64, open: f32, at_once: bool);
    /// The server's lock.
    fn lock(&mut self, door: i64, locked: bool);
    /// Whether the game has it locked, and the story's lock on it.
    fn story_locked(&mut self, door: i64) -> bool;
    fn story_lock(&mut self, door: i64, locked: bool);
}

/// A door moved here: from where to where, since when and how long.
#[derive(Clone, Copy, Debug)]
struct Way {
    from: f32,
    to: f32,
    begun: Instant,
    lasts: Duration,
}

impl Way {
    fn at(&self, now: Instant) -> f32 {
        let gone = now.saturating_duration_since(self.begun).as_secs_f32();
        let share = (gone / self.lasts.as_secs_f32().max(f32::EPSILON)).min(1.0);
        self.from + (self.to - self.from) * share
    }

    fn done(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.begun) >= self.lasts
    }
}

/// One shared door, as this game has it.
#[derive(Default)]
pub(super) struct Door {
    /// The game's door, while it is there.
    door: Option<i64>,
    looked: Option<Instant>,
    /// What was applied: the server's lock, and how it is held.
    locked: Option<bool>,
    held: Option<Held>,
    way: Option<Way>,
    /// The story's lock was taken off it here.
    freed: bool,
}

fn share(percent: i8) -> f32 {
    f32::from(percent) / PERCENT
}

impl Door {
    /// The game's door, when the server's lock is on it: the pass that opens the story's doors
    /// leaves it locked (`crate::world::systems`).
    pub(super) fn locked_door(&self) -> Option<u64> {
        self.door
            .filter(|_| self.locked == Some(true))
            .map(|door| door as u64)
    }

    /// One frame. The lock when it was put on or taken off now.
    pub(super) fn step(
        &mut self,
        game: &mut impl Doors,
        detail: &ObjectDetail,
        now: Instant,
    ) -> Option<bool> {
        let look = self
            .looked
            .is_none_or(|at| now.saturating_duration_since(at) >= LOOK_EVERY);
        let was_there = self.door.is_some();
        // Nothing to do for a door that is as it should be and that nobody holds.
        let idle = self.held.is_none() && detail.held.is_none();
        if look && !(idle && was_there) {
            self.looked = Some(now);
            self.door = game.find();
        }
        let Some(door) = self.door else {
            // It is put where the server has it once it is here.
            self.way = None;
            return None;
        };
        let changed = detail.held != self.held;
        let locked = detail.flags & object_flag::LOCKED != 0 && !self.open_or_moving(detail.held);
        let switched = (self.locked != Some(locked)).then_some(locked);
        if let Some(locked) = switched {
            self.locked = Some(locked);
            game.lock(door, locked);
        }
        if let Some(held) = detail.held {
            if game.story_locked(door) && !locked {
                self.freed = true;
                game.story_lock(door, false);
            }
            if changed {
                self.begin(game, door, held, was_there, now);
            } else if look && self.way.is_none() {
                let goal = game.goal(door).unwrap_or_default();
                if (goal - share(held.open)).abs() > SAME {
                    game.put(door, share(held.open), !was_there);
                }
            }
        } else if changed {
            self.let_go(game, door);
        }
        self.held = detail.held;
        if let Some(way) = self.way {
            game.put(door, way.at(now), true);
            if way.done(now) {
                self.way = None;
            }
        }
        switched
    }

    /// Whether the door is held open, or still moves: the lock has to wait.
    fn open_or_moving(&self, held: Option<Held>) -> bool {
        self.way.is_some() || held.is_some_and(|held| held.open != 0 || held.pace != Pace::Rest)
    }

    /// The server holds the door another way, or says again where it is on its way.
    fn begin(&mut self, game: &mut impl Doors, door: i64, held: Held, here: bool, now: Instant) {
        let same = self.held.is_some_and(|before| before.open == held.open);
        // A door this game had not found before is where the server has it by now.
        let known = here && self.looked.is_some();
        match held.pace {
            Pace::Timed { from, left } => {
                let own = known.then(|| game.open(door)).flatten();
                self.way = Some(Way {
                    from: own.unwrap_or(share(from)),
                    to: share(held.open),
                    begun: now,
                    lasts: Duration::from_millis(u64::from(left)),
                });
            }
            Pace::Own => {
                self.way = None;
                game.put(door, share(held.open), !known);
            }
            // It arrives here a moment after the server says it is there.
            Pace::Rest if same && known => {}
            Pace::Rest => {
                self.way = None;
                game.put(door, share(held.open), true);
            }
        }
    }

    /// Nobody holds it any more: the game shuts it, and the story's lock is back.
    fn let_go(&mut self, game: &mut impl Doors, door: i64) {
        self.way = None;
        game.put(door, 0.0, false);
        if std::mem::take(&mut self.freed) {
            game.story_lock(door, true);
        }
    }

    /// The door leaves this game's view, or the session ends: the game's own again.
    pub(super) fn give_back(mut self, game: &mut impl Doors) {
        let Some(door) = self.door else { return };
        if self.held.is_some() {
            self.let_go(game, door);
        }
        if self.locked == Some(true) {
            game.lock(door, false);
        }
    }
}
