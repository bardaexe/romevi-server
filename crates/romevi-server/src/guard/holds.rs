// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What goes on for each player that the anti-cheat must not hold against them: what the server
//! or a resource made of them (invincible, carried, a spectator, a resource's code running in
//! their game), and what a resource or an admin says they may do (`AntiCheat.Exempt`). It is all
//! told again to an anti-cheat that starts anew.
//!
//! None of it changes what the server's own rules take or refuse.
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use romevi_guard_api::Fact;
use romevi_guard_api::facts::effect;

/// The most exemptions one resource, or the admins together, hold at once.
pub(crate) const MAX_STATED: usize = 4096;

/// What a player may do, in the words of `AntiCheat.Exempt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum What {
    Movement,
    Flight,
    Speed,
    Teleport,
    Health,
    Weapons,
    Combat,
    All,
}

impl What {
    const ALL: [(Self, &'static str); 8] = [
        (Self::Movement, "movement"),
        (Self::Flight, "flight"),
        (Self::Speed, "speed"),
        (Self::Teleport, "teleport"),
        (Self::Health, "health"),
        (Self::Weapons, "weapons"),
        (Self::Combat, "combat"),
        (Self::All, "all"),
    ];
    /// The words, as the console lists them.
    pub(crate) const WORDS: &'static [&'static str] = &[
        "movement", "flight", "speed", "teleport", "health", "weapons", "combat", "all",
    ];

    pub(crate) fn named(word: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(_, w)| *w == word)
            .map(|(what, _)| *what)
    }

    pub(crate) fn word(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(what, _)| *what == self)
            .map_or("", |(_, word)| word)
    }

    fn effects(self) -> u32 {
        match self {
            Self::Movement => {
                effect::MOVES
                    | effect::VELOCITY
                    | effect::FLIGHT
                    | effect::COLLISION
                    | effect::FROZEN
                    | effect::CAMERA
            }
            Self::Flight => effect::FLIGHT | effect::VELOCITY,
            Self::Speed => effect::VELOCITY,
            Self::Teleport => effect::MOVES,
            Self::Health => effect::HEALTH | effect::ARMOUR | effect::INVINCIBLE,
            Self::Weapons => effect::WEAPON | effect::AMMO,
            Self::Combat => effect::COMBAT,
            Self::All => effect::ALL,
        }
    }
}

/// What goes on: at most one of each for a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Key {
    Invincible,
    Frozen,
    Spectating,
    Carried,
    Attached,
    /// What resources made of the vehicles they ride in or simulate.
    Vehicle,
    /// A run of an in-game function, by its number.
    Run(u64),
    /// An exemption, by its number.
    Stated(u64),
}

impl Key {
    /// Its number in the facts: the kind in the top byte.
    fn number(self) -> u64 {
        const KIND: u32 = 56;
        let (kind, number) = match self {
            Self::Invincible => (1, 0),
            Self::Frozen => (2, 0),
            Self::Spectating => (3, 0),
            Self::Carried => (4, 0),
            Self::Run(task) => (5, task),
            Self::Stated(id) => (6, id),
            Self::Attached => (7, 0),
            Self::Vehicle => (8, 0),
        };
        (kind << KIND) | (number & ((1 << KIND) - 1))
    }

    fn fact(self, effects: u32, on: bool) -> Fact {
        Fact::Holding {
            key: self.number(),
            effects,
            on,
            stated: matches!(self, Self::Stated(_)),
        }
    }
}

/// An exemption a resource or an admin gave.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stated {
    pub(crate) player: u64,
    pub(crate) what: What,
    /// The resource; none for an admin on the console.
    pub(crate) resource: Option<String>,
    /// When it ends by itself.
    pub(crate) until: Option<Instant>,
}

/// A player's id, and what the anti-cheat is told about them.
pub(crate) type About = (u64, Fact);

#[derive(Default)]
pub(crate) struct Holds {
    /// The effects of what goes on, by player.
    open: BTreeMap<(u64, Key), u32>,
    stated: BTreeMap<u64, Stated>,
    last: u64,
}

impl Holds {
    /// What `key` does to `player` now (`effects`; none at all: it is over): the fact when that
    /// is news.
    pub(crate) fn set(&mut self, player: u64, key: Key, effects: u32) -> Option<About> {
        let news = match effects {
            0 => {
                let before = self.open.remove(&(player, key))?;
                key.fact(before, false)
            }
            effects => {
                if self.open.insert((player, key), effects) == Some(effects) {
                    return None;
                }
                key.fact(effects, true)
            }
        };
        Some((player, news))
    }

