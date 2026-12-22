// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One player's ammunition as the server holds it.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// The most rounds of one type a player has.
pub(crate) const MAX_ROUNDS: u32 = 9_999;
/// How long after rounds were taken from a player their shots may still be with them: the order
/// is on its way to a game that fires on. Twice half a second there and back, and half a second.
const STILL_FIRED: Duration = Duration::from_millis(1_500);
/// How long after a change of the server's a game's lower total says nothing: the order is on its
/// way.
const UNSETTLED: Duration = Duration::from_secs(5);
/// How long a game's lower total stands before the server takes it over.
const LOWER_FOR: Duration = Duration::from_secs(2);
/// How long shots may be ahead of their game's word of what the weapon takes.
const UNSAID_FOR: Duration = Duration::from_secs(2);
/// A launch this soon after a shot with the same weapon, or before it, is that shot.
const SAME_SHOT: Duration = Duration::from_millis(250);
/// Weapons and types kept for one player; more than a character carries.
const MOST_KINDS: usize = 128;

/// The rounds of one type.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Held {
    rounds: u32,
    /// Rounds just taken away, which shots may still be with until then.
    spare: Option<(u32, Instant)>,
    /// A lower total the game reported, less the shots since, and when it first did.
    lower: Option<(u32, Instant)>,
    /// When the server last changed them other than for a shot.
    changed: Option<Instant>,
}

/// One pull of the trigger, or a launch.
#[derive(Clone, Copy, Debug)]
struct Fired {
    /// The game's number of the pull; none for a launch.
    pull: Option<u8>,
    /// Reports of it so far.
    reports: u8,
    at: Instant,
}

/// What fired a round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Trigger {
    /// A shot of the pull of this number (0: not said), of which up to so many reports are one.
    Pull(u8, u8),
    /// A projectile launched or thrown.
    Launch,
}

/// One player's ammunition: rounds by type, and what each weapon takes.
#[derive(Clone, Debug, Default)]
pub(crate) struct Pouch {
    held: BTreeMap<u32, Held>,
    /// The type each weapon takes, as the player's game said; 0 for none.
    types: BTreeMap<u32, u32>,
    /// Rounds given for a weapon whose type is not known yet.
    waiting: BTreeMap<u32, i64>,
    /// Shots with a weapon whose type is not known yet, and since when.
    unsaid: BTreeMap<u32, (u32, Instant)>,
    fired: BTreeMap<u32, Fired>,
    /// The weapons given with the game's own first load, which the game reports until then.
    loads: BTreeMap<u32, Instant>,
    /// What the server kept of an earlier visit is in it.
    pub(crate) opened: bool,
    /// It changed since it was last kept, and when that was.
    pub(crate) changed: bool,
    pub(crate) kept_at: Option<Instant>,
}

impl Pouch {
    /// What `weapon` takes, as the player's game said.
    pub(crate) fn type_of(&self, weapon: u32) -> Option<u32> {
        self.types.get(&weapon).copied()
    }

    /// The rounds of type `ammo`.
    pub(crate) fn rounds(&self, ammo: u32) -> u32 {
        self.held.get(&ammo).map_or(0, |held| held.rounds)
    }

    /// Rounds waiting for `weapon`'s type to be known.
    pub(crate) fn waiting(&self, weapon: u32) -> u32 {
        let waiting = self.waiting.get(&weapon).copied().unwrap_or(0);
        u32::try_from(waiting).unwrap_or(0)
    }

    /// Every type with rounds.
    pub(crate) fn all(&self) -> Vec<(u32, u32)> {
        self.held
            .iter()
            .filter(|(_, held)| held.rounds > 0)
            .map(|(ammo, held)| (*ammo, held.rounds))
            .collect()
    }

