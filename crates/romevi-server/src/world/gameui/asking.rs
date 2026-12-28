// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether an option with a `canInteract` is for a player: the resource is asked, and its last
//! answer counts. It is asked when the player comes near, again every [`ASK_EVERY`] while they
//! are, and once more right before the option is used (the host does that with
//! [`Registry::answer`]). Without an answer the option is hidden, so a slow or failing function
//! only hides it.
//!
//! The registry puts questions down; the host asks as many as its time allows, those never
//! answered first and then the longest unasked, so a crowd makes the answers older, never the
//! server slower.
use std::time::{Duration, Instant};

use super::faces::Whom;
use super::interactions::Entry;
use super::registry::Registry;
use super::view::PlayerView;
use super::{ASK_AHEAD, ASK_EVERY, ASK_FAILED_EVERY, ASK_MODELS_EVERY};

/// The most questions one step puts down.
const MOST_QUESTIONS: usize = 512;

/// An interaction, which of its things, and an option of it.
pub(crate) type AskKey = (u32, Whom, u32);

/// What a resource last said of an option for a player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Answer {
    /// None: never asked yet.
    at: Option<Instant>,
    allowed: bool,
    failed: bool,
}

/// One question for a resource.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Question {
    pub resource: String,
    pub player: u64,
    pub key: AskKey,
    /// The option's id, for the log.
    pub name: String,
    /// Where it is used, when that is what is asked.
    pub place: Option<[f32; 3]>,
    /// Whether the log was told already that this option's function fails.
    pub told: bool,
}

impl Registry {
    /// The options of an interaction open to a player who is `far` from it (none: a model's
    /// object, whose place only the game knows). Those to be asked about are added to `asked`.
    pub(super) fn open_options(
        &self,
        (id, entry, whom): (u32, &Entry, Whom),
        (player, seen): (u64, &PlayerView),
        far: Option<f32>,
        asked: &mut Vec<AskKey>,
    ) -> Vec<u32> {
        let mut open = Vec::new();
        for option in &entry.spec.options {
            if !option.offered_to(player, seen) {
                continue;
            }
            if !option.asks {
                open.push(option.key);
                continue;
            }
            if far.is_some_and(|far| far > option.radius + ASK_AHEAD) {
                continue;
            }
            let key = (id, whom, option.key);
            asked.push(key);
            if self.answered_yes(player, &key) {
                open.push(option.key);
            }
        }
        open
    }

    fn answered_yes(&self, player: u64, key: &AskKey) -> bool {
        self.players
            .get(&player)
            .and_then(|state| state.answers.get(key))
            .is_some_and(|answer| answer.allowed)
    }

    /// `near` are the options `player` is near enough to be asked about: the due ones are put
    /// down, and answers about others forgotten.
    pub(super) fn ask_for(&mut self, player: u64, now: Instant, near: &[AskKey]) {
        let state = self.players.entry(player).or_default();
        let answers = std::mem::take(&mut state.answers);
        for key in near {
            let answer = answers.get(key).copied().unwrap_or(Answer {
                at: None,
                allowed: false,
                failed: false,
            });
            state.answers.insert(*key, answer);
            let every = match (answer.failed, key.1, self.interactions.get(&key.0)) {
                (true, ..) => ASK_FAILED_EVERY,
                (false, Whom::Own, Some(entry)) if entry.spec.on.looks_at_entities() => {
                    ASK_MODELS_EVERY
                }
                _ => ASK_EVERY,
            };
            let due = answer
                .at
                .is_none_or(|at| now.saturating_duration_since(at) >= every);
            if due {
                self.due.push((answer.at, player, *key));
            }
        }
    }

    /// The questions to ask now, the most urgent first. Those not answered come again.
    pub(crate) fn take_questions(&mut self) -> Vec<Question> {
        let mut due = std::mem::take(&mut self.due);
        due.sort_by_key(|(at, ..)| *at);
        due.truncate(MOST_QUESTIONS);
        due.into_iter()
            .filter_map(|(_, player, key)| self.question(player, key, None))
            .collect()
    }

    /// The question whether `player` may use `key`'s option, `place` when they are about to.
    pub(crate) fn question(
        &self,
        player: u64,
        key: AskKey,
        place: Option<[f32; 3]>,
    ) -> Option<Question> {
        let entry = self.interactions.get(&key.0)?;
        Some(Question {
            resource: entry.resource.clone(),
            player,
            key,
            name: entry.spec.option(key.2)?.name.clone(),
            place,
            told: entry.failed.contains(&key.2),
        })
    }

    /// What the resource said: yes or no, or none when its function failed.
    pub(crate) fn answer(&mut self, player: u64, key: AskKey, said: Option<bool>, now: Instant) {
        if said.is_none()
            && let Some(entry) = self.interactions.get_mut(&key.0)
        {
            entry.failed.insert(key.2);
        }
        if let Some(state) = self.players.get_mut(&player) {
            state.answers.insert(
                key,
                Answer {
                    at: Some(now),
                    allowed: said == Some(true),
                    failed: said.is_none(),
                },
            );
        }
    }

    /// Ask again about interaction `id` of `resource`, for one player or everyone, at the next
    /// step: what the answers hang on changed. `option`: about this one only, whose function is
    /// another now.
    pub(crate) fn ask_again(
        &mut self,
        resource: &str,
        id: u32,
        player: Option<u64>,
        option: Option<u32>,
    ) -> bool {
        let Some(entry) = self
            .interactions
            .get_mut(&id)
            .filter(|entry| entry.resource == resource)
        else {
            return false;
        };
        if let Some(option) = option {
            entry.failed.remove(&option);
        }
        for (who, state) in &mut self.players {
            if player.is_some_and(|player| player != *who) {
                continue;
            }
            for (key, answer) in &mut state.answers {
                if key.0 == id && option.is_none_or(|option| option == key.2) {
                    answer.at = None;
                }
            }
        }
        true
    }
}

/// The time the questions of one step may take: what is left waits for the next.
pub(crate) const ASK_TIME: Duration = Duration::from_millis(2);