    /// The players moved by another now, as `by` says it, are `moved` and no others.
    pub(crate) fn moved(&mut self, by: Key, moved: &BTreeSet<u64>) -> Vec<About> {
        let on = effect::MOVES | effect::VELOCITY | effect::COLLISION;
        self.whole(by, &moved.iter().map(|player| (*player, on)).collect())
    }

    /// `key` goes on for the players of `all`, each with its effects, and for no others.
    pub(crate) fn whole(&mut self, key: Key, all: &BTreeMap<u64, u32>) -> Vec<About> {
        let before: Vec<u64> = self
            .open
            .keys()
            .filter(|(player, open)| *open == key && !all.contains_key(player))
            .map(|(player, _)| *player)
            .collect();
        let over = before.into_iter().map(|player| (player, 0));
        over.chain(all.iter().map(|(player, effects)| (*player, *effects)))
            .filter_map(|(player, effects)| self.set(player, key, effects))
            .collect()
    }

    /// The effects `key` has now, by player.
    pub(crate) fn of(&self, key: Key) -> BTreeMap<u64, u32> {
        self.open
            .iter()
            .filter(|((_, open), _)| *open == key)
            .map(|((player, _), effects)| (*player, *effects))
            .collect()
    }

    /// A resource or an admin exempts a player: the exemption's number. None when whoever it is
    /// holds [`MAX_STATED`] already.
    pub(crate) fn state(&mut self, stated: Stated) -> Option<(u64, About)> {
        let same = |other: &&Stated| other.resource == stated.resource;
        if self.stated.values().filter(same).count() >= MAX_STATED {
            return None;
        }
        self.last += 1;
        let id = self.last;
        let (player, effects) = (stated.player, stated.what.effects());
        self.stated.insert(id, stated);
        self.open.insert((player, Key::Stated(id)), effects);
        Some((id, (player, Key::Stated(id).fact(effects, true))))
    }

    /// Ends exemption `id` of `resource`; none when it has no such one (any more).
    pub(crate) fn end(&mut self, id: u64, resource: Option<&str>) -> Option<About> {
        let player = self
            .stated
            .get(&id)
            .filter(|stated| stated.resource.as_deref() == resource)?
            .player;
        self.stated.remove(&id);
        self.set(player, Key::Stated(id), 0)
    }

    fn end_where(&mut self, over: impl Fn(&Stated) -> bool) -> Vec<About> {
        let ended: Vec<(u64, u64)> = self
            .stated
            .iter()
            .filter(|(_, stated)| over(stated))
            .map(|(id, stated)| (*id, stated.player))
            .collect();
        ended
            .into_iter()
            .filter_map(|(id, player)| {
                self.stated.remove(&id);
                self.set(player, Key::Stated(id), 0)
            })
            .collect()
    }

    /// Ends the exemptions whose time is over at `now`.
    pub(crate) fn expire(&mut self, now: Instant) -> Vec<About> {
        self.end_where(|stated| stated.until.is_some_and(|until| until <= now))
    }

    /// `resource` stopped: its exemptions end with it.
    pub(crate) fn resource_stopped(&mut self, resource: &str) -> Vec<About> {
        self.end_where(|stated| stated.resource.as_deref() == Some(resource))
    }

    /// `player` left for good: nothing goes on for them.
    pub(crate) fn left(&mut self, player: u64) {
        self.open.retain(|(who, _), _| *who != player);
        self.stated.retain(|_, stated| stated.player != player);
    }

    /// The exemptions of `player`, by number.
    pub(crate) fn stated(&self, player: u64) -> Vec<(u64, &Stated)> {
        let theirs = self.stated.iter().filter(|(_, s)| s.player == player);
        theirs.map(|(id, stated)| (*id, stated)).collect()
    }

    pub(crate) fn exemption(&self, id: u64) -> Option<&Stated> {
        self.stated.get(&id)
    }

    /// How many exemptions each resource (none: the admins) holds.
    pub(crate) fn counts(&self) -> BTreeMap<Option<&str>, usize> {
        let mut counts = BTreeMap::new();
        for stated in self.stated.values() {
            *counts.entry(stated.resource.as_deref()).or_default() += 1;
        }
        counts
    }

