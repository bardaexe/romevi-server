// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The opening's words. English is built in; the launcher sends them in the player's language with
//! its answer about the overlay ([`set_words`]), as it does for the profile prompt. What it leaves
//! out stays English.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use crate::pages::social::{State, Why};

/// The longest of the launcher's words taken, in bytes: more would not fit their place.
const MAX_WORDS: usize = 400;

/// Where the key's sign goes in [`Words::cancel`].
const KEY: &str = "{key}";
/// What the sign of the key that cancels says: as on the key itself, in every language.
pub(super) const CANCEL_KEY: &str = "Esc";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Words {
    title: String,
    /// What takes so long: the page, or the launcher.
    slow: String,
    waiting: String,
    /// How to cancel, with [`KEY`] in it.
    cancel: String,
    failed: String,
    late: String,
    ended: String,
    /// The two buttons.
    pub(super) again: String,
    pub(super) close: String,
    /// They read from right to left.
    pub(super) rtl: bool,
}

impl Default for Words {
    fn default() -> Self {
        Self {
            title: "Opening ROME VI".to_owned(),
            slow: "This is taking longer than usual. The game may still be preparing its shaders."
                .to_owned(),
            waiting: "Waiting for the ROME VI launcher to start.".to_owned(),
            cancel: "{key} to cancel".to_owned(),
            failed: "ROME VI did not open".to_owned(),
            late: "It took too long. The game may still be busy preparing its shaders. Try again \
                   in a moment."
                .to_owned(),
            ended: "The part of ROME VI that draws this page closed unexpectedly.".to_owned(),
            again: "Try again".to_owned(),
            close: "Close".to_owned(),
            rtl: false,
        }
    }
}

impl Words {
    /// The English ones, with those of `text` in their place.
    fn with(mut text: BTreeMap<String, String>, rtl: bool) -> Self {
        let mut words = Self {
            rtl,
            ..Self::default()
        };
        for (key, place) in [
            ("opening.title", &mut words.title),
            ("opening.slow", &mut words.slow),
            ("opening.waiting", &mut words.waiting),
            ("opening.cancel", &mut words.cancel),
            ("opening.failed", &mut words.failed),
            ("opening.late", &mut words.late),
            ("opening.ended", &mut words.ended),
            ("opening.again", &mut words.again),
            ("opening.close", &mut words.close),
        ] {
            if let Some(said) = text.remove(key)
                && !said.trim().is_empty()
                && said.len() <= MAX_WORDS
            {
                *place = said;
            }
        }
        words
    }

    /// The large line for `state`.
    pub(super) fn heading(&self, state: &State) -> &str {
        match state {
            State::Failed(_) => &self.failed,
            _ => &self.title,
        }
    }

    /// The small lines for `state`: what takes so long, or why it failed.
    pub(super) fn note(&self, state: &State) -> String {
        match state {
            State::Launcher => self.waiting.clone(),
            State::Host | State::Page => self.slow.clone(),
            State::Failed(Why::Late) => self.late.clone(),
            State::Failed(Why::Ended) => self.ended.clone(),
            State::Failed(Why::Said(why)) => sentence(why),
        }
    }

    /// What stands before and after the key's sign in the line on how to cancel.
    pub(super) fn cancel_parts(&self) -> (&str, &str) {
        let (before, after) = self.cancel.split_once(KEY).unwrap_or(("", &self.cancel));
        (before.trim(), after.trim())
    }
}

/// The launcher's reason, a part of a sentence, as a sentence of its own.
fn sentence(why: &str) -> String {
    let mut letters = why.trim().chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    let mut said: String = first.chain(letters).collect();
    if said.ends_with(|last: char| last.is_alphanumeric() || last == ')') {
        said.push('.');
    }
    said
}

static WORDS: Mutex<Option<Arc<Words>>> = Mutex::new(None);

/// The words now.
pub(super) fn words() -> Arc<Words> {
    let mut words = WORDS.lock().unwrap_or_else(PoisonError::into_inner);
    Arc::clone(words.get_or_insert_with(Arc::default))
}

/// The launcher's words in the player's language, by key, and whether they read from right to
/// left; what it leaves out is English.
pub(crate) fn set_words(text: BTreeMap<String, String>, rtl: bool) {
    let new = Words::with(text, rtl);
    let mut words = WORDS.lock().unwrap_or_else(PoisonError::into_inner);
    // The same ones again are no news: what was painted with them stays.
    if words.as_deref() != Some(&new) {
        *words = Some(Arc::new(new));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_launcher_leaves_out_stays_english() {
        let text = [
            ("opening.close", "Schlie\u{df}en"),
            ("opening.again", " "),
            ("opening.cancel", "Mit {key} abbrechen"),
            ("something.else", "?"),
        ];
        let text = text.map(|(key, said)| (key.to_owned(), said.to_owned()));
        let words = Words::with(text.into(), false);
        assert_eq!(words.close, "Schlie\u{df}en");
        assert_eq!(words.again, "Try again");
        assert_eq!(words.cancel_parts(), ("Mit", "abbrechen"));
        assert_eq!(Words::default().cancel_parts(), ("", "to cancel"));
    }

    #[test]
    fn a_reason_is_said_as_a_sentence() {
        let said = |why: &str| Words::default().note(&State::Failed(Why::Said(why.to_owned())));
        assert_eq!(said("its files are missing"), "Its files are missing.");
        assert_eq!(said("no room (2 MB)"), "No room (2 MB).");
        assert_eq!(said("Is it on?"), "Is it on?");
        assert_eq!(said(""), "");
    }
}
