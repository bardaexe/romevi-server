// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Captures of a player (protocol 42): screenshots (`crate::photo`) and, later, recordings.
//!
//! The player decides on their own PC whether a server may take each [`Kind`]: the game asks
//! them, the launcher keeps the answer, and the game refuses what is not allowed, whatever the
//! server says. The server learns only the outcome: the capture, or a refusal in fixed words
//! ([`NOT_ALLOWED`], [`NOT_ASKABLE`]). An order names the resource that asks and may carry a
//! reason in the server's own words, shown on the prompt ([`check_reason`]).

use serde::{Deserialize, Serialize};

/// What a server may capture of a player, each answered on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Photos of the game's frame.
    Screenshots,
    /// Recordings of the player's microphone.
    Microphone,
    /// Recordings of the game's picture.
    Screen,
}

impl Kind {
    /// Every kind.
    pub const ALL: [Kind; 3] = [Kind::Screenshots, Kind::Microphone, Kind::Screen];

    /// The kind's name, as the launcher keeps it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Screenshots => "screenshots",
            Kind::Microphone => "microphone",
            Kind::Screen => "screen",
        }
    }

    /// The kind named `name`, if it is one.
    pub fn of(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// The longest reason a script gives for a capture, in characters.
pub const MAX_REASON: usize = 120;
/// The longest resource name an order carries, in bytes (as a resource's name may be).
pub const MAX_RESOURCE: usize = 64;

/// The game's words when the player did not allow the capture (or did not answer).
pub const NOT_ALLOWED: &str = "the player did not allow it";
/// The game's words when the player's launcher keeps no answers (an older one): nothing is allowed.
pub const NOT_ASKABLE: &str = "the player's launcher keeps no answers";

/// A script's reason as it goes on the wire: control characters dropped, at most
/// [`MAX_REASON`] characters. None when it is longer.
pub fn check_reason(reason: &str) -> Option<String> {
    let clean: String = reason.chars().filter(|c| !c.is_control()).collect();
    (clean.chars().count() <= MAX_REASON).then_some(clean)
}

/// Whether an order's resource and reason are within the limits, as the game checks them.
pub fn fits(resource: &str, reason: &str) -> bool {
    !resource.is_empty()
        && resource.len() <= MAX_RESOURCE
        && !resource.chars().any(char::is_control)
        && check_reason(reason).as_deref() == Some(reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_go_by_their_names() {
        for kind in Kind::ALL {
            assert_eq!(Kind::of(kind.name()), Some(kind));
            let wire = serde_json::to_string(&kind).unwrap();
            assert_eq!(wire, format!("\"{}\"", kind.name()));
        }
        assert_eq!(Kind::of("camera"), None);
    }

    #[test]
    fn a_reason_is_cleaned_and_bounded() {
        assert_eq!(
            check_reason("for\nthe gallery").as_deref(),
            Some("forthe gallery")
        );
        assert_eq!(
            check_reason(&"a".repeat(MAX_REASON)).map(|r| r.len()),
            Some(MAX_REASON)
        );
        assert_eq!(check_reason(&"a".repeat(MAX_REASON + 1)), None);
        assert!(fits("gallery", "for the gallery"));
        assert!(fits("gallery", ""));
        assert!(!fits("", "why"));
        assert!(!fits("gallery", "with\ta tab"));
        assert!(!fits(&"g".repeat(MAX_RESOURCE + 1), ""));
    }
}
