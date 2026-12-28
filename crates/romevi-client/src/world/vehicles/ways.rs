// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Another player's way into a seat of a vehicle's copy, or out of it, played on their stand-in
//! with the game's own tasks, decided without the game: the seat the server gives the player is
//! the authority, and their [`action::BOARDING`] flag only says when the game's own way started.
//! A way is played only on a copy that stands, for a stand-in near it and able, into a seat that
//! is free or its own, and only for a bounded time; whenever an assumption fails the stand-in is
//! put in the seat at once, as without the flag. A player with no flag and no way kept costs the
//! game nothing ([`Look`] is not asked).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::{PlayerId, action};

/// A stand-in is sent its way in only this near the copy, in metres.
pub(super) const ENTER_NEAR: f32 = 12.0;
/// A copy stands below this speed, in metres a second (`GET_ENTITY_SPEED`).
pub(super) const STANDS_BELOW: f32 = 1.0;
/// A task just given is not read back before this: the game has not started it yet.
pub(super) const SETTLE: Duration = Duration::from_millis(600);
/// A way whose stand-in cannot be read this long is over.
pub(super) const UNREAD_FOR: Duration = Duration::from_secs(3);
/// The longest way in, the walk to the door included.
pub(super) const ENTER_FOR: Duration = Duration::from_secs(10);
/// After its player sits, the stand-in has this long more to finish getting in.
pub(super) const FINISH_FOR: Duration = Duration::from_millis(1500);
/// The longest way out: the stand-in is not put back in its seat meanwhile.
pub(super) const LEAVE_FOR: Duration = Duration::from_secs(4);

/// What the game says of a stand-in and the copy it rides, asked only when a way needs it.
pub(super) trait Look {
    /// The copy stands ([`STANDS_BELOW`]).
    fn stands(&mut self) -> bool;
    /// The stand-in is within [`ENTER_NEAR`] of the copy.
    fn near(&mut self) -> bool;
    /// The seat is free, or the stand-in's own.
    fn seat_free(&mut self) -> bool;
    /// The stand-in is alive and not limp.
    fn able(&mut self) -> bool;
    /// The stand-in is getting into a vehicle (none: unread).
    fn getting_in(&mut self) -> Option<bool>;
    /// The stand-in sits in the copy.
    fn sits(&mut self) -> bool;
}

/// What a stand-in in a copy's seat is given this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// No way: as without the flag, seated when it did not sit there last frame.
    Plain,
    /// Its way in starts: the game's enter task.
    Enter,
    /// Its way out starts: the game's leave task.
    Leave,
    /// Put in the seat now: a way ended without it there.
    Seat,
    /// Its way plays on: nothing.
    Wait,
}

/// Which way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    In,
    Out,
}

/// A way kept for a player.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Way {
    /// The copy and the seat it is for.
    seat: (u128, i8),
    kind: Kind,
    started: Instant,
    /// Since when the stand-in could not be read.
    unread: Option<Instant>,
    /// When its player's flags first had them seated.
    seated: Option<Instant>,
    /// Over: kept, so the same flag does not start it again.
    ended: bool,
}

/// The ways kept, by player.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Ways {
    kept: BTreeMap<PlayerId, Way>,
}

/// The way `flags` say their player is on, if any.
fn kind_of(flags: u16) -> Option<Kind> {
    if flags & action::BOARDING == 0 || flags & action::DEAD != 0 {
        return None;
    }
    Some(if flags & action::IN_VEHICLE == 0 {
        Kind::In
    } else {
        Kind::Out
    })
}

/// How long since `then`.
fn since(now: Instant, then: Instant) -> Duration {
    now.saturating_duration_since(then)
}

