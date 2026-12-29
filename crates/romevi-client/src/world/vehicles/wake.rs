// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A copy whose physics sleeps while its driver sets off. A car at rest some way from the camera
//! stops simulating: the velocity it is given is read back as nothing, or as given while it stays
//! where it is, and it sets off only once it is so far behind that it is put in place, late and
//! hopping. A copy dead still while its driver moves off along its nose, and is not slowing, is
//! woken with a speed along its nose; so is one that goes much less of the way its driver goes,
//! less and less often while it stays caught; and one put in place while its driver drives, right
//! after. One whose car stands somewhere else (a script moved it by a few metres) and that the push
//! brings no nearer is put there. Pure: the clock is passed in.

use std::time::{Duration, Instant};

use romevi_session::entity::Body;

use super::push::{AT_REST, REST_DISTANCE, Seen, Snap};

/// A copy slower than this across, in metres a second, is dead still: asleep, as the game left
/// it. A copy awake and setting off, or braking, reads more.
pub(super) const ASLEEP_SPEED: f32 = 0.05;
/// Its driver going at least this fast across, in metres a second, sets off: the speed from
/// which a copy is pushed rather than left to rest.
pub(super) const MOVE_OFF_SPEED: f32 = 0.3;
/// The share of the driver's speed across that must be along the copy's nose (either way) for
/// a speed along it to take the copy where the driver goes.
const ALONG_NOSE_SHARE: f32 = 0.7;
/// A copy made less than this long ago is left alone: it is still settling.
pub(super) const SETTLING: Duration = Duration::from_secs(1);
/// A copy is woken at most this often.
pub(super) const WAKE_EVERY: Duration = Duration::from_millis(500);

/// A copy that is not at the place its car stands at, and came no nearer by [`NEARER`] for this long, is
/// put there: asleep, or caught on something. After a try that did not hold (something of this game stands
/// there and pushes it out again) it waits twice as long...
pub(super) const ASLEEP_BESIDE: Duration = Duration::from_secs(1);
/// ...and after this many it stays beside it, until its car stands somewhere else.
pub(super) const MOST_TRIES: u32 = 3;
/// A push that brings a copy to its place closes more of the gap than this, in metres, in that time.
pub(super) const NEARER: f32 = 0.2;

/// How often a copy's way is measured against its driver's.
pub(super) const STALL_WINDOW: Duration = Duration::from_millis(250);
/// A copy's way is judged only when its driver went at least this far across in that time, in
/// metres: less tells a stalled copy from a lagging one too poorly.
const STALL_DRIVER_WAY: f32 = 0.5;
/// A copy that went less than this share of its driver's way, along it, stalled: asleep, though
/// it may read the speed it was given, or caught on something.
const OWN_WAY_SHARE: f32 = 0.4;

/// What a copy keeps for its waking between frames.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Waking {
    /// When it was first followed.
    pub(super) since: Option<Instant>,
    /// When it was last woken.
    pub(super) woken: Option<Instant>,
    /// Its driver's speed across last frame, in metres a second.
    pub(super) driver_speed: f32,
    /// Since when it has come no nearer to its place, and how far off it was then, in metres.
    pub(super) beside: Option<(Instant, f32)>,
    /// How often it was put where its car stands, and where that was.
    pub(super) tries: u32,
    pub(super) put_at: [f32; 3],
    /// Since when its way is measured, and where it and its driver were then.
    pub(super) progress: Option<(Instant, [f32; 3], [f32; 3])>,
    /// How often it was woken for stalling and went no further since. After [`MOST_TRIES`] it
    /// is left to the push until it goes its way again or its driver stops.
    pub(super) stalls: u32,
}

/// The speed across of `velocity`, in metres a second.
fn across(velocity: [f32; 3]) -> f32 {
    velocity[0].hypot(velocity[1])
}

/// The speed along its nose (backward negative) that wakes `seen`, asleep while its driver
/// (`wanted`) sets off along it and is not slowing (`driver_before`: the driver's speed across
/// last frame); none otherwise.
pub(super) fn speed(seen: &Seen, wanted: &Body, driver_before: f32) -> Option<f32> {
    let driver = across(wanted.velocity);
    let asleep = across(seen.velocity) < ASLEEP_SPEED;
    if !(asleep && driver >= MOVE_OFF_SPEED && driver >= driver_before) {
        return None;
    }
    along_nose(seen.rotation[2], wanted)
}

/// The driver's (`wanted`) speed along a nose facing `heading` (degrees), backward negative,
/// when that is most of its speed across; none otherwise.
fn along_nose(heading: f32, wanted: &Body) -> Option<f32> {
    // The game's heading: 0 faces north (+y), turning left as it grows.
    let (sin, cos) = heading.to_radians().sin_cos();
    let along = -sin * wanted.velocity[0] + cos * wanted.velocity[1];
    let share = ALONG_NOSE_SHARE * across(wanted.velocity);
    (along.is_finite() && along.abs() >= share).then_some(along)
}

