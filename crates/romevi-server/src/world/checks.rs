// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a rule does with a game's report outside its bounds: nothing, a line in the log, or a
//! refusal ([`Check`], the owner's setting of each rule), and what it found ([`Finding`]).
//!
//! A rule whose bound an honest game on a bad connection might cross starts in [`Check::Log`]:
//! the report is taken as before and the log says what would have been refused.
use std::collections::BTreeMap;
use std::fmt;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

use crate::config::{Takes, choice};

/// One line in the log a player and rule in this time; the findings between are counted.
pub(crate) const SAID_EVERY: Duration = Duration::from_secs(10);

/// What a rule does with a report outside its bounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Check {
    /// Not checked.
    Off,
    /// Taken, and logged as one the rule would refuse.
    #[default]
    Log,
    /// Refused, and logged.
    Refuse,
}

impl Check {
    /// The words of a rule's setting.
    pub(crate) const WORDS: &'static [&'static str] = &["off", "log", "refuse"];
    /// What a rule's setting takes.
    pub(crate) const TAKES: Takes = Takes::Choice(Self::WORDS);

    /// The setting's word; none for one it does not take.
    pub(crate) fn parse(word: &str) -> Option<Self> {
        match choice(Self::WORDS, word)? {
            "off" => Some(Self::Off),
            "log" => Some(Self::Log),
            _ => Some(Self::Refuse),
        }
    }
}

/// A report outside a rule's bounds, as the log says it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Finding {
    pub(crate) player: PlayerId,
    /// The rule's setting.
    pub(crate) rule: &'static str,
    /// Whether the report was refused; otherwise it was taken.
    pub(crate) refused: bool,
    /// What was outside the bounds.
    pub(crate) detail: String,
    /// Findings of the same player and rule since the last line that got none.
    pub(crate) unsaid: u32,
}

impl fmt::Display for Finding {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (player, rule) = (self.player.get(), self.rule);
        write!(out, "player {player}: {} ({rule}: ", self.detail)?;
        out.write_str(if self.refused {
            "refused"
        } else {
            "taken, would be refused"
        })?;
        if self.unsaid > 0 {
            write!(out, "; {} more since the last line", self.unsaid)?;
        }
        out.write_str(")")
    }
}

/// When each player's findings were last said, by rule.
#[derive(Debug, Default)]
pub(crate) struct Findings(BTreeMap<(PlayerId, &'static str), Said>);

/// The last line of one player and rule, and how many findings got none since.
#[derive(Clone, Copy, Debug)]
struct Said {
    at: Instant,
    unsaid: u32,
}

impl Findings {
    /// `player`'s report was outside `rule`'s bounds at `now`, and is `refused` or taken: the
    /// finding to log, at most one every [`SAID_EVERY`].
    pub(crate) fn note(
        &mut self,
        player: PlayerId,
        rule: &'static str,
        refused: bool,
        detail: impl FnOnce() -> String,
        now: Instant,
    ) -> Option<Finding> {
        let recent = |said: &Said| now.saturating_duration_since(said.at) < SAID_EVERY;
        let unsaid = match self.0.get_mut(&(player, rule)) {
            Some(said) if recent(said) => {
                said.unsaid = said.unsaid.saturating_add(1);
                return None;
            }
            Some(said) => said.unsaid,
            None => 0,
        };
        // Those with nothing left to say go, players who left among them.
        self.0.retain(|_, said| recent(said) || said.unsaid > 0);
        self.0.insert((player, rule), Said { at: now, unsaid: 0 });
        Some(Finding {
            player,
            rule,
            refused,
            detail: detail(),
            unsaid,
        })
    }

    /// `player` left: nothing of theirs is kept.
    pub(crate) fn forget(&mut self, player: PlayerId) {
        self.0.retain(|(whose, _), _| *whose != player);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: &str = "some_check";

    #[test]
    fn a_check_is_one_of_its_words() {
        assert_eq!(Check::parse(" Off "), Some(Check::Off));
        assert_eq!(Check::parse("log"), Some(Check::Log));
        assert_eq!(Check::parse("REFUSE"), Some(Check::Refuse));
        assert_eq!(
            Check::parse("no"),
            Some(Check::Off),
            "a switch's word for off"
        );
        assert_eq!(Check::parse("on"), None);
        assert_eq!(Check::parse(""), None);
        assert_eq!(Check::default(), Check::Log);
    }

    #[test]
    fn a_player_and_rule_get_one_line_in_a_while_and_the_rest_are_counted() {
        let start = Instant::now();
        let (one, two) = (PlayerId::new(1), PlayerId::new(2));
        let mut findings = Findings::default();
        let first = findings.note(one, RULE, false, || "too far".into(), start);
        assert_eq!(
            first.unwrap().to_string(),
            "player 1: too far (some_check: taken, would be refused)"
        );
        for _ in 0..3 {
            let again = findings.note(one, RULE, false, || unreachable!(), start);
            assert_eq!(again, None);
        }
        // Another player's and another rule's are their own.
        assert!(findings.note(two, RULE, true, String::new, start).is_some());
        assert!(
            findings
                .note(one, "other", true, String::new, start)
                .is_some()
        );
        let later = start + SAID_EVERY;
        let next = findings.note(one, RULE, true, || "too far".into(), later);
        assert_eq!(
            next.unwrap().to_string(),
            "player 1: too far (some_check: refused; 3 more since the last line)"
        );
        findings.forget(one);
        assert!(findings.0.keys().all(|(player, _)| *player != one));
    }
}
