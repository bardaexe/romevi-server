// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which lane serves which connection. As many lanes work as the connections need, the lowest
//! first, and share them evenly; the others sleep. A lane gets well below what it could do: a
//! processor is shared with other programs, and a lane with little time to spare then keeps all
//! of its connections waiting. The next lane also opens when packets had to wait. When there is
//! less to do for some seconds, the highest lanes are emptied. Pure: what each lane did lately
//! comes in, what to move goes out.

use std::time::Duration;

/// How often the lanes' loads are looked at.
pub(super) const BALANCE_EVERY: Duration = Duration::from_secs(1);
/// The part of a core a lane is given to do: past it, on average, one more opens.
const LEVEL: f64 = 0.35;
/// Lanes are given up when the others stay below this part of [`LEVEL`], so that a load at the
/// edge does not open and empty a lane over and over.
const ROOM_KEPT: f64 = 0.8;
/// For so many looks in a row before they are.
const SPARE_LOOKS: u32 = 4;
/// A lane that a wait opens again within so many looks after one was given up was given up too
/// soon: the next stays twice as long, up to as many looks. So on a machine that is busy with
/// something else now and then, lanes do not come and go.
const MOST_SPARE_LOOKS: u32 = 60;
/// A packet that waited this long for its lane waited too long: the next lane opens.
const LONG_WAIT: Duration = Duration::from_millis(3);
/// Below this load it was not the work that kept a packet waiting.
const BUSY: f64 = 0.15;
/// Lanes whose loads differ by less are even.
const EVEN: f64 = 0.10;
/// Looks after a move before the loads tell of it: a load is that of the last whole second.
const SETTLING_LOOKS: u32 = 2;

/// What a lane serves and how busy it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LaneLoad {
    /// The connections it serves now.
    pub connections: usize,
    /// The part of the last second it worked, 1.0 being all of it.
    pub share: f64,
    /// The longest a packet waited for it since the loads were last evened out.
    pub longest_wait: Duration,
}

/// So many of a lane's connections go to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Move {
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) connections: usize,
}

/// How many lanes work, from look to look.
#[derive(Debug, Default)]
pub(super) struct Balance {
    /// The lanes at work, from the lowest; none before the first look.
    at_work: usize,
    /// How many looks in a row fewer lanes would have done.
    spare: u32,
    /// How many it takes before the lanes too many are given up.
    patience: u32,
    /// The looks since lanes were last given up; none if they never were.
    given_up: Option<u32>,
    /// The looks to let pass until the loads tell of the last move.
    settling: u32,
}

impl Balance {
    /// Looks at the `loads` of every lane there is: what to move.
    pub(super) fn look(&mut self, loads: &[LaneLoad]) -> Vec<Move> {
        self.given_up = self.given_up.map(|looks| looks.saturating_add(1));
        if self.settling > 0 {
            self.settling -= 1;
            return Vec::new();
        }
        self.decide(loads);
        let moves = evened(loads, self.at_work);
        if !moves.is_empty() {
            self.settling = SETTLING_LOOKS;
        }
        moves
    }

    /// The lane a new connection goes to: the least busy of those at work.
    pub(super) fn lane_for_new(&self, loads: &[LaneLoad]) -> usize {
        lightest(&loads[..self.at_work.clamp(1, loads.len().max(1)).min(loads.len())])
    }

    /// How many lanes work from now on.
    fn decide(&mut self, loads: &[LaneLoad]) {
        let most = loads.len().max(1);
        self.at_work = self.at_work.clamp(1, most);
        let total: f64 = loads.iter().map(|load| load.share).sum();
        // Packets waited: for a lane with work enough to share, or for any of them.
        let waited = |load: &LaneLoad| load.longest_wait >= LONG_WAIT;
        let overtaxed = |load: &LaneLoad| waited(load) && load.share >= BUSY;
        let too_few = loads.iter().any(overtaxed);
        let late = total >= BUSY && loads.iter().any(waited);
        let mut wanted = lanes_for(total, LEVEL);
        if too_few {
            wanted = wanted.max(self.at_work + 1);
        }
        let wanted = wanted.min(most);
        let fewer = lanes_for(total, LEVEL * ROOM_KEPT);
        if wanted > self.at_work {
            let again = self.given_up.is_some_and(|looks| looks < MOST_SPARE_LOOKS);
            self.patience = match too_few && again {
                true => (self.patience * 2).min(MOST_SPARE_LOOKS),
                false => SPARE_LOOKS,
            };
            (self.at_work, self.spare) = (wanted, 0);
        } else if late || fewer >= self.at_work {
            self.spare = 0;
        } else {
            self.spare += 1;
            if self.spare >= self.patience {
                (self.at_work, self.spare) = (fewer, 0);
                self.given_up = Some(0);
            }
        }
    }
}

/// The lanes `total` work needs when each does at most `level`; one at least.
fn lanes_for(total: f64, level: f64) -> usize {
    ((total / level).ceil() as usize).max(1)
}

/// The least busy of `loads`, the lowest of equals.
fn lightest(loads: &[LaneLoad]) -> usize {
    let key = |load: &LaneLoad| (load.share, load.connections as f64);
    let mut least = 0;
    for (index, load) in loads.iter().enumerate() {
        if key(load) < key(&loads[least]) {
            least = index;
        }
    }
    least
}

/// What to move so that the lowest `at_work` lanes serve everyone, about evenly.
fn evened(loads: &[LaneLoad], at_work: usize) -> Vec<Move> {
    let mut now = loads.to_vec();
    let mut moves = Vec::new();
    if now.is_empty() {
        return moves;
    }
    let even = now.iter().map(|load| load.share).sum::<f64>() / at_work as f64;
    // The lanes that sleep from now on give everything, each lane at work up to its part.
    for from in at_work..now.len() {
        while now[from].connections > 0 {
            let to = lightest(&now[..at_work]);
            let fits = count(even - now[to].share, &now[from]).max(1);
            give(&mut now, (from, to), fits, &mut moves);
        }
    }
    // Then the busiest gives the least busy half of what they differ.
    for _ in 0..now.len() {
        let working = &now[..at_work];
        let to = lightest(working);
        let by_share = |a: &usize, b: &usize| working[*a].share.total_cmp(&working[*b].share);
        let from = (0..at_work).max_by(by_share).unwrap_or(to);
        let differ = working[from].share - working[to].share;
        // One always stays: a single connection's work cannot be split.
        let spare = working[from].connections.saturating_sub(1);
        let connections = count(differ / 2.0, &working[from]).min(spare);
        if differ < EVEN || connections == 0 {
            break;
        }
        give(&mut now, (from, to), connections, &mut moves);
    }
    moves
}

/// How many of `lane`'s connections make up `share` of a core. Each counts the same: what one
/// costs is not known. All of them, when they cost nothing.
fn count(share: f64, lane: &LaneLoad) -> usize {
    let each = lane.share / lane.connections.max(1) as f64;
    if each > 0.0 {
        (share.max(0.0) / each) as usize
    } else {
        lane.connections
    }
}

/// Moves up to `connections` with their part of the work.
fn give(
    now: &mut [LaneLoad],
    (from, to): (usize, usize),
    connections: usize,
    moves: &mut Vec<Move>,
) {
    let connections = connections.min(now[from].connections);
    let work = now[from].share * connections as f64 / now[from].connections.max(1) as f64;
    now[from].share -= work;
    now[from].connections -= connections;
    now[to].share += work;
    now[to].connections += connections;
    moves.push(Move {
        from,
        to,
        connections,
    });
}

#[cfg(test)]
#[path = "balance_tests.rs"]
mod tests;
