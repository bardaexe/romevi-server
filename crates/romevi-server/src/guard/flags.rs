// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server holds against each player, one flag a category: made from the signals about
//! them, whoever made those. No signal is judged here; this only adds them up.
//!
//! A flag belongs to the account, across its visits. It fades with the time its player spends on
//! the server, not with the calendar; one that is confirmed stays until it is cleared.
use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use romevi_guard_api::Signal;
use romevi_guard_api::signal::{Category, Level, Source};

/// Two sources that say the same within this many milliseconds count as one surer statement.
const TOGETHER_MS: u64 = 10 * 60 * 1000;
/// The time played after which a watch, and a suspicion, are forgotten.
const WATCH_FADES: Duration = Duration::from_secs(24 * 60 * 60);
const SUSPECT_FADES: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// The last signals whose ids are kept for each player: one of them again is the same one.
const REMEMBERED: usize = 256;

/// How a player stands in one category, the least first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum State {
    Clean,
    Watch,
    Suspect,
    Confirmed,
}

impl State {
    pub(crate) const ALL: [Self; 4] = [Self::Clean, Self::Watch, Self::Suspect, Self::Confirmed];

    /// The word scripts and the console read.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Watch => "watch",
            Self::Suspect => "suspect",
            Self::Confirmed => "confirmed",
        }
    }

    pub(crate) fn named(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.word() == word)
    }

    /// The state a signal of `level` leads to.
    fn from(level: Level) -> Self {
        match level {
            Level::Note => Self::Clean,
            Level::Suspicion => Self::Watch,
            Level::Strong => Self::Suspect,
            Level::Proof => Self::Confirmed,
        }
    }

    /// The time played after which it is forgotten; none for one that stays.
    fn fades(self) -> Option<Duration> {
        match self {
            Self::Clean | Self::Watch => Some(WATCH_FADES),
            Self::Suspect => Some(SUSPECT_FADES),
            Self::Confirmed => None,
        }
    }
}

/// The word of a category, in scripts, settings and on the console.
pub(crate) fn category_word(category: Category) -> &'static str {
    match category {
        Category::Movement => "movement",
        Category::Combat => "combat",
        Category::Entity => "entity",
        Category::Economy => "economy",
        Category::Protocol => "protocol",
        Category::Integrity => "integrity",
        Category::Environment => "environment",
        Category::Resource => "resource",
    }
}

pub(crate) fn category_named(word: &str) -> Option<Category> {
    let all = Category::ALL.iter().copied();
    all.into_iter()
        .find(|category| category_word(*category) == word)
}

/// Whose flags they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Who {
    /// A profile on this server: kept across visits.
    Account(u64),
    /// A seat without one (a development server's): gone with the seat.
    Seat(u64),
}

/// One flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Flag {
    pub(crate) state: State,
    /// The signals that made it, and when the first and the last of them were (Unix ms).
    pub(crate) count: u32,
    pub(crate) first_at: u64,
    pub(crate) last_at: u64,
    /// The time still to be played until it is forgotten; none while it stays.
    pub(crate) fades_in: Option<Duration>,
}

/// What a signal did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Taken {
    pub(crate) flag: Flag,
    /// The flag's state is higher than before.
    pub(crate) rose: bool,
    /// The signal alone leads to the state the flag has, whether it had it before or not.
    pub(crate) again: bool,
}

/// When each side last had a suspicion that counted for itself alone.
#[derive(Clone, Copy, Default)]
struct Alone {
    server: Option<u64>,
    player: Option<u64>,
}

#[derive(Default)]
struct Held {
    flags: BTreeMap<Category, Flag>,
    alone: BTreeMap<Category, Alone>,
    seen: VecDeque<[u8; 16]>,
}

/// Every player's flags.
#[derive(Default)]
pub(crate) struct Flags(BTreeMap<Who, Held>);

impl Flags {
    /// A flag as the store kept it.
    pub(crate) fn restore(&mut self, who: Who, category: Category, flag: Flag) {
        let held = self.0.entry(who).or_default();
        held.flags.insert(category, flag);
    }

