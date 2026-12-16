// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a player may be called on this server, and the name a new player gets from their
//! portal display name. A name follows the wire's rule (`romevi_session::validate_name`): 1 to
//! 20 ASCII letters, digits, `-` and `_`.

use std::fmt;

/// The longest name, in characters (also the longest `add_blocked_name` word).
pub const MAX_LEN: usize = crate::config::MAX_PLAYER_NAME;

/// Why a name cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    Length,
    Characters,
    Blocked,
    Taken,
}

impl fmt::Display for NameError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            NameError::Length => "a name is 1 to 20 characters",
            NameError::Characters => "a name may only have letters, digits, - and _",
            NameError::Blocked => "that name is not allowed",
            NameError::Taken => "another player has that name",
        })
    }
}

impl std::error::Error for NameError {}

/// Words no name may contain, already folded.
const BLOCKED: [&str; 16] = [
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

/// The name a display name that gives nothing usable becomes.
const FALLBACK: &str = "Player";

/// The blocked words in force: the built-in ones and the owner's.
#[derive(Clone, Debug)]
pub struct Rules {
    words: Vec<String>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            words: BLOCKED.iter().map(|word| (*word).to_owned()).collect(),
        }
    }
}

impl Rules {
    /// The rules with the words of `text` added, one a line (`#` starts a comment).
    pub fn with_words(self, text: &str) -> Self {
        text.lines()
            .map(|line| folded(uncommented(line).trim()))
            .filter(|word| !word.is_empty())
            .fold(self, |mut rules, word| {
                if !rules.words.contains(&word) {
                    rules.words.push(word);
                }
                rules
            })
    }

    /// Whether `name` may be used at all (not whether someone has it).
    pub fn check(&self, name: &str) -> Result<(), NameError> {
        let length = name.chars().count();
        if length == 0 || length > MAX_LEN {
            return Err(NameError::Length);
        }
        if !name.chars().all(allowed) {
            return Err(NameError::Characters);
        }
        // Deliberately strict: a word inside a longer one still counts.
        let name = folded(name);
        if self.words.iter().any(|word| name.contains(word.as_str())) {
            return Err(NameError::Blocked);
        }
        Ok(())
    }

    /// The name a player whose portal display name is `display` starts with.
    pub fn default_name(&self, display: &str) -> String {
        let kept: String = display
            .chars()
            .filter_map(|c| match c {
                ' ' | '.' => Some('_'),
                c if allowed(c) => Some(c),
                _ => None,
            })
            .take(MAX_LEN)
            .collect();
        let name = kept.trim_matches(['_', '-']);
        if self.check(name).is_ok() {
            name.to_owned()
        } else {
            FALLBACK.to_owned()
        }
    }
}

/// A line of `add_blocked_name` words without its comment.
fn uncommented(line: &str) -> &str {
    line.find('#').map_or(line, |hash| &line[..hash])
}

/// What two names clash on: the name in ASCII lower case.
pub fn key(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// The `n`th try at a free name: `n` put at the end, cutting `name` to stay within the limit.
pub fn numbered(name: &str, n: u32) -> String {
    let suffix = n.to_string();
    let kept: String = name
        .chars()
        .take(MAX_LEN.saturating_sub(suffix.len()))
        .collect();
    kept + &suffix
}

fn allowed(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// Text as the blocked words are matched against it: no separators, lower case, and the usual
/// stand-ins for letters read as those letters.
fn folded(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .map(|c| match c.to_ascii_lowercase() {
            '0' => 'o',
            '1' | '!' => 'i',
            '3' => 'e',
            '4' | '@' => 'a',
            '5' | '$' => 's',
            '7' => 't',
            other => other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_wire_rule() {
        let too_long = "a".repeat(MAX_LEN + 1);
        let cases = [
            ("Jesse_99", Ok(())),
            ("", Err(NameError::Length)),
            (too_long.as_str(), Err(NameError::Length)),
            ("two words", Err(NameError::Characters)),
            ("ä", Err(NameError::Characters)),
        ];
        let rules = Rules::default();
        for (name, expected) in cases {
            assert_eq!(rules.check(name), expected, "{name:?}");
        }
        // The longest allowed name is exactly the limit.
        assert_eq!(rules.check(&too_long[1..]), Ok(()));
    }

    #[test]
    fn blocked_words_are_found_in_disguise() {
        let rules = Rules::default();
        for name in ["ShitLord", "sh1t", "s-h-i-t", "Admin", "Scunthorpe_no"] {
            assert_eq!(rules.check(name), Err(NameError::Blocked), "{name}");
        }
        let rules = Rules::default().with_words("# extra\nbadword\n");
        assert_eq!(rules.check("xBADWORDx"), Err(NameError::Blocked));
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
        let long = numbered(&"a".repeat(20), 12);
        assert_eq!(long.len(), 20);
        assert!(long.ends_with("12"));
        assert_eq!(key("JeSSe"), "jesse");
    }

    #[test]
    fn added_words_are_folded_and_kept_once() {
        let rules = Rules::default().with_words("b4dw0rd\n\n   \n# only a comment\n  # \n");
        assert_eq!(rules.check("my_badword"), Err(NameError::Blocked));
        assert_eq!(rules.words.len(), BLOCKED.len() + 1);
        let rules = rules.with_words("badword # again\nBADWORD\nfuck");
        assert_eq!(rules.words.len(), BLOCKED.len() + 1);
        assert_eq!(rules.check("decent"), Ok(()));
    }

    #[test]
    fn every_name_error_says_what_is_wrong() {
        assert_eq!(
            NameError::Length.to_string(),
            "a name is 1 to 20 characters"
        );
        assert_eq!(
            NameError::Characters.to_string(),
            "a name may only have letters, digits, - and _"
        );
        assert_eq!(NameError::Blocked.to_string(), "that name is not allowed");
        assert_eq!(NameError::Taken.to_string(), "another player has that name");
    }
}
