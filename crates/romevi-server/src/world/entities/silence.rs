// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game is to simulate and says nothing of: another game takes it, or it waits.
//!
//! One rule for every entity that some game simulates ([`Entity::simulated`]), whatever its kind,
//! and for what is simulated with it as a whole ([`Registry::unit_of`]: a vehicle and the peds in
//! it):
//!
//! 1. **Silence.** A game says how each entity it simulates is at least every half second, moved or
//!    not (`romevi_session::control::Deltas`). No word of any of a unit for [`UNREPORTED`] (or for
//!    [`TAKING_UP`] after it was given, while its model loads) means that its game hangs, loads or
//!    leaves it out, though its player is still there.
//!    An overloaded server takes only some of a game's syncs, and the word may be in the others:
//!    it has to have taken as many as a game sends in [`ENOUGH`] without one, or none at all for as
//!    long.
//! 2. **Taken away.** The unit goes to the game near it that would have it, as always. The silent
//!    game is passed over ([`PASSED_OVER`], twice as long each time in a row), so nothing goes back
//!    and forth; its late reports carry an old generation and count for nothing. While another is
//!    near it is given nothing else either, but for one thing now and then ([`Quiet`]).
//! 3. **Waiting.** When no game can have it, nobody simulates it and it waits: the server keeps
//!    all of it (place, rotation, seats, health, damage, doors, task, look) and sets its speed
//!    and its driver's controls aside ([`Pause`]). A view that names no simulator tells the games
//!    to hold their copies where they are, in the air and on the water too.
//! 4. **Going on.** The next game that can has it whole, with the speed that was set aside.
//!
//! A server that stood still itself hears nobody: it listens anew before it judges
//! ([`Registry::held_up`]).
//!
//! A vehicle a player drives is never given to another: the driver's game is the only one that
//! knows the wheel. It stands still until that game is heard again.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::{EntityId, PackedBody, Take, take};

use super::*;

/// A game is silent about what it simulates when it says nothing of it for this long. A game's word
/// comes every half second at least: on a line that loses one datagram in twenty, five in a row
/// are lost once in three million; and a line that stands still a second is no silence.
pub(crate) const UNREPORTED: Duration = Duration::from_secs(3);
/// The same for the first word after it was given: the game may have to load its model.
pub(crate) const TAKING_UP: Duration = Duration::from_secs(8);
/// The syncs of its game that say nothing of an entity before the game is silent about it: as many as
/// it sends in this time, at whatever pace it sends. A word is in one of those of each half second, so
/// six are missed in a row once in five hundred times; a game that is heard well sends as many in
/// [`UNREPORTED`].
pub(crate) const ENOUGH: Duration = Duration::from_secs(3);
/// A silent game is not given the entity again for this long; twice as long each time in a row...
pub(crate) const PASSED_OVER: Duration = Duration::from_secs(4);
/// ...and at most this long.
const PASSED_OVER_MOST: Duration = Duration::from_secs(60);
/// A game passed over this long ago starts afresh.
const FORGOTTEN: Duration = Duration::from_secs(120);

/// A round of upkeep this long after the last one was held up, not the games: rounds come with the
/// games' syncs, 20 a second for each at least. Shorter than any silence a game is judged by.
const HELD_UP: Duration = Duration::from_secs(1);

/// The motion set aside while an entity waits: how fast it went and its driver's controls.
type Pause = PackedBody;

/// A game that was silent about an entity.
#[derive(Clone, Copy, Debug)]
struct Passed {
    by: PlayerId,
    until: Instant,
    /// How many times in a row.
    times: u32,
}

/// `player`'s game was silent at `now`: noted in `passed`, to be passed over twice as long as the
/// time before.
fn pass_over(passed: &mut Vec<Passed>, player: PlayerId, now: Instant) {
    let times = passed
        .iter()
        .find(|passed| passed.by == player)
        .map_or(0, |passed| passed.times);
    let wait = PASSED_OVER
        .saturating_mul(1 << times.min(4))
        .min(PASSED_OVER_MOST);
    passed.retain(|passed| passed.by != player);
    passed.push(Passed {
        by: player,
        until: now + wait,
        times: times + 1,
    });
}

/// The games that were silent about something and have said nothing of anything since. Such a
/// game simulates nothing any more, which would make it the first the streets are spread to; so
/// while another is near it is given nothing, but for one thing now and then to see whether it
/// speaks.
#[derive(Clone, Debug, Default)]
pub(super) struct Quiet(Vec<Passed>);

