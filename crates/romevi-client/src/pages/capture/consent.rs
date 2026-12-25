// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's consent to this server's captures, as plain state: what the launcher keeps,
//! what the player answered here, the prompt open and the captures waiting for it. No statics
//! and no clock: the time is passed in, and `super::prompt` carries the decisions out.
//!
//! A capture of a kind the launcher keeps as allowed goes ahead at once. Any other is asked of
//! the player, one prompt at a time; a kind refused, never to be asked again, is refused
//! without a prompt, and a kind refused or not answered in this session is not asked about
//! again until the game leaves the server. Nothing is allowed while the launcher keeps no
//! answers.

use std::collections::{BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use romevi_session::capture::{Kind, NOT_ALLOWED, NOT_ASKABLE};

/// A prompt's buttons take no answer for this long after it is shown: a click meant for what
/// was there before is not an answer.
pub(crate) const ARM_AFTER: Duration = Duration::from_millis(800);
/// A prompt not answered within this is taken as "not allowed" (and not kept).
pub(crate) const ASK_FOR: Duration = Duration::from_secs(60);
/// The most captures waiting for a prompt; past it, the newest is refused.
pub(crate) const MOST_WAITING: usize = 8;
/// The words of a capture refused because too many wait.
pub(crate) const TOO_MANY: &str = "too many captures were asked for at once";

/// What the launcher keeps for this server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    pub allowed: BTreeSet<Kind>,
    pub refused: BTreeSet<Kind>,
    pub never_ask: BTreeSet<Kind>,
}

/// How a capture is allowed: by an answer kept for the server, or only this once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grant {
    Kept,
    Once,
}

/// What becomes of a capture asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    Allowed(Grant),
    Refused(&'static str),
    /// It waits for the player (or the launcher's first answer); see [`Consent::decided`].
    Waiting,
}

/// The player's answer on the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Allow for this server (kept).
    Allow,
    /// Only this time: this capture, not kept.
    Once,
    /// Don't allow (kept as refused), and maybe never ask again.
    Refuse { never_ask: bool },
}

/// One capture asked for: its kind and the caller's id for it, the resource and its reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Want {
    pub kind: Kind,
    pub id: u64,
    pub resource: String,
    pub reason: String,
}

/// The prompt open: its random id, the capture it asks about and when it was shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Prompt {
    pub id: String,
    pub want: Want,
    pub shown: Instant,
}

/// An answer for the launcher to keep: the kind, whether it is allowed, and "never ask".
pub(crate) type ForLauncher = (Kind, bool, bool);

#[derive(Debug, Default)]
pub(crate) struct Consent {
    /// What the launcher keeps; none before its first answer.
    kept: Option<Kept>,
    /// The launcher keeps no answers (an older one): nothing is allowed.
    unkept: bool,
    /// Kinds refused or not answered in this session: not asked again until the game leaves.
    asked: BTreeSet<Kind>,
    waiting: VecDeque<Want>,
    open: Option<Prompt>,
    /// What was decided for captures that waited, for their callers.
    decided: Vec<(Want, Decision)>,
    /// Answers for the launcher, oldest first.
    answers: VecDeque<ForLauncher>,
}

impl Consent {
    /// The launcher's answers now. The kinds that were allowed and are no longer.
    pub(crate) fn heard(&mut self, kept: Kept) -> BTreeSet<Kind> {
        self.unkept = false;
        let before = self.kept.replace(kept).unwrap_or_default();
        let now = self.kept.clone().unwrap_or_default();
        let revoked = before.allowed.difference(&now.allowed).copied().collect();
        self.settle_waiting();
        revoked
    }

    /// The launcher keeps no answers: everything waiting is refused, and so is every capture.
    pub(crate) fn unkept(&mut self) {
        self.unkept = true;
        self.open = None;
        for want in std::mem::take(&mut self.waiting) {
            self.decided.push((want, Decision::Refused(NOT_ASKABLE)));
        }
    }

    /// Whether a capture of `kind` is allowed by an answer kept now (a recording of a kind no
    /// longer allowed ends).
    pub(crate) fn allows(&self, kind: Kind) -> bool {
        !self.unkept
            && self
                .kept
                .as_ref()
                .is_some_and(|kept| kept.allowed.contains(&kind))
    }

    /// A capture is asked for: what becomes of it now.
    pub(crate) fn want(&mut self, want: Want) -> Decision {
        match self.decide(want.kind) {
            Some(decision) => decision,
            None if self.waiting.len() >= MOST_WAITING => Decision::Refused(TOO_MANY),
            None => {
                self.waiting.push_back(want);
                Decision::Waiting
            }
        }
    }