    /// Everything that goes on, for an anti-cheat that knows nothing yet.
    pub(crate) fn everything(&self) -> Vec<About> {
        self.open
            .iter()
            .map(|((player, key), effects)| (*player, key.fact(*effects, true)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn stated(player: u64, resource: Option<&str>, until: Option<Instant>) -> Stated {
        Stated {
            player,
            what: What::Flight,
            resource: resource.map(str::to_owned),
            until,
        }
    }

    fn is(about: &About, player: u64, begins: bool) -> bool {
        about.0 == player && matches!(about.1, Fact::Holding { on, .. } if on == begins)
    }

    #[test]
    fn only_news_is_told_and_all_of_it_again_to_a_new_listener() {
        let mut holds = Holds::default();
        let begun = holds.set(1, Key::Invincible, effect::INVINCIBLE).unwrap();
        assert!(is(&begun, 1, true));
        assert_eq!(holds.set(1, Key::Invincible, effect::INVINCIBLE), None);
        holds.set(1, Key::Run(9), effect::VELOCITY);
        assert_eq!(holds.everything().len(), 2);
        assert!(is(&holds.set(1, Key::Invincible, 0).unwrap(), 1, false));
        assert_eq!(holds.set(1, Key::Invincible, 0), None);
        assert_eq!(holds.everything().len(), 1);
    }

    #[test]
    fn who_is_carried_follows_the_whole_list() {
        let mut holds = Holds::default();
        assert_eq!(holds.moved(Key::Carried, &BTreeSet::from([2, 3])).len(), 2);
        let told = holds.moved(Key::Carried, &BTreeSet::from([3, 4]));
        assert_eq!(told.len(), 2);
        assert!(is(&told[0], 2, false) && is(&told[1], 4, true));
        assert!(
            holds
                .moved(Key::Carried, &BTreeSet::from([3, 4]))
                .is_empty()
        );
    }

    #[test]
    fn exemptions_end_by_hand_in_time_and_with_their_resource() {
        let start = Instant::now();
        let mut holds = Holds::default();
        let (first, begun) = holds.state(stated(1, Some("a"), None)).unwrap();
        assert!(is(&begun, 1, true));
        let soon = start + Duration::from_secs(5);
        holds.state(stated(1, Some("a"), Some(soon))).unwrap();
        holds.state(stated(2, Some("a"), None)).unwrap();
        let (admin, _) = holds.state(stated(2, None, None)).unwrap();
        assert_eq!(holds.stated(1).len(), 2);
        assert_eq!(holds.counts(), BTreeMap::from([(None, 1), (Some("a"), 3)]));

        assert_eq!(holds.end(first, Some("b")), None, "another resource's");
        assert!(is(&holds.end(first, Some("a")).unwrap(), 1, false));
        assert_eq!(holds.end(first, Some("a")), None);
        assert!(holds.expire(start).is_empty());
        assert!(is(&holds.expire(soon)[0], 1, false));
        assert!(is(&holds.resource_stopped("a")[0], 2, false));
        assert!(holds.exemption(admin).is_some());
        holds.left(2);
        assert!(holds.everything().is_empty() && holds.counts().is_empty());
    }

    #[test]
    fn a_resource_holds_so_many_and_no_more() {
        let mut holds = Holds::default();
        for _ in 0..MAX_STATED {
            assert!(holds.state(stated(1, Some("a"), None)).is_some());
        }
        assert_eq!(holds.state(stated(1, Some("a"), None)), None);
        assert!(holds.state(stated(1, Some("b"), None)).is_some());
    }

    #[test]
    fn every_word_reads_back_and_keys_are_their_own() {
        for (word, (what, own)) in What::WORDS.iter().zip(What::ALL) {
            assert_eq!((*word, What::named(word)), (own, Some(what)));
            assert_eq!(what.word(), *word);
            assert_ne!(what.effects(), 0);
        }
        assert_eq!(What::named("fly"), None);
        let keys = [
            Key::Invincible,
            Key::Frozen,
            Key::Spectating,
            Key::Carried,
            Key::Attached,
            Key::Vehicle,
            Key::Run(1),
            Key::Stated(1),
        ];
        let numbers: BTreeSet<u64> = keys.map(Key::number).into();
        assert_eq!(numbers.len(), keys.len());
    }
}