impl Ways {
    /// What `player`'s stand-in in `seat` (the copy's entity and the seat the server gives them)
    /// is given this frame, their flags being `flags`.
    pub(super) fn step(
        &mut self,
        player: PlayerId,
        seat: (u128, i8),
        flags: u16,
        look: &mut dyn Look,
        now: Instant,
    ) -> Step {
        let wanted = kind_of(flags);
        let stale = self
            .kept
            .get(&player)
            .is_some_and(|way| way.seat != seat || (way.ended && Some(way.kind) != wanted));
        if stale {
            self.kept.remove(&player);
        }
        let Some(way) = self.kept.get_mut(&player) else {
            return self.start(player, seat, wanted, look, now);
        };
        if way.ended {
            return Step::Plain;
        }
        let step = match way.kind {
            Kind::In => way_in(way, flags, look, now),
            Kind::Out => way_out(way, look, now),
        };
        if matches!(step, Step::Seat | Step::Plain) {
            way.ended = true;
        }
        step
    }

    /// A new way for `player`, when their flags say one and the game allows it; otherwise
    /// [`Step::Plain`] (and a way that may not start is kept as ended, so it is not asked again).
    fn start(
        &mut self,
        player: PlayerId,
        seat: (u128, i8),
        wanted: Option<Kind>,
        look: &mut dyn Look,
        now: Instant,
    ) -> Step {
        let Some(kind) = wanted else {
            return Step::Plain;
        };
        let allowed = match kind {
            Kind::In => look.stands() && look.near() && look.seat_free() && look.able(),
            Kind::Out => look.sits() && look.stands(),
        };
        self.kept.insert(
            player,
            Way {
                seat,
                kind,
                started: now,
                unread: None,
                seated: None,
                ended: !allowed,
            },
        );
        match (allowed, kind) {
            (false, _) => Step::Plain,
            (true, Kind::In) => Step::Enter,
            (true, Kind::Out) => Step::Leave,
        }
    }

    /// The players on a way now.
    pub(super) fn players(&self) -> Vec<PlayerId> {
        self.kept
            .iter()
            .filter(|(_, way)| !way.ended)
            .map(|(player, _)| *player)
            .collect()
    }

    /// Only the ways of the players seated in a copy this frame are kept.
    pub(super) fn keep_only(&mut self, seated: &BTreeSet<PlayerId>) {
        self.kept.retain(|player, _| seated.contains(player));
    }

    pub(super) fn clear(&mut self) {
        self.kept.clear();
    }
}

/// A way in that plays: waited for while the stand-in gets in, within its bounds; then, or when
/// the game no longer allows it, the stand-in is seated ([`Step::Plain`] when it sits already).
fn way_in(way: &mut Way, flags: u16, look: &mut dyn Look, now: Instant) -> Step {
    let age = since(now, way.started);
    let seated = flags & action::IN_VEHICLE != 0 && flags & action::BOARDING == 0;
    if seated {
        way.seated.get_or_insert(now);
    }
    let finished = way.seated.is_some_and(|at| since(now, at) >= FINISH_FOR);
    // Gave up on the way in: neither on it nor seated.
    let gave_up = flags & (action::IN_VEHICLE | action::BOARDING) == 0;
    if age >= ENTER_FOR
        || finished
        || gave_up
        || !(look.able() && look.stands() && look.seat_free())
    {
        return seat_unless_sitting(look);
    }
    if age < SETTLE {
        return Step::Wait;
    }
    match look.getting_in() {
        Some(true) => {
            way.unread = None;
            Step::Wait
        }
        None => {
            let unread = *way.unread.get_or_insert(now);
            if since(now, unread) >= UNREAD_FOR {
                seat_unless_sitting(look)
            } else {
                Step::Wait
            }
        }
        Some(false) => seat_unless_sitting(look),
    }
}

/// A way out that plays: nothing for [`LEAVE_FOR`]; after it, the stand-in goes back to the seat
/// the server still gives its player.
fn way_out(way: &mut Way, look: &mut dyn Look, now: Instant) -> Step {
    if since(now, way.started) < LEAVE_FOR {
        return Step::Wait;
    }
    seat_unless_sitting(look)
}

/// The end of a way: seated, unless the stand-in sits in the copy already.
fn seat_unless_sitting(look: &mut dyn Look) -> Step {
    if look.sits() { Step::Plain } else { Step::Seat }
}
