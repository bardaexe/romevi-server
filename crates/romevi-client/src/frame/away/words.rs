// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the cards say while the connection is lost, and once the player is not on the server any more.

use crate::net::reconnect::Over;
use crate::pages::card::{Answer, Card, Place};

const LOST: &str = "Connection lost";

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
        Some([heading, note]) => (heading, note),
        None => {
            let unit = if seconds == 1 { "second" } else { "seconds" };
            let note = format!("Trying to get back on the server. {seconds} {unit} left.");
            (LOST.to_owned(), note)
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
        note: reason.to_owned(),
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

/// The same from single player, whose story goes on by itself.
pub(crate) fn story_goes_on(reason: &str) -> Card {
    Card {
        note: format!("{reason} Your story goes on."),
        answers: Vec::new(),
        ready: false,
        ..not_joined(reason)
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
    fn the_seconds_are_counted_and_a_queue_s_words_come_first() {
        assert!(trying(41, None).note.ends_with("41 seconds left."));
        assert!(trying(1, None).note.ends_with("1 second left."));
        let queue = ["Position 3 of 12".to_owned(), "25%".to_owned()];
        assert_eq!(trying(41, Some(queue)).heading, "Position 3 of 12");
    }
}
