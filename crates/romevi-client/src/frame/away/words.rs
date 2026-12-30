// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the cards say while the connection is lost, and once the player is not on the server any more.

use crate::net::reconnect::Over;
use crate::pages::card::{Answer, Card, Place};
use crate::platform::host;

const LOST: &str = "Connection lost";

/// What leaving does, said before the player chooses it: as a mod in the player's own game the launcher
/// starts that again, a game of ROME VI's own closes.
fn leaving(as_a_mod: bool) -> &'static str {
    if as_a_mod {
        "Leaving restarts the game into single player."
    } else {
        "Leaving closes the game."
    }
}

fn with_leaving(note: &str) -> String {
    let leaving = leaving(host::other_runtime().is_some());
    format!("{} {leaving}", sentence(note))
        .trim_start()
        .to_owned()
}

/// `words` with a full stop, unless they end with a mark of their own: a server owner's reason for a kick
/// often has none, and another sentence follows it.
fn sentence(words: &str) -> String {
    let words = words.trim_end();
    let ends = words.is_empty() || words.ends_with(['.', '!', '?', '\u{2026}', ':', ')', '"']);
    format!("{words}{}", if ends { "" } else { "." })
}

/// The line of a short loss.
pub(super) fn line() -> Card {
    Card {
        place: Place::Strip,
        heading: LOST.to_owned(),
        note: "Reconnecting\u{2026}".to_owned(),
        answers: Vec::new(),
        ready: false,
    }
}

/// While it is tried, `seconds` more; `held`: what a resource that holds the way back says.
pub(super) fn trying(seconds: u64, held: Option<[String; 2]>) -> Card {
    let (heading, note) = match held {
        Some([heading, note]) => (heading, with_leaving(&note)),
        None => {
            let unit = if seconds == 1 { "second" } else { "seconds" };
            let note = format!("Trying to get back on the server. {seconds} {unit} left.");
            (LOST.to_owned(), with_leaving(&note))
        }
    };
    Card {
        place: Place::Middle,
        heading,
        note,
        answers: vec![Answer::Leave],
        // It goes on by itself: only who wants to leave has anything to do.
        ready: false,
    }
}

/// The time to get back is over.
pub(super) fn over(over: &Over) -> Card {
    left(&over.reason, over.may_try_again)
}

/// The player is not on the server any more, for `reason`; `again`: they can try to get on it.
pub(crate) fn left(reason: &str, again: bool) -> Card {
    Card {
        place: Place::Middle,
        heading: "You are not on the server any more".to_owned(),
        note: with_leaving(reason),
        answers: answers(again),
        ready: true,
    }
}

/// The player did not get on the server, for `reason`.
pub(crate) fn not_joined(reason: &str) -> Card {
    Card {
        heading: "Could not join the server".to_owned(),
        ..left(reason, true)
    }
}

/// A join from single player waits behind its cover, for `why`: the player can give it up.
pub(crate) fn waiting(name: &str, why: &str) -> Card {
    Card {
        place: Place::Middle,
        heading: format!("Joining {name}"),
        note: format!("{why}\u{2026}"),
        answers: vec![Answer::Cancel],
        ready: false,
    }
}

/// The same from single player, whose story goes on by itself.
pub(crate) fn story_goes_on(reason: &str) -> Card {
    Card {
        note: format!("{} Your story goes on.", sentence(reason)),
        answers: Vec::new(),
        ready: false,
        ..not_joined("")
    }
}

fn answers(again: bool) -> Vec<Answer> {
    if again {
        vec![Answer::TryAgain, Answer::Leave]
    } else {
        vec![Answer::Leave]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_is_always_possible_and_only_what_waits_for_an_answer_is_ready_for_one() {
        let lost = |may_try_again| Over {
            reason: "The connection to the server was lost.".to_owned(),
            may_try_again,
        };
        assert_eq!(over(&lost(true)).answers, [Answer::TryAgain, Answer::Leave]);
        assert_eq!(over(&lost(false)).answers, [Answer::Leave]);
        for card in [
            over(&lost(true)),
            left("Kicked.", false),
            not_joined("Full."),
        ] {
            assert!(card.ready && card.answers.contains(&Answer::Leave));
        }
        let going_on = trying(41, None);
        assert!(!going_on.ready && going_on.answers == [Answer::Leave]);
        assert_eq!(line().answers, []);
    }

    #[test]
    fn a_card_with_leave_says_what_leaving_does_and_one_without_does_not() {
        for card in [
            trying(41, None),
            left("Kicked.", false),
            not_joined("Full."),
        ] {
            assert!(card.note.ends_with(leaving(false)), "{}", card.note);
        }
        assert!(leaving(true).contains("restarts"));
        assert_eq!(
            story_goes_on("Full.").note,
            "Full. Your story goes on.",
            "nothing is left there"
        );
        let waits = waiting("Vice", "Waiting for the scene to end");
        assert!(waits.answers == [Answer::Cancel] && !waits.ready);
    }

    #[test]
    fn a_reason_without_a_full_stop_gets_one_before_the_next_sentence() {
        let kicked = left("You were removed from this server: be nice", false).note;
        assert!(kicked.starts_with("You were removed from this server: be nice. L"));
        assert!(left("Why?", false).note.starts_with("Why? L"));
        assert!(left("", false).note.starts_with("Leaving"));
        assert_eq!(story_goes_on("Full").note, "Full. Your story goes on.");
    }

    #[test]
    fn the_seconds_are_counted_and_a_queue_s_words_come_first() {
        assert!(trying(41, None).note.contains(" 41 seconds left."));
        assert!(trying(1, None).note.contains(" 1 second left."));
        let queue = ["Position 3 of 12".to_owned(), "25%".to_owned()];
        assert_eq!(trying(41, Some(queue)).heading, "Position 3 of 12");
    }
}