    /// What can be decided for `kind` without asking the player; none when they must be asked.
    fn decide(&self, kind: Kind) -> Option<Decision> {
        if self.unkept {
            return Some(Decision::Refused(NOT_ASKABLE));
        }
        let kept = self.kept.as_ref()?;
        if kept.allowed.contains(&kind) {
            return Some(Decision::Allowed(Grant::Kept));
        }
        let refused = kept.never_ask.contains(&kind) || self.asked.contains(&kind);
        refused.then_some(Decision::Refused(NOT_ALLOWED))
    }

    /// Decide what waits and can be decided now (after the launcher's answer or the player's).
    fn settle_waiting(&mut self) {
        let waiting = std::mem::take(&mut self.waiting);
        for want in waiting {
            let open = self.open.as_ref().is_some_and(|prompt| prompt.want == want);
            match self.decide(want.kind) {
                Some(decision) if !open => self.decided.push((want, decision)),
                _ => self.waiting.push_back(want),
            }
        }
    }

    /// The capture to ask the player about now, given a fresh prompt id, when none is open and
    /// the launcher has answered.
    pub(crate) fn ask(&mut self, id: String, now: Instant) -> Option<Prompt> {
        if self.open.is_some() || self.kept.is_none() || self.unkept {
            return None;
        }
        let want = self.waiting.front()?.clone();
        let prompt = Prompt {
            id,
            want,
            shown: now,
        };
        self.open = Some(prompt.clone());
        Some(prompt)
    }

    /// The prompt open, if any.
    pub(crate) fn open(&self) -> Option<&Prompt> {
        self.open.as_ref()
    }

    /// The player's answer to prompt `id` at `now`: whether it was taken (not before
    /// [`ARM_AFTER`], only for the prompt open).
    pub(crate) fn answer(&mut self, id: &str, answer: Answer, now: Instant) -> bool {
        let Some(prompt) = self.open.as_ref().filter(|prompt| prompt.id == id) else {
            return false;
        };
        if now.saturating_duration_since(prompt.shown) < ARM_AFTER {
            return false;
        }
        let Some(prompt) = self.open.take() else {
            return false;
        };
        let kind = prompt.want.kind;
        self.waiting.retain(|want| *want != prompt.want);
        match answer {
            Answer::Allow => {
                let kept = self.kept.get_or_insert_with(Kept::default);
                kept.allowed.insert(kind);
                kept.refused.remove(&kind);
                kept.never_ask.remove(&kind);
                self.answers.push_back((kind, true, false));
                self.decided
                    .push((prompt.want, Decision::Allowed(Grant::Kept)));
            }
            Answer::Once => self
                .decided
                .push((prompt.want, Decision::Allowed(Grant::Once))),
            Answer::Refuse { never_ask } => {
                self.asked.insert(kind);
                self.answers.push_back((kind, false, never_ask));
                self.decided
                    .push((prompt.want, Decision::Refused(NOT_ALLOWED)));
            }
        }
        self.settle_waiting();
        true
    }

    /// A prompt open longer than [`ASK_FOR`] at `now` is taken as not allowed, not kept.
    /// Whether one was.
    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        let late = self
            .open
            .as_ref()
            .is_some_and(|prompt| now.saturating_duration_since(prompt.shown) >= ASK_FOR);
        if let Some(prompt) = self.open.take_if(|_| late) {
            self.asked.insert(prompt.want.kind);
            self.waiting.retain(|want| *want != prompt.want);
            self.decided
                .push((prompt.want, Decision::Refused(NOT_ALLOWED)));
            self.settle_waiting();
        }
        late
    }

    /// The prompt could not be shown: its capture is refused, not kept.
    pub(crate) fn not_shown(&mut self) {
        if let Some(prompt) = self.open.take() {
            self.waiting.retain(|want| *want != prompt.want);
            self.decided
                .push((prompt.want, Decision::Refused(NOT_ALLOWED)));
        }
    }

    /// What was decided for waiting captures of `kind`, taken.
    pub(crate) fn decided(&mut self, kind: Kind) -> Vec<(Want, Decision)> {
        let (mine, others) = std::mem::take(&mut self.decided)
            .into_iter()
            .partition(|(want, _)| want.kind == kind);
        self.decided = others;
        mine
    }

    /// The next answer for the launcher, taken.
    pub(crate) fn next_answer(&mut self) -> Option<ForLauncher> {
        self.answers.pop_front()
    }

    /// Whether anything of this server's is held: answers, a prompt, captures waiting.
    pub(crate) fn holds(&self) -> bool {
        self.kept.is_some()
            || self.open.is_some()
            || !self.waiting.is_empty()
            || !self.decided.is_empty()
            || !self.answers.is_empty()
    }
}

#[cfg(test)]
#[path = "consent_tests.rs"]
mod tests;