impl Quiet {
    /// Whether `player`'s game, simulating `load` things, may be given one more at `now` where
    /// another game could have it.
    pub(super) fn may_have(&self, player: PlayerId, load: usize, now: Instant) -> bool {
        self.0
            .iter()
            .find(|passed| passed.by == player)
            .is_none_or(|passed| now >= passed.until && load == 0)
    }

    /// Its game said something.
    pub(super) fn heard(&mut self, player: PlayerId) {
        self.0.retain(|passed| passed.by != player);
    }

    /// Its game was silent about something at `now`: once for all it was silent about then.
    fn silent(&mut self, player: PlayerId, now: Instant) {
        if self
            .0
            .iter()
            .all(|passed| passed.by != player || now >= passed.until)
        {
            pass_over(&mut self.0, player, now);
        }
    }

    /// Those whose player is gone are forgotten.
    fn keep(&mut self, players: &[Presence]) {
        self.0
            .retain(|passed| players.iter().any(|player| player.id == passed.by));
    }
}

/// How many syncs of a game were taken, of how many it sent until the last of those.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Tally {
    taken: u32,
    sent: u32,
}

impl Tally {
    /// Whether the syncs taken since `before`, which was `ago`, are as many as the game sends in
    /// [`ENOUGH`].
    fn enough_since(self, before: Self, ago: Duration) -> bool {
        let taken = self.taken.wrapping_sub(before.taken);
        let sent = self.sent.wrapping_sub(before.sent);
        ago.saturating_mul(taken) >= ENOUGH.saturating_mul(sent.max(1))
    }
}

/// The syncs taken of one game, the number of the newest, and when it was taken.
#[derive(Clone, Copy, Debug)]
pub(super) struct Taken {
    tally: Tally,
    newest: u32,
    last: Instant,
}

/// The syncs taken of each game.
#[derive(Clone, Debug, Default)]
pub(super) struct Syncs(BTreeMap<PlayerId, Taken>);

impl Syncs {
    fn of(&self, player: PlayerId) -> Option<Taken> {
        self.0.get(&player).copied()
    }

    /// How many were taken of `player`'s game.
    pub(super) fn tally(&self, player: Option<PlayerId>) -> Tally {
        player
            .and_then(|player| self.of(player))
            .map(|taken| taken.tally)
            .unwrap_or_default()
    }

    /// Those whose player is gone are forgotten.
    fn keep(&mut self, players: &[Presence]) {
        self.0
            .retain(|id, _| players.iter().any(|player| player.id == *id));
    }
}

/// When an entity's game was heard of it, and how many of its syncs were taken by then.
#[derive(Clone, Copy, Debug)]
struct Word {
    at: Instant,
    syncs: Tally,
}

/// How an entity's simulating game is heard, and what waits meanwhile.
#[derive(Clone, Debug, Default)]
pub(super) struct Watch {
    /// When its game last said how it is, or when it was given to it.
    heard: Option<Word>,
    /// Its game said something of it since it was given.
    reported: bool,
    passed: Vec<Passed>,
    paused: Option<Pause>,
}

impl Watch {
    /// Its simulator's game, of which `syncs` were taken, said how it is.
    pub(super) fn heard(&mut self, player: PlayerId, at: Instant, syncs: Tally) {
        (self.heard, self.reported) = (Some(Word { at, syncs }), true);
        self.passed.retain(|passed| passed.by != player);
    }

    /// Another game has it now, or none.
    pub(super) fn restart(&mut self) {
        (self.heard, self.reported) = (None, false);
    }

    /// A game has it, of which `syncs` were taken: it is listened for from `at`, if it was not yet.
    pub(super) fn begin(&mut self, at: Instant, syncs: Tally) {
        self.heard.get_or_insert(Word { at, syncs });
    }

    /// What was heard before counts for nothing: it is listened for from `now`.
    fn begin_anew(&mut self, now: Instant) {
        if let Some(heard) = &mut self.heard {
            heard.at = now;
        }
    }

    /// Whether its game, of which `taken` were taken, is silent about it.
    fn silent(&self, now: Instant, taken: Option<Taken>) -> bool {
        let limit = if self.reported { UNREPORTED } else { TAKING_UP };
        let longer = |since, than| now.saturating_duration_since(since) > than;
        self.heard.is_some_and(|heard| {
            longer(heard.at, limit)
                && taken.is_none_or(|taken| {
                    longer(taken.last, UNREPORTED)
                        || taken
                            .tally
                            .enough_since(heard.syncs, now.saturating_duration_since(heard.at))
                })
        })
    }