impl Waking {
    /// Whether the copy `seen` is to be put where its car stands (`wanted`): it has come no nearer to
    /// that place for [`ASLEEP_BESIDE`], or longer after tries that did not hold.
    pub(super) fn beside(&mut self, seen: &Seen, wanted: &Body, now: Instant) -> bool {
        let off = |from: [f32; 3]| across(std::array::from_fn(|i| wanted.position[i] - from[i]));
        if off(self.put_at) > REST_DISTANCE {
            self.tries = 0;
        }
        let gap = off(seen.position);
        let stands = across(wanted.velocity) < AT_REST;
        if !stands || gap <= REST_DISTANCE || self.tries >= MOST_TRIES {
            self.beside = None;
            return false;
        }
        let (since, before) = *self.beside.get_or_insert((now, gap));
        if gap < before - NEARER {
            self.beside = Some((now, gap));
            return false;
        }
        let due = now.saturating_duration_since(since) >= ASLEEP_BESIDE * (1 << self.tries);
        if due {
            self.beside = None;
            self.tries += 1;
            self.put_at = wanted.position;
        }
        due
    }

    /// This frame's speed to wake a copy on wheels with, after it was moved as `snapped` says:
    /// pushed ([`Self::step`]), put in place far off or beside its place ([`Self::after_snap`]),
    /// or put back on the road, which is left alone.
    pub(super) fn frame(
        &mut self,
        seen: &Seen,
        wanted: &Body,
        snapped: Option<Snap>,
        now: Instant,
    ) -> Option<f32> {
        match snapped {
            None => self.step(seen, wanted, now),
            Some(Snap::Far | Snap::Asleep) => self.after_snap(wanted, now),
            Some(Snap::Under) => None,
        }
    }

    /// This frame's speed to wake the copy with, if it is to be woken: as [`speed`] says, or
    /// [`Self::stalled`] while its driver sets off along its nose, once it has settled and not
    /// again within [`WAKE_EVERY`] (twice that after each wake for stalling that did not help).
    /// Notes the driver's speed for the next frame either way.
    pub(super) fn step(&mut self, seen: &Seen, wanted: &Body, now: Instant) -> Option<f32> {
        let since = *self.since.get_or_insert(now);
        let settled = now.saturating_duration_since(since) >= SETTLING;
        let stalled = self.stalled(seen, wanted, now);
        let asleep = speed(seen, wanted, self.driver_speed).filter(|_| self.rested(0, now));
        self.driver_speed = across(wanted.velocity);
        let caught = (stalled && self.stalls < MOST_TRIES && self.rested(self.stalls, now))
            .then(|| along_nose(seen.rotation[2], wanted))
            .flatten();
        let push = asleep.or(caught).filter(|_| settled);
        if push.is_some() {
            self.woken = Some(now);
            self.stalls += u32::from(asleep.is_none());
        }
        push
    }

    /// Whether it is [`WAKE_EVERY`] times two to the `doublings` since it was last woken.
    fn rested(&self, doublings: u32, now: Instant) -> bool {
        let wait = WAKE_EVERY * (1 << doublings);
        self.woken
            .is_none_or(|then| now.saturating_duration_since(then) >= wait)
    }

    /// Whether the copy `seen` stalled: in the last [`STALL_WINDOW`] its driver (`wanted`) went
    /// at least [`STALL_DRIVER_WAY`] and it, along that way, less than [`OWN_WAY_SHARE`] of it.
    /// A copy that goes its way, or whose driver stops, starts its tries anew.
    pub(super) fn stalled(&mut self, seen: &Seen, wanted: &Body, now: Instant) -> bool {
        if across(wanted.velocity) < MOVE_OFF_SPEED {
            (self.progress, self.stalls) = (None, 0);
            return false;
        }
        let (since, own_from, driver_from) =
            *self
                .progress
                .get_or_insert((now, seen.position, wanted.position));
        if now.saturating_duration_since(since) < STALL_WINDOW {
            return false;
        }
        self.progress = Some((now, seen.position, wanted.position));
        let way: [f32; 3] = std::array::from_fn(|i| wanted.position[i] - driver_from[i]);
        let driver_way = across(way);
        if !driver_way.is_finite() || driver_way < STALL_DRIVER_WAY {
            return false;
        }
        let own = [0, 1].map(|i| seen.position[i] - own_from[i]);
        let own_way = (own[0] * way[0] + own[1] * way[1]) / driver_way;
        let stalled = own_way < OWN_WAY_SHARE * driver_way;
        if !stalled {
            self.stalls = 0;
        }
        stalled
    }

    /// The speed along its nose to wake a copy on wheels with right after it was put where its
    /// driver (`wanted`) is, turned as it: the driver's along its heading, while it goes at least
    /// [`MOVE_OFF_SPEED`]. Its way is measured anew from there.
    pub(super) fn after_snap(&mut self, wanted: &Body, now: Instant) -> Option<f32> {
        self.since.get_or_insert(now);
        self.progress = None;
        self.driver_speed = across(wanted.velocity);
        let along = along_nose(wanted.rotation[2], wanted)
            .filter(|_| self.driver_speed >= MOVE_OFF_SPEED)?;
        self.woken = Some(now);
        Some(along)
    }
}
