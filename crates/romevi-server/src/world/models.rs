// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server knows of models: their size and bones (`romevi_session::model`). The server has
//! no game files, so the first time a script asks about a model one player's game is asked, and its
//! answer is kept until the server stops: the files are the same in every game.
//!
//! A changed game could answer anything, so a second game is asked too, and a third when the two
//! differ; what most of them say counts. The first answer is used meanwhile.
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use romevi_session::model::{Bone, Facts};

/// How long a game has to answer (it gives the model ten seconds to load) before another is asked.
const ANSWERS_WITHIN: Duration = Duration::from_secs(15);
/// How many answers settle a model that they agree on, and the most asked for.
const AGREED: usize = 2;
const MOST_ANSWERS: usize = 3;
/// The most models known or asked for: a script that invents keys asks no more.
const MOST_MODELS: usize = 4096;
/// The most models one game is asked for at a time.
const AT_ONCE: usize = 4;

/// Whether a model is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Known {
    Yes,
    /// The games have no such model.
    NoSuchModel,
    /// A game is asked, or will be once one is here.
    Asked,
}

/// One model: the answers so far, by player, and who is asked now.
#[derive(Debug, Default)]
struct Entry {
    answers: Vec<(u64, Facts)>,
    asked: Option<(u64, Instant)>,
    /// Players whose game did not answer in time.
    silent: Vec<u64>,
}

impl Entry {
    /// How many games gave this answer.
    fn votes(&self, facts: &Facts) -> usize {
        self.answers
            .iter()
            .filter(|(_, given)| given == facts)
            .count()
    }

    /// The answer most games gave, the earliest of equals.
    fn best(&self) -> Option<&Facts> {
        self.answers
            .iter()
            .map(|(_, facts)| facts)
            .rev()
            .max_by_key(|facts| self.votes(facts))
    }

    /// Whether another game's answer is wanted.
    fn open(&self) -> bool {
        let agreed = self.best().is_some_and(|best| self.votes(best) >= AGREED);
        !agreed && self.answers.len() < MOST_ANSWERS
    }

    /// Whether `player`'s game may be asked: it did not answer, nor let it pass.
    fn may_ask(&self, player: u64) -> bool {
        !self.silent.contains(&player) && self.answers.iter().all(|(from, _)| *from != player)
    }
}

/// The models, by key.
#[derive(Debug, Default)]
pub(crate) struct Models {
    entries: BTreeMap<u64, Entry>,
    /// Those that want an answer, the longest waiting first.
    waiting: VecDeque<u64>,
}

impl Models {
    /// Whether `model` is known; asked for from now on when it is not.
    pub(crate) fn ask(&mut self, model: u64) -> Known {
        if let Some(entry) = self.entries.get(&model) {
            return match entry.best() {
                Some(facts) if facts.size.is_some() => Known::Yes,
                Some(_) => Known::NoSuchModel,
                None => Known::Asked,
            };
        }
        if self.entries.len() < MOST_MODELS {
            self.entries.insert(model, Entry::default());
            self.waiting.push_back(model);
        }
        Known::Asked
    }

    /// What `model` is, once a game said it.
    pub(crate) fn get(&self, model: u64) -> Option<&Facts> {
        self.entries.get(&model)?.best()
    }

    /// A bone of `model` by its name, whatever its case, and its place in the list.
    pub(crate) fn bone(&self, model: u64, name: &str) -> Option<(usize, &Bone)> {
        let mut bones = self.get(model)?.bones.iter().enumerate();
        bones.find(|(_, bone)| bone.0.eq_ignore_ascii_case(name))
    }

    /// Who to ask for what now, of the players `games` in the world.
    pub(crate) fn due(&mut self, now: Instant, games: &[u64]) -> Vec<(u64, u64)> {
        if self.waiting.is_empty() {
            return Vec::new();
        }
        let Self { entries, waiting } = self;
        waiting.retain(|model| entries.get(model).is_some_and(Entry::open));
        let mut busy: BTreeMap<u64, usize> = BTreeMap::new();
        for entry in entries.values_mut() {
            let late = entry
                .asked
                .take_if(|(_, since)| now.saturating_duration_since(*since) >= ANSWERS_WITHIN);
            entry.silent.extend(late.map(|(player, _)| player));
            if let Some((player, _)) = entry.asked {
                *busy.entry(player).or_default() += 1;
            }
        }
        let mut asks = Vec::new();
        for model in waiting.iter() {
            let Some(entry) = entries.get_mut(model).filter(|entry| entry.asked.is_none()) else {
                continue;
            };
            let free = games
                .iter()
                .copied()
                .filter(|player| entry.may_ask(*player))
                .map(|player| (busy.get(&player).copied().unwrap_or(0), player))
                .filter(|(asked, _)| *asked < AT_ONCE)
                .min();
            if let Some((_, player)) = free {
                entry.asked = Some((player, now));
                *busy.entry(player).or_default() += 1;
                asks.push((player, *model));
            }
        }
        asks
    }