    /// The rounds of type `ammo` go up or down by `by` at `now`: the old number and the new.
    /// Shots may be with rounds taken away for a moment more.
    pub(crate) fn change(&mut self, ammo: u32, by: i64, now: Instant) -> (u32, u32) {
        if ammo == 0 || (self.held.len() >= MOST_KINDS && !self.held.contains_key(&ammo)) {
            return (0, 0);
        }
        let held = self.held.entry(ammo).or_default();
        let old = held.rounds;
        let new = (i64::from(old) + by).clamp(0, i64::from(MAX_ROUNDS)) as u32;
        held.rounds = new;
        (held.lower, held.changed) = (None, Some(now));
        if new < old {
            let spare = held.spare.filter(|(_, until)| *until > now);
            let left = spare.map_or(0, |(rounds, _)| rounds);
            held.spare = Some((left + (old - new), now + STILL_FIRED));
        }
        self.changed |= old != new;
        (old, new)
    }

    /// Rounds for `weapon`, whose type the game has not said: kept until it does.
    pub(crate) fn wait(&mut self, weapon: u32, by: i64) {
        if self.waiting.len() < MOST_KINDS || self.waiting.contains_key(&weapon) {
            let waiting = self.waiting.entry(weapon).or_default();
            *waiting = (*waiting + by).clamp(0, i64::from(MAX_ROUNDS));
        }
    }

    /// The game says `weapon` takes `ammo`: what waited for that is settled.
    pub(crate) fn said(&mut self, weapon: u32, ammo: u32, now: Instant) {
        if self.types.len() >= MOST_KINDS && !self.types.contains_key(&weapon) {
            return;
        }
        self.types.insert(weapon, ammo);
        if let Some(rounds) = self.waiting.remove(&weapon) {
            self.change(ammo, rounds, now);
        }
        if let Some((shots, _)) = self.unsaid.remove(&weapon) {
            for _ in 0..shots {
                self.take(ammo, now);
            }
        }
    }

    /// A round for a shot with `weapon`, which takes `ammo` when that is known: false when there
    /// is none. The reports of one pull, and a launch with its shot, are one round.
    pub(crate) fn fire(
        &mut self,
        weapon: u32,
        ammo: Option<u32>,
        trigger: Trigger,
        now: Instant,
    ) -> bool {
        if !self.new_round(weapon, trigger, now) {
            return true;
        }
        match ammo {
            Some(0) => true,
            Some(ammo) => self.take(ammo, now),
            None => {
                if self.unsaid.len() >= MOST_KINDS && !self.unsaid.contains_key(&weapon) {
                    return false;
                }
                let (shots, since) = self.unsaid.entry(weapon).or_insert((0, now));
                *shots = shots.saturating_add(1);
                now.saturating_duration_since(*since) < UNSAID_FOR
            }
        }
    }

    /// Whether `trigger` takes a round of its own.
    fn new_round(&mut self, weapon: u32, trigger: Trigger, now: Instant) -> bool {
        let last = self.fired.get_mut(&weapon);
        let same = match (trigger, last) {
            (Trigger::Pull(pull, most), Some(last)) => match last.pull {
                Some(before) => {
                    last.reports = last.reports.saturating_add(1);
                    pull != 0 && before == pull && last.reports <= most
                }
                None => now.saturating_duration_since(last.at) < SAME_SHOT,
            },
            (Trigger::Launch, Some(last)) => {
                last.pull.is_some() && now.saturating_duration_since(last.at) < SAME_SHOT
            }
            (_, None) => false,
        };
        if same && matches!(trigger, Trigger::Pull(..)) {
            // A pull's further reports keep its number; a launch's shot is the launch's.
            return false;
        }
        if self.fired.len() < MOST_KINDS || self.fired.contains_key(&weapon) {
            let pull = match trigger {
                Trigger::Pull(pull, _) => Some(pull),
                Trigger::Launch => None,
            };
            self.fired.insert(
                weapon,
                Fired {
                    pull,
                    reports: 1,
                    at: now,
                },
            );
        }
        !same
    }