    /// Whether `player`'s game is passed over at `now`.
    pub(super) fn passes_over(&self, player: PlayerId, now: Instant) -> bool {
        self.passed
            .iter()
            .any(|passed| passed.by == player && now < passed.until)
    }
}

impl Entity {
    /// Whether it waits for a game: one would simulate it, and none does.
    pub(crate) fn waits(&self) -> bool {
        self.simulator.is_none() && self.simulated()
    }

    /// While it waits it has no speed: what it had is set aside.
    pub(super) fn wait(&mut self) {
        if self.waits() && self.body.moves() {
            self.watch.paused = Some(self.body);
            self.body = self.body.at_rest();
        }
    }

    /// A game has it again: it goes on as fast as it went.
    pub(super) fn go_on(&mut self) {
        if let Some(paused) = self.watch.paused.take() {
            self.body = self.body.moving_as(&paused);
        }
    }

    /// A resource's word on `parts` of it: a speed it sets is the one it goes on with.
    pub(super) fn decided(&mut self, parts: Take) {
        if parts.has(take::VELOCITY) {
            self.watch.paused = None;
        }
    }
}

impl Registry {
    /// The sync numbered `sequence` of `player`'s game was taken at `now`, before its reports are
    /// read. A number that is not newer is a new connection's, which counts from the start.
    pub(crate) fn synced(&mut self, player: PlayerId, sequence: u32, now: Instant) {
        let taken = self.syncs.0.entry(player).or_insert(Taken {
            tally: Tally::default(),
            newest: sequence.wrapping_sub(1),
            last: now,
        });
        let ahead = if newer(sequence, taken.newest) {
            sequence.wrapping_sub(taken.newest)
        } else {
            1
        };
        taken.tally.taken = taken.tally.taken.wrapping_add(1);
        taken.tally.sent = taken.tally.sent.wrapping_add(ahead);
        (taken.newest, taken.last) = (sequence, now);
    }

    /// Whether the server stood still until `now` (a suspended machine, a stalled disk). The first
    /// sync read after that brings a round before the others are read, and every other game would
    /// look silent.
    pub(crate) fn held_up(&self, now: Instant) -> bool {
        self.last_round
            .is_some_and(|last| now.saturating_duration_since(last) > HELD_UP)
    }

    /// Take what a game is silent about away from it, whole units at a time: the round of
    /// [`Registry::maintain`] that calls this then gives them to other games, or they wait. The
    /// hand-overs it made.
    pub(super) fn take_from_silent(
        &mut self,
        now: Instant,
        players: &[Presence],
    ) -> Vec<Happening> {
        self.quiet.keep(players);
        self.syncs.keep(players);
        let held_up = self.held_up(now);
        self.last_round = Some(now);
        let mut silent = Vec::new();
        for entity in self.entities.values_mut() {
            if held_up {
                entity.watch.begin_anew(now);
            }
            entity
                .watch
                .passed
                .retain(|passed| now.saturating_duration_since(passed.until) < FORGOTTEN);
            match entity.simulator {
                Some(player) => {
                    entity.watch.begin(now, self.syncs.tally(Some(player)));
                    if entity.watch.silent(now, self.syncs.of(player)) {
                        silent.push((entity.id, player));
                    }
                }
                None => entity.watch.restart(),
            }
        }
        let mut happenings = Vec::new();
        for (id, player) in silent {
            happenings.extend(self.silenced(id, player, now));
        }
        happenings
    }

    /// `player`'s game is silent about `id`. Not when it speaks of what goes with it: a ped in a
    /// car it reports is where the car is.
    fn silenced(&mut self, id: EntityId, player: PlayerId, now: Instant) -> Vec<Happening> {
        let unit = self.unit_of(id);
        let taken = self.syncs.of(player);
        let theirs = |entity: &&Entity| entity.simulator == Some(player);
        let members = || unit.iter().filter_map(|member| self.entities.get(member));
        if members()
            .filter(theirs)
            .any(|entity| !entity.watch.silent(now, taken))
        {
            return Vec::new();
        }
        let driven = members().any(|entity| entity.player_driver().is_some());
        let mut happenings = Vec::new();
        for member in unit {
            if driven {
                if let Some(entity) = self.entities.get_mut(&member) {
                    entity.body = entity.body.at_rest();
                }
                continue;
            }
            if let Some(entity) = self.entities.get_mut(&member) {
                pass_over(&mut entity.watch.passed, player, now);
            }
            happenings.extend(self.hand(member, None));
        }
        if !driven {
            self.quiet.silent(player, now);
        }
        happenings
    }
}
