// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When the local player's hits are marked at the crosshair, with the game's own marker
//! (`romevi_game::hit_marker`): the damage they do to players and shared peds is the server's to
//! deal, so the game withholds it and marks nothing itself.
//!
//! - **A hit is marked at once**, as soon as this game saw it. The server's word comes a round trip
//!   later, which would feel wrong on every shot.
//! - **A kill is marked only at the server's word**, and so is a hit this game did not see itself (an
//!   explosion the server dealt).
//! - **Whom the player cannot hurt is not marked.** The server says beforehand who that is, of those
//!   this game shows (`Order::Spared`: friendly fire is off, the target is invincible).
//! - **A target that takes nothing is not marked again.** When the server refuses a hit as a matter of
//!   course, or never answers it (a resource forbade it, which nobody can say beforehand), the target
//!   is in [doubt](Target::doubted): its next hits are marked when the server counts them.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use romevi_game::hit_marker::Marker;
use romevi_session::PlayerId;

/// How long the server's answer to a hit is waited for: well over a slow round trip.
const ANSWERED_WITHIN: Duration = Duration::from_millis(1500);
/// How long a target stays in doubt after the last hit that came to nothing.
const DOUBTED_FOR: Duration = Duration::from_secs(10);
/// The most hits on one target that wait for an answer.
const MOST_ASKED: usize = 64;

/// Why the server does not take a hit whatever the shot was like (romevi-server `fights/shot.rs`,
/// `Refusal`).
mod refusal {
    pub const DEAD: u32 = 3;
    pub const FRIENDLY_FIRE: u32 = 9;
    pub const INVINCIBLE: u32 = 10;
}

/// A hit reported: when, and whether it was marked then.
#[derive(Clone, Copy)]
struct Asked {
    at: Instant,
    marked: bool,
}

#[derive(Default)]
struct Target {
    asked: VecDeque<Asked>,
    /// Since when its hits come to nothing.
    doubted: Option<Instant>,
}

#[derive(Default)]
struct Book {
    targets: BTreeMap<PlayerId, Target>,
    /// Whom the server says this player cannot hurt.
    spared: BTreeSet<PlayerId>,
}

impl Book {
    /// This game saw a hit on `target`.
    fn struck(&mut self, target: PlayerId, now: Instant) -> Option<Marker> {
        let spared = self.spared.contains(&target);
        let target = self.targets.entry(target).or_default();
        let marked = !spared && target.doubted.is_none();
        if target.asked.len() == MOST_ASKED {
            target.asked.pop_front();
        }
        target.asked.push_back(Asked { at: now, marked });
        marked.then_some(Marker::Hit)
    }

    /// The server dealt a hit of this player's to `target`, who died of it if `dead`. `burnt`: by a
    /// fire, which takes a little many times over and is not marked each time.
    fn counted(
        &mut self,
        target: PlayerId,
        (dead, burnt): (bool, bool),
        now: Instant,
    ) -> Option<Marker> {
        let known = self.targets.entry(target).or_default();
        let answers = if burnt { None } else { known.asked.pop_front() };
        // Whoever is dead takes nothing more until they are back.
        known.doubted = dead.then_some(now);
        if dead {
            Some(Marker::Kill)
        } else if burnt || answers.is_some_and(|asked| asked.marked) {
            None
        } else {
            Some(Marker::Hit)
        }
    }

    /// The server did not take a hit on `target`, for `code`.
    fn refused(&mut self, target: PlayerId, code: u32, now: Instant) {
        let known = self.targets.entry(target).or_default();
        known.asked.pop_front();
        if [refusal::DEAD, refusal::FRIENDLY_FIRE, refusal::INVINCIBLE].contains(&code) {
            known.doubted = Some(now);
        }
    }

    /// Hits that got no answer put their target in doubt, and old doubts end.
    fn step(&mut self, now: Instant) {
        self.targets.retain(|_, target| {
            while (target.asked.front())
                .is_some_and(|asked| now.saturating_duration_since(asked.at) >= ANSWERED_WITHIN)
            {
                target.asked.pop_front();
                target.doubted = Some(now);
            }
            if (target.doubted)
                .is_some_and(|since| now.saturating_duration_since(since) >= DOUBTED_FOR)
            {
                target.doubted = None;
            }
            !target.asked.is_empty() || target.doubted.is_some()
        });
    }
}

static MARKERS: Mutex<Book> = Mutex::new(Book {
    targets: BTreeMap::new(),
    spared: BTreeSet::new(),
});

fn with(note: impl FnOnce(&mut Book) -> Option<Marker>, image: &romevi_game::image::Image) {
    let marker = note(&mut MARKERS.lock().unwrap_or_else(PoisonError::into_inner));
    if let Some(marker) = marker
        && !romevi_game::hit_marker::show(image, marker)
    {
        tracing::debug!("hit markers: the crosshair is not there");
    }
}

/// This game saw the local player hit `target` (a player, or a shared ped by its id).
pub(super) fn struck(image: &romevi_game::image::Image, target: PlayerId) {
    with(|book| book.struck(target, Instant::now()), image);
}

/// The server dealt a hit of the local player's to `target` ([`Book::counted`]).
pub(super) fn counted(image: &romevi_game::image::Image, target: PlayerId, how: (bool, bool)) {
    with(|book| book.counted(target, how, Instant::now()), image);
}

/// The server did not take a hit of the local player's.
pub(super) fn refused(target: PlayerId, code: u32) {
    let mut book = MARKERS.lock().unwrap_or_else(PoisonError::into_inner);
    book.refused(target, code, Instant::now());
}

