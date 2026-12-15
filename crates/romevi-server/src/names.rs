// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! In-game names: what a player may call themself, and the default made from
//! their portal nickname.
//!
//! A name is 1 to 20 letters, digits, `-` or `_` (the same rule the wire
//! format checks, `romevi_session::validate_name`). Names are unique without
//! regard to case. A name is refused when it contains a blocked word, also
//! when written with digits for letters (`4` for `a`) or split by `-`/`_`.
//! The list here is a small default; server.cfg's `add_blocked_name <word>` lines add
//! more.

use std::fmt;

pub const MAX_LEN: usize = 20;

/// Why a name was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    /// Empty or longer than [`MAX_LEN`].
    Length,
    /// A character other than a letter, digit, `-` or `_`.
    Characters,
    /// Contains a blocked word.
    Blocked,
    /// Another player has it.
    Taken,
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Length => "a name is 1 to 20 characters",
            Self::Characters => "a name may only have letters, digits, - and _",
            Self::Blocked => "that name is not allowed",
            Self::Taken => "another player has that name",
        })
    }
}

impl std::error::Error for NameError {}

/// The default blocked words. Kept short and generic; the owner's file adds
/// the rest.
const BLOCKED: &[&str] = &[
    "fuck",
    "shit",
    "cunt",
    "bitch",
    "whore",
    "slut",
    "nigg",
    "fag",
    "retard",
    "rape",
    "nazi",
    "hitler",
    "admin",
    "moderator",
    "romevi",
    "rockstar",
];

/// The blocked-word list in force.
#[derive(Clone, Debug)]
pub struct Rules {
    blocked: Vec<String>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            blocked: BLOCKED.iter().map(|w| (*w).to_owned()).collect(),
        }
    }
}

impl Rules {
    /// The defaults plus `text`'s words, one per line (`#` starts a comment).
    pub fn with_words(mut self, text: &str) -> Self {
        for line in text.lines() {
            let word = folded(line.split('#').next().unwrap_or_default().trim());
            if !word.is_empty() && !self.blocked.contains(&word) {
                self.blocked.push(word);
            }
        }
        self
    }

    /// Whether `name` may be used (not whether it is free).
    pub fn check(&self, name: &str) -> Result<(), NameError> {
        if name.is_empty() || name.chars().count() > MAX_LEN {
            return Err(NameError::Length);
        }
        if !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(NameError::Characters);
        }
        let plain = folded(name);
        if self
            .blocked
            .iter()
            .any(|word| plain.contains(word.as_str()))
        {
            return Err(NameError::Blocked);
        }
        Ok(())
    }

    /// A name made from a display name (the portal nickname): allowed characters only,
    /// spaces as `_`, cut to fit; `Player` when nothing usable is left or
    /// the result is blocked.
    pub fn default_name(&self, display: &str) -> String {
        let mut name: String = display
            .chars()
            .filter_map(|c| match c {
                c if c.is_ascii_alphanumeric() || c == '-' || c == '_' => Some(c),
                ' ' | '.' => Some('_'),
                _ => None,
            })
            .take(MAX_LEN)
            .collect();
        name = name.trim_matches(|c| c == '_' || c == '-').to_owned();
        if self.check(&name).is_ok() {
            name
        } else {
            "Player".to_owned()
        }
    }
}

/// The key two names clash on: lower case.
pub fn key(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// `name` with a number on the end, still within [`MAX_LEN`]: the `n`th
/// try at a free name.
pub fn numbered(name: &str, n: u32) -> String {
    let suffix = n.to_string();
    let keep = MAX_LEN.saturating_sub(suffix.len());
    let mut out: String = name.chars().take(keep).collect();
    out.push_str(&suffix);
    out
}

/// Lower case, digits read as the letters they stand for, `-`/`_` dropped.
fn folded(text: &str) -> String {
    text.chars()
        .filter(|c| *c != '-' && *c != '_' && *c != ' ')
        .map(|c| match c.to_ascii_lowercase() {
            '0' => 'o',
            '1' | '!' => 'i',
            '3' => 'e',
            '4' | '@' => 'a',
            '5' | '$' => 's',
            '7' => 't',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_wire_rule() {
        let rules = Rules::default();
        assert_eq!(rules.check("Jesse_99"), Ok(()));
        assert_eq!(rules.check(""), Err(NameError::Length));
        assert_eq!(rules.check(&"a".repeat(21)), Err(NameError::Length));
        assert_eq!(rules.check("two words"), Err(NameError::Characters));
        assert_eq!(rules.check("ä"), Err(NameError::Characters));
    }

    #[test]
    fn blocked_words_are_found_in_disguise() {
        let rules = Rules::default();
        assert_eq!(rules.check("ShitLord"), Err(NameError::Blocked));
        assert_eq!(rules.check("sh1t"), Err(NameError::Blocked));
        assert_eq!(rules.check("s-h-i-t"), Err(NameError::Blocked));
        assert_eq!(rules.check("Admin"), Err(NameError::Blocked));
        assert_eq!(
            rules.check("Scunthorpe_no"),
            Err(NameError::Blocked),
            "substring matching is strict on purpose"
        );
        let more = Rules::default().with_words("# extra\nbadword\n");
        assert_eq!(more.check("xBADWORDx"), Err(NameError::Blocked));
    }

    #[test]
    fn a_display_name_becomes_a_usable_default() {
        let rules = Rules::default();
        assert_eq!(rules.default_name("Autumn Leaf"), "Autumn_Leaf");
        assert_eq!(rules.default_name("✨✨"), "Player");
        assert_eq!(
            rules.default_name("a.very.long.display.name.indeed"),
            "a_very_long_display"
        );
        assert_eq!(rules.default_name("fuck"), "Player");
    }

    #[test]
    fn numbered_names_stay_within_the_limit() {
        assert_eq!(numbered("Jesse", 2), "Jesse2");
        assert_eq!(numbered(&"a".repeat(20), 12).len(), 20);
        assert_eq!(key("JeSSe"), "jesse");
    }
}