    /// One round of type `ammo`, or one just taken away.
    fn take(&mut self, ammo: u32, now: Instant) -> bool {
        self.settle_lower(ammo, now);
        let Some(held) = self.held.get_mut(&ammo) else {
            return false;
        };
        if held.rounds > 0 {
            held.rounds -= 1;
            if let Some((lower, _)) = &mut held.lower {
                *lower = lower.saturating_sub(1);
            }
            self.changed = true;
            return true;
        }
        match &mut held.spare {
            Some((rounds, until)) if *rounds > 0 && *until > now => {
                *rounds -= 1;
                true
            }
            _ => false,
        }
    }

    /// The game has only `rounds` of type `ammo` at `now`: taken over once it stood for a while,
    /// unless the server just changed them.
    pub(crate) fn lower(&mut self, ammo: u32, rounds: u32, now: Instant) {
        self.settle_lower(ammo, now);
        let Some(held) = self.held.get_mut(&ammo) else {
            return;
        };
        let unsettled = held
            .changed
            .is_some_and(|at| now.saturating_duration_since(at) < UNSETTLED);
        held.lower = match held.lower {
            _ if rounds >= held.rounds || unsettled => None,
            Some((_, since)) => Some((rounds, since)),
            None => Some((rounds, now)),
        };
    }

    /// A lower total that stood long enough is the server's now.
    pub(crate) fn settle_lower(&mut self, ammo: u32, now: Instant) {
        if let Some(held) = self.held.get_mut(&ammo)
            && let Some((rounds, since)) = held.lower
            && now.saturating_duration_since(since) >= LOWER_FOR
        {
            held.lower = None;
            held.rounds = held.rounds.min(rounds);
            self.changed = true;
        }
    }

    /// Every lower total that stood long enough is the server's now.
    pub(crate) fn settle_all(&mut self, now: Instant) {
        let kinds: Vec<u32> = self.held.keys().copied().collect();
        for ammo in kinds {
            self.settle_lower(ammo, now);
        }
    }

    /// `weapon` was given with the game's own first load, which its game reports before `until`.
    pub(crate) fn expect_load(&mut self, weapon: u32, until: Instant) {
        if self.loads.len() < MOST_KINDS {
            self.loads.insert(weapon, until);
        }
    }