    /// Takes `signal` about `who`, at most as sure as `cap`: what it did; none for one taken
    /// before, and for one that raises nothing.
    pub(crate) fn take(&mut self, who: Who, signal: &Signal, cap: Level) -> Option<Taken> {
        let held = self.0.entry(who).or_default();
        if held.seen.contains(&signal.id) {
            return None;
        }
        held.seen.push_back(signal.id);
        if held.seen.len() > REMEMBERED {
            held.seen.pop_front();
        }
        let level = held.together(signal, signal.level.min(cap));
        let led = State::from(level);
        if led == State::Clean {
            return None;
        }
        let before = held.flags.get(&signal.category).copied();
        let was = before.map_or(State::Clean, |flag| flag.state);
        let state = was.max(led);
        let flag = Flag {
            state,
            count: before.map_or(0, |flag| flag.count).saturating_add(1),
            first_at: before.map_or(signal.at, |flag| flag.first_at),
            last_at: signal.at,
            fades_in: state.fades(),
        };
        held.flags.insert(signal.category, flag);
        Some(Taken {
            flag,
            rose: state > was,
            again: led == state,
        })
    }

    /// `who` played for `time`: the categories whose flags are forgotten now.
    pub(crate) fn played(&mut self, who: Who, time: Duration) -> Vec<Category> {
        let Some(held) = self.0.get_mut(&who) else {
            return Vec::new();
        };
        let mut gone = Vec::new();
        held.flags.retain(|category, flag| {
            let Some(left) = flag.fades_in else {
                return true;
            };
            let left = left.saturating_sub(time);
            flag.fades_in = Some(left);
            if left.is_zero() {
                gone.push(*category);
            }
            !left.is_zero()
        });
        gone
    }

    /// The flags of `who`, by category; none when they are clean.
    pub(crate) fn of(&self, who: Who) -> Vec<(Category, Flag)> {
        self.0.get(&who).map_or_else(Vec::new, |held| {
            held.flags.iter().map(|(c, f)| (*c, *f)).collect()
        })
    }

    /// Everyone who has a flag.
    pub(crate) fn everyone(&self) -> Vec<(Who, Category, Flag)> {
        self.0
            .iter()
            .flat_map(|(who, held)| held.flags.iter().map(|(c, f)| (*who, *c, *f)))
            .collect()
    }

    /// Forgets the flag of `who` in `category`, or all of theirs: the categories that had one.
    pub(crate) fn clear(&mut self, who: Who, category: Option<Category>) -> Vec<Category> {
        let Some(held) = self.0.get_mut(&who) else {
            return Vec::new();
        };
        let cleared: Vec<Category> = held
            .flags
            .keys()
            .copied()
            .filter(|kept| category.is_none_or(|category| category == *kept))
            .collect();
        for category in &cleared {
            held.flags.remove(category);
            held.alone.remove(category);
        }
        cleared
    }

    /// A seat without an account is gone.
    pub(crate) fn forget_seat(&mut self, seat: u64) {
        self.0.remove(&Who::Seat(seat));
    }
}

impl Held {
    /// The level `signal` counts for: a suspicion of the server's side and one of the player's
    /// own PC, close together and in one category, make one strong statement. Two of the same
    /// side never do.
    fn together(&mut self, signal: &Signal, level: Level) -> Level {
        if level != Level::Suspicion {
            return level;
        }
        let alone = self.alone.entry(signal.category).or_default();
        let (mine, other) = match signal.source {
            Source::ServerRule | Source::ServerDetector => (&mut alone.server, alone.player),
            Source::Client | Source::Launcher => (&mut alone.player, alone.server),
            Source::Resource | Source::Admin | Source::Portal => return level,
        };
        *mine = Some(signal.at);
        match other {
            Some(at) if signal.at.abs_diff(at) <= TOGETHER_MS => Level::Strong,
            _ => level,
        }
    }
}

#[cfg(test)]
mod tests;