    /// `player`'s game says what a model is: taken only when it was asked, once, and when it can
    /// be a model.
    pub(crate) fn told(&mut self, player: u64, facts: Facts) -> bool {
        let Some(entry) = self
            .entries
            .get_mut(&facts.model)
            .filter(|entry| entry.asked.is_some_and(|(asked, _)| asked == player))
        else {
            return false;
        };
        entry.asked = None;
        if !facts.valid() {
            entry.silent.push(player);
            return false;
        }
        entry.answers.push((player, facts));
        true
    }

    /// `player` left: what they were asked is asked of another.
    pub(crate) fn left(&mut self, player: u64) {
        for entry in self.entries.values_mut() {
            entry.asked.take_if(|(asked, _)| *asked == player);
            entry.silent.retain(|silent| *silent != player);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAR: u64 = 7;

    fn car(length: f32) -> Facts {
        Facts {
            model: CAR,
            size: Some([[-1.0, -length, 0.0], [1.0, length, 1.0]]),
            bones: vec![Bone("Boot".into(), -1, [0.0, -length, 0.5], [0.0; 3])],
        }
    }

    #[test]
    fn a_model_is_asked_of_one_game_then_a_second_and_kept() {
        let (mut models, now) = (Models::default(), Instant::now());
        assert_eq!(models.ask(CAR), Known::Asked);
        assert!(models.due(now, &[]).is_empty());
        assert_eq!(models.due(now, &[1, 2]), [(1, CAR)]);
        // Asked already: not again, and nobody else's word counts.
        assert!(models.due(now, &[1, 2]).is_empty());
        assert!(!models.told(2, car(2.0)));
        assert!(models.told(1, car(2.0)));
        assert_eq!(models.ask(CAR), Known::Yes);
        assert_eq!(models.bone(CAR, "boot").unwrap().0, 0);
        assert_eq!(models.due(now, &[1, 2]), [(2, CAR)]);
        assert!(models.told(2, car(2.0)));
        assert!(models.due(now, &[1, 2, 3]).is_empty());
    }

    #[test]
    fn two_games_outvote_one_that_lies() {
        let (mut models, now) = (Models::default(), Instant::now());
        models.ask(CAR);
        for (player, length) in [(1, 500.0), (2, 2.0), (3, 2.0)] {
            assert_eq!(models.due(now, &[player]), [(player, CAR)]);
            assert!(models.told(player, car(length)));
        }
        assert_eq!(models.get(CAR), Some(&car(2.0)));
        assert!(models.due(now, &[4]).is_empty());
    }

    #[test]
    fn a_silent_game_a_broken_answer_and_a_leaving_player_give_way_to_another() {
        let (mut models, start) = (Models::default(), Instant::now());
        models.ask(CAR);
        assert_eq!(models.due(start, &[1]), [(1, CAR)]);
        let later = start + ANSWERS_WITHIN;
        assert!(models.due(later, &[1]).is_empty());
        assert_eq!(models.due(later, &[1, 2]), [(2, CAR)]);
        assert!(!models.told(2, car(f32::NAN)));
        assert_eq!(models.due(later, &[1, 2, 3]), [(3, CAR)]);
        models.left(3);
        assert_eq!(models.due(later, &[4]), [(4, CAR)]);
        // A key no game has.
        let none = Facts {
            model: CAR,
            size: None,
            bones: Vec::new(),
        };
        assert!(models.told(4, none));
        assert_eq!(models.ask(CAR), Known::NoSuchModel);
    }

    #[test]
    fn one_game_is_asked_for_a_few_at_a_time() {
        let (mut models, now) = (Models::default(), Instant::now());
        for model in 0..10 {
            models.ask(model);
        }
        assert_eq!(models.due(now, &[1]).len(), AT_ONCE);
        assert_eq!(models.due(now, &[1, 2]).len(), AT_ONCE);
        assert!(models.due(now, &[1, 2]).is_empty());
    }
}