    /// Whether rounds of type `ammo` may be a given weapon's first load at `now`: once each.
    pub(crate) fn first_load(&mut self, ammo: u32, now: Instant) -> bool {
        self.loads.retain(|_, until| *until > now);
        let weapon = self
            .loads
            .keys()
            .copied()
            .find(|weapon| self.types.get(weapon) == Some(&ammo));
        weapon.is_some_and(|weapon| self.loads.remove(&weapon).is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PISTOL: u32 = 1;
    const NINE: u32 = 9;

    fn loaded(rounds: i64, now: Instant) -> Pouch {
        let mut pouch = Pouch::default();
        pouch.said(PISTOL, NINE, now);
        pouch.change(NINE, rounds, now);
        pouch
    }

    fn shoot(pouch: &mut Pouch, pull: u8, now: Instant) -> bool {
        let ammo = pouch.type_of(PISTOL);
        pouch.fire(PISTOL, ammo, Trigger::Pull(pull, 3), now)
    }

    #[test]
    fn each_pull_takes_a_round_until_none_is_left() {
        let now = Instant::now();
        let mut pouch = loaded(2, now);
        assert!(shoot(&mut pouch, 1, now));
        assert!(
            shoot(&mut pouch, 1, now) && shoot(&mut pouch, 1, now),
            "its other hits"
        );
        assert_eq!(pouch.rounds(NINE), 1);
        assert!(shoot(&mut pouch, 1, now), "more than one pull has");
        assert_eq!(pouch.rounds(NINE), 0);
        assert!(!shoot(&mut pouch, 2, now));
        assert!(!shoot(&mut pouch, 0, now) && !shoot(&mut pouch, 0, now));
    }

    #[test]
    fn a_launch_and_its_shot_are_one_round() {
        let start = Instant::now();
        let mut pouch = loaded(5, start);
        let launch = |pouch: &mut Pouch, now| pouch.fire(PISTOL, Some(NINE), Trigger::Launch, now);
        assert!(shoot(&mut pouch, 1, start) && launch(&mut pouch, start));
        assert_eq!(pouch.rounds(NINE), 4);
        let later = start + SAME_SHOT;
        assert!(launch(&mut pouch, later) && shoot(&mut pouch, 2, later));
        assert_eq!(pouch.rounds(NINE), 3);
        // Two launches are two, however soon.
        assert!(launch(&mut pouch, later + SAME_SHOT) && launch(&mut pouch, later + SAME_SHOT));
        assert_eq!(pouch.rounds(NINE), 1);
    }

    #[test]
    fn shots_on_their_way_are_with_rounds_just_taken() {
        let start = Instant::now();
        let mut pouch = loaded(3, start);
        assert_eq!(pouch.change(NINE, -3, start), (3, 0));
        assert!(shoot(&mut pouch, 1, start) && shoot(&mut pouch, 2, start));
        assert!(!shoot(&mut pouch, 3, start + STILL_FIRED));
        assert_eq!(pouch.change(NINE, 50_000, start), (0, MAX_ROUNDS));
    }

    #[test]
    fn shots_ahead_of_what_the_weapon_takes_are_counted_once_it_is_said() {
        let start = Instant::now();
        let mut pouch = Pouch::default();
        pouch.wait(PISTOL, 10);
        assert_eq!(pouch.waiting(PISTOL), 10);
        assert!(shoot(&mut pouch, 1, start) && shoot(&mut pouch, 2, start));
        pouch.said(PISTOL, NINE, start);
        assert_eq!((pouch.rounds(NINE), pouch.waiting(PISTOL)), (8, 0));
        // One never said is taken no longer.
        let fire = |pouch: &mut Pouch, now| pouch.fire(7, None, Trigger::Pull(0, 1), now);
        assert!(fire(&mut pouch, start));
        assert!(!fire(&mut pouch, start + UNSAID_FOR));
        // A weapon that takes nothing fires for ever.
        assert!((0..500).all(|_| pouch.fire(8, Some(0), Trigger::Pull(0, 1), start)));
    }

    #[test]
    fn a_lower_total_counts_once_it_stood_and_nothing_was_on_its_way() {
        let start = Instant::now();
        let mut pouch = loaded(30, start);
        pouch.lower(NINE, 0, start + Duration::from_secs(1));
        pouch.settle_lower(NINE, start + Duration::from_secs(4));
        assert_eq!(pouch.rounds(NINE), 30, "an order was on its way");
        let calm = start + UNSETTLED;
        pouch.lower(NINE, 10, calm);
        assert!(shoot(&mut pouch, 1, calm));
        assert_eq!(pouch.rounds(NINE), 29);
        pouch.settle_lower(NINE, calm + LOWER_FOR);
        assert_eq!(pouch.rounds(NINE), 9, "less the shot since");
        // Back up before that: nothing happens.
        pouch.lower(NINE, 1, calm + LOWER_FOR);
        pouch.lower(NINE, 9, calm + LOWER_FOR);
        pouch.settle_lower(NINE, calm + LOWER_FOR * 3);
        assert_eq!(pouch.rounds(NINE), 9);
    }

    #[test]
    fn a_given_weapon_s_first_load_is_taken_once() {
        let start = Instant::now();
        let mut pouch = loaded(0, start);
        assert!(!pouch.first_load(NINE, start));
        pouch.expect_load(PISTOL, start + Duration::from_secs(10));
        assert!(!pouch.first_load(8, start), "of another type");
        assert!(pouch.first_load(NINE, start) && !pouch.first_load(NINE, start));
        pouch.expect_load(PISTOL, start + Duration::from_secs(10));
        assert!(!pouch.first_load(NINE, start + Duration::from_secs(10)));
    }
}