/// Once a frame.
pub(super) fn step() {
    let mut book = MARKERS.lock().unwrap_or_else(PoisonError::into_inner);
    book.step(Instant::now());
}

/// The session ended: what that server owed an answer to is void.
pub(super) fn clear() {
    let mut book = MARKERS.lock().unwrap_or_else(PoisonError::into_inner);
    *book = Book::default();
}

/// From the session thread: whom the server says this player cannot hurt, when it does.
pub(super) fn orders(received: &[romevi_session::Order]) {
    for order in received {
        if let romevi_session::Order::Spared(told) = order {
            let mut book = MARKERS.lock().unwrap_or_else(PoisonError::into_inner);
            book.spared = told.targets.iter().map(|id| PlayerId::new(*id)).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRIEND: PlayerId = PlayerId::new(2);
    /// How a hit counted: they live, they died of it, and a fire's.
    const LIVES: (bool, bool) = (false, false);
    const DIES: (bool, bool) = (true, false);
    const BURNS: (bool, bool) = (false, true);
    /// `Refusal::Missed`: this shot alone was not taken.
    const MISSED: u32 = 4;

    #[test]
    fn a_hit_is_marked_at_once_and_not_again_when_it_counts() {
        let (mut book, now) = (Book::default(), Instant::now());
        // Two shots before the first answer.
        assert_eq!(book.struck(FRIEND, now), Some(Marker::Hit));
        assert_eq!(book.struck(FRIEND, now), Some(Marker::Hit));
        assert_eq!(book.counted(FRIEND, LIVES, now), None);
        assert_eq!(book.counted(FRIEND, LIVES, now), None);
        // One this game did not see: an explosion the server dealt.
        assert_eq!(book.counted(FRIEND, LIVES, now), Some(Marker::Hit));
    }

    #[test]
    fn a_kill_is_marked_only_at_the_servers_word() {
        let (mut book, now) = (Book::default(), Instant::now());
        assert_eq!(book.struck(FRIEND, now), Some(Marker::Hit));
        assert_eq!(book.counted(FRIEND, DIES, now), Some(Marker::Kill));
        // Shots at the body, until they are back and the server counts one.
        assert_eq!(book.struck(FRIEND, now), None);
        book.refused(FRIEND, refusal::DEAD, now);
        assert_eq!(book.struck(FRIEND, now), None);
        assert_eq!(book.counted(FRIEND, LIVES, now), Some(Marker::Hit));
        assert_eq!(book.struck(FRIEND, now), Some(Marker::Hit));
    }

    #[test]
    fn a_target_the_rules_protect_is_marked_once_and_no_more() {
        for code in [refusal::FRIENDLY_FIRE, refusal::INVINCIBLE] {
            let (mut book, now) = (Book::default(), Instant::now());
            assert_eq!(book.struck(FRIEND, now), Some(Marker::Hit));
            book.refused(FRIEND, code, now);
            assert_eq!(book.struck(FRIEND, now), None);
            // Another player is not in doubt for it.
            assert_eq!(book.struck(PlayerId::new(3), now), Some(Marker::Hit));
        }
    }

    #[test]
    fn whom_the_player_cannot_hurt_is_never_marked_while_the_server_says_so() {
        let (mut book, now) = (Book::default(), Instant::now());
        book.spared.insert(FRIEND);
        assert_eq!(book.struck(FRIEND, now), None, "not even the first time");
        assert_eq!(book.struck(PlayerId::new(3), now), Some(Marker::Hit));
        // The word is for the marker alone: a hit the server counts all the same is marked.
        assert_eq!(book.counted(FRIEND, LIVES, now), Some(Marker::Hit));
        book.spared.clear();
        assert_eq!(book.struck(FRIEND, now), Some(Marker::Hit));
    }

    #[test]
    fn a_shot_that_missed_by_the_servers_count_says_nothing_of_the_target() {
        let (mut book, now) = (Book::default(), Instant::now());
        book.struck(FRIEND, now);
        book.refused(FRIEND, MISSED, now);
        assert_eq!(book.struck(FRIEND, now), Some(Marker::Hit));
    }

    #[test]
    fn hits_nobody_answers_are_forbidden_until_one_counts_or_a_while_has_passed() {
        let (mut book, start) = (Book::default(), Instant::now());
        book.struck(FRIEND, start);
        let late = start + ANSWERED_WITHIN;
        book.step(late);
        assert_eq!(book.struck(FRIEND, late), None);
        // The rule is gone: the server counts it, and all is as before.
        assert_eq!(book.counted(FRIEND, LIVES, late), Some(Marker::Hit));
        assert_eq!(book.struck(FRIEND, late), Some(Marker::Hit));
        let later = late + ANSWERED_WITHIN;
        book.step(later);
        assert_eq!(book.struck(FRIEND, later), None);
        book.targets.get_mut(&FRIEND).unwrap().asked.clear();
        book.step(later + DOUBTED_FOR);
        assert!(book.targets.is_empty(), "nothing is kept of it");
        assert_eq!(book.struck(FRIEND, later + DOUBTED_FOR), Some(Marker::Hit));
    }

    #[test]
    fn a_fire_marks_nothing_but_the_death() {
        let (mut book, now) = (Book::default(), Instant::now());
        assert_eq!(book.struck(FRIEND, now), Some(Marker::Hit));
        assert_eq!(book.counted(FRIEND, BURNS, now), None);
        // The shot's own answer is still to come.
        assert_eq!(book.counted(FRIEND, LIVES, now), None);
        assert_eq!(book.counted(FRIEND, (true, true), now), Some(Marker::Kill));
    }
}
