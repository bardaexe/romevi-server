// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What this game already has: the launches of the local player's it follows, the places of recent
//! explosions and fires, and the copies of others' projectiles.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

use super::tick::COPY_LIFE;

/// Launches of the local player's followed at once; the oldest goes first.
pub(super) const LAUNCHES: usize = 32;

/// A launch whose velocity is not measured after this many frames is reported from the camera.
pub(super) const MEASURE_FRAMES: u64 = 10;

/// The speed assumed for a launch reported from the camera, in metres a second.
pub(super) const ASSUMED_SPEED: f32 = 30.0;

/// A launch is forgotten this long after it left.
const LAUNCH_LIFE: Duration = Duration::from_secs(30);

/// An explosion or fire within this of one this game already has (ordered, claimed or a
/// stand-in's), and this soon after it, is its consequence: not claimed.
pub(super) const SPREAD_REACH: f32 = 10.0;

const SPREAD_TIME: Duration = Duration::from_secs(20);

/// An explosion this near one this game already has, this soon, is the same one's chain.
const CHAIN_REACH: f32 = 5.0;

/// A fire ordered this near a known one is the same, in metres.
const SAME_FIRE: f32 = 0.1;

pub(super) const CHAIN_TIME: Duration = Duration::from_secs(2);

/// Places kept for [`SPREAD_REACH`].
const KNOWN: usize = 128;

pub(super) static LOCAL: Mutex<Local> = Mutex::new(Local::new());

/// The local player burns, as last told.
pub(super) static BURNING: AtomicBool = AtomicBool::new(false);

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

pub(super) fn length(v: [f32; 3]) -> f32 {
    distance(v, [0.0; 3])
}

/// A launch of the local player's, followed until it is reported and then until it detonates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Followed {
    pub(super) id: u32,
    pub(super) entity: u64,
    pub(super) component: u64,
    pub(super) weapon: u32,
    pub(super) seen_frame: u64,
    /// The first place read, its frame and when.
    pub(super) first: Option<([f32; 3], u64, Instant)>,
    pub(super) reported: bool,
    pub(super) left: Instant,
}

/// A copy of another player's projectile, flying here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Flying {
    pub(super) id: u64,
    pub(super) owner: PlayerId,
    pub(super) at: [f32; 3],
    pub(super) velocity: [f32; 3],
    pub(super) left: Instant,
}

impl Flying {
    fn now_at(&self, now: Instant) -> [f32; 3] {
        let flown = now.saturating_duration_since(self.left).as_secs_f32();
        std::array::from_fn(|i| self.at[i] + self.velocity[i] * flown)
    }
}

/// What this game keeps between frames.
#[derive(Debug)]
pub(crate) struct Local {
    pub(super) next_launch: u32,
    pub(super) launches: Vec<Followed>,
    /// Places of explosions and fires this game has, with when.
    known: VecDeque<([f32; 3], Instant, bool)>,
    pub(super) copies: Vec<Flying>,
}

impl Local {
    pub(super) const fn new() -> Self {
        Self {
            next_launch: 0,
            launches: Vec::new(),
            known: VecDeque::new(),
            copies: Vec::new(),
        }
    }

    /// The places of the fires this game has, the newest last.
    pub(super) fn fires(&self) -> impl Iterator<Item = [f32; 3]> + '_ {
        self.known
            .iter()
            .filter(|(_, _, explosion)| !explosion)
            .map(|(at, _, _)| *at)
    }

    /// Whether this game keeps a fire, an explosion, a launch or a copy of a projectile.
    pub(super) fn holds(&self) -> bool {
        !self.known.is_empty() || !self.launches.is_empty() || !self.copies.is_empty()
    }

    pub(super) fn remember(&mut self, at: [f32; 3], explosion: bool, now: Instant) {
        // A lasting fire is ordered again and again: one entry, not one for each order.
        if !explosion {
            self.known
                .retain(|(place, _, was)| *was || distance(*place, at) > SAME_FIRE);
        }
        if self.known.len() == KNOWN {
            self.known.pop_front();
        }
        self.known.push_back((at, now, explosion));
    }

    /// Whether `at` is the consequence of something this game has: a fire spreading, or an
    /// explosion's chain (`explosion`: only explosions near and recent count), or a copy's.
    pub(super) fn consequence(&self, at: [f32; 3], explosion: bool, now: Instant) -> bool {
        let (reach, time) = if explosion {
            (CHAIN_REACH, CHAIN_TIME)
        } else {
            (SPREAD_REACH, SPREAD_TIME)
        };
        self.known.iter().any(|(place, when, _)| {
            now.saturating_duration_since(*when) <= time && distance(*place, at) <= reach
        }) || self
            .copies
            .iter()
            .any(|copy| distance(copy.now_at(now), at) <= SPREAD_REACH)
    }

    /// Forget the fires and explosions within `radius` of `at`: the server put them out.
    pub(super) fn forget(&mut self, at: [f32; 3], radius: f32) {
        self.known
            .retain(|(place, _, _)| distance(*place, at) > radius);
    }

    pub(super) fn expire(&mut self, now: Instant) {
        self.launches
            .retain(|l| now.saturating_duration_since(l.left) < LAUNCH_LIFE);
        self.copies
            .retain(|c| now.saturating_duration_since(c.left) < COPY_LIFE);
        while self
            .known
            .front()
            .is_some_and(|(_, when, _)| now.saturating_duration_since(*when) > SPREAD_TIME)
        {
            self.known.pop_front();
        }
    }
}
