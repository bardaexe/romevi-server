// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Getting back on the server after the connection to it is lost.
//!
//! When the session's connection drops, the game does not close at once: for [`WINDOW`] (60 s) the
//! session thread keeps trying to get back on, a second apart, while a notice over the game tells
//! the player and counts the seconds left ([`notice`], drawn by `crate::pages::compose` whether or
//! not the pages' host runs).
//!
//! - First it takes its seat back (`Connection::resume`, the same player id). The server keeps a
//!   dropped seat for the same window (romevi-server `GRACE` is
//!   `romevi_session::RECONNECT_WINDOW`), so this works for as long as the game tries.
//! - When the server proves another key than the one the game joined with, the game joins again
//!   the same way (below): the launcher brings the key the portal lists now. If that is still not
//!   the server's, the game stops ("This server's identity does not match...").
//! - When the server no longer has the seat, it answers the token as unknown (`key`): it was
//!   restarted, or the launcher's lease ended with the network (a seat whose lease ended is
//!   freed at once). The game then asks the launcher to join again, which signs in again and
//!   opens a new lease, and joins as a new player with the same profile ([`Way::Join`]).
//! - Nobody comes on a server while the ROME VI portal cannot be reached, back on a seat neither.
//!   Before each try the game asks the launcher (`super::session::portal`). While it cannot be reached the game does not come
//!   back: it waits and asks again a second later. When the window ends so, the game closes and
//!   says whether the portal or the player's own connection was down ([`over`]).
//!
//! Back on, the notice goes. When the window is over, or the server removed the player (a kick, a
//! ban), the game closes as it does whenever it is not on the server
//! (`crate::platform::fatal::offline`).

use std::time::{Duration, Instant};

use romevi_session::Error;

/// How long the game keeps trying to get back on the server.
pub(crate) const WINDOW: Duration = romevi_session::RECONNECT_WINDOW;
/// Between two tries.
pub(crate) const RETRY_EVERY: Duration = Duration::from_secs(1);
/// How long past the window the game's frame waits for the session thread to give up on its own
/// (a try under way, such as a join the launcher is still answering, holds it) before closing
/// the game itself.
pub(crate) const LATE: Duration = Duration::from_secs(10);
/// Why the game closes when the window is over.
pub(crate) const LOST: &str = "The connection to the server was lost.";
/// Why the game closes when the window is over and the portal could not be reached.
pub(crate) const PORTAL_DOWN: &str =
    "The ROME VI portal cannot be reached, so the game could not join again.";
/// Why the game closes when the window is over and the player's own connection was down.
pub(crate) const OFFLINE: &str =
    "Your internet connection is down, so the game could not get back on the server.";

/// What kept the game from trying to come back, as the launcher said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unreachable {
    /// The ROME VI portal cannot be reached.
    Portal,
    /// The player's own internet connection is down.
    Offline,
}

/// Why the game closes when the window is over: `kept` what kept the last try from being made.
pub(crate) fn over(kept: Option<Unreachable>) -> &'static str {
    match kept {
        Some(Unreachable::Portal) => PORTAL_DOWN,
        Some(Unreachable::Offline) => OFFLINE,
        None => LOST,
    }
}

/// The way back on the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// Take the same seat back with the session's token.
    Resume,
    /// The seat is gone: ask the launcher to join again, and join as a new player.
    Join,
}

/// What to do after a try failed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Next {
    /// Try again, this way.
    Again(Way),
    /// Stop trying: the game closes, with this reason for the player.
    End(String),
}

/// A try `way` failed with `error`: what comes next.
pub(crate) fn after(way: Way, error: &Error) -> Next {
    match error {
        // The server removed the player: coming back would not help.
        // The server removed the player, or a resource did not let them in again.
        Error::Kicked(_) | Error::Banned | Error::Story | Error::Refused(_) => {
            Next::End(error.to_string())
        }
        Error::Version => Next::End(
            "The server now runs another version of ROME VI. Update the build in the launcher and join again."
                .into(),
        ),
        // The seat is gone (the server restarted, or the launcher's lease ended), or the server
        // no longer takes the lease or sign-in it was joined with: join again, with new ones.
        Error::Key | Error::Launcher | Error::Ticket => Next::Again(Way::Join),
        // The server proved another key than the one the game joined with: it may have a new
        // one (its owner moved it). The launcher asks the portal for the key it lists now; if
        // that is not the server's either, the game was not connected and stops.
        Error::Identity => match way {
            Way::Resume => Next::Again(Way::Join),
            Way::Join => Next::End(error.to_string()),
        },
        // Not reached, full for now, or a frame that went wrong: the same again.
        _ => Next::Again(way),
    }
}

/// The time the game has to get back on, from when the connection was lost.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Window {
    lost: Instant,
}

impl Window {
    pub(crate) fn new(lost: Instant) -> Window {
        Window { lost }
    }

    /// The window with `held` more time: what a server's hold of the rejoin took does not
    /// count.
    pub(crate) fn paused(self, held: Duration) -> Window {
        Window {
            lost: self.lost + held,
        }
    }

    /// When the game gives up.
    pub(crate) fn deadline(&self) -> Instant {
        self.lost + WINDOW
    }

    /// The time left at `now`; none once the window is over.
    pub(crate) fn left(&self, now: Instant) -> Option<Duration> {
        self.deadline()
            .checked_duration_since(now)
            .filter(|left| !left.is_zero())
    }
}

/// The game is still trying [`LATE`] after its window: the frame closes it. Not while the
/// server holds its rejoin (the window waits meanwhile).
pub(crate) fn overdue(now: Instant) -> bool {
    !crate::pages::notice::holding()
        && crate::pages::notice::until().is_some_and(|deadline| now >= deadline + LATE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::notice::{hide, lines, notice, seconds, show};

    #[test]
    fn the_window_is_sixty_seconds_and_the_server_keeps_the_seat_as_long() {
        assert_eq!(WINDOW, Duration::from_secs(60));
        assert_eq!(WINDOW, romevi_session::RECONNECT_WINDOW);
    }

    #[test]
    fn the_window_s_end_says_what_kept_the_game_away() {
        assert_eq!(over(None), LOST);
        assert_eq!(over(Some(Unreachable::Portal)), PORTAL_DOWN);
        assert_eq!(over(Some(Unreachable::Offline)), OFFLINE);
    }

    #[test]
    fn a_held_rejoin_does_not_count_against_the_window() {
        let lost = Instant::now();
        let window = Window::new(lost).paused(Duration::from_secs(45));
        assert_eq!(window.deadline(), lost + WINDOW + Duration::from_secs(45));
        assert_eq!(window.left(lost + WINDOW), Some(Duration::from_secs(45)));
    }

    #[test]
    fn the_window_ends_after_sixty_seconds() {
        let lost = Instant::now();
        let window = Window::new(lost);
        assert_eq!(window.left(lost), Some(WINDOW));
        let late = lost + Duration::from_millis(59_500);
        assert_eq!(window.left(late), Some(Duration::from_millis(500)));
        assert_eq!(window.left(lost + WINDOW), None);
        assert_eq!(window.left(lost + WINDOW + Duration::from_secs(1)), None);
    }

    #[test]
    fn the_count_rounds_up_and_reads_in_words() {
        assert_eq!(seconds(WINDOW), 60);
        assert_eq!(seconds(Duration::from_millis(41_200)), 42);
        assert_eq!(seconds(Duration::from_millis(1)), 1);
        assert_eq!(seconds(Duration::ZERO), 0);
        assert_eq!(
            lines(42),
            [
                "Connection to the server lost".to_owned(),
                "Reconnecting\u{2026} 42 s".to_owned()
            ]
        );
    }

    #[test]
    fn a_seat_that_is_gone_is_joined_again_and_a_removal_ends_it() {
        use std::io;
        let unreachable = || Error::Io(io::Error::from(io::ErrorKind::ConnectionRefused));
        // Not reached: the same way again.
        assert_eq!(after(Way::Resume, &unreachable()), Next::Again(Way::Resume));
        assert_eq!(after(Way::Join, &unreachable()), Next::Again(Way::Join));
        assert_eq!(after(Way::Join, &Error::Full), Next::Again(Way::Join));
        // The server freed the seat (restarted, or the lease ended): join again.
        assert_eq!(after(Way::Resume, &Error::Key), Next::Again(Way::Join));
        assert_eq!(after(Way::Resume, &Error::Launcher), Next::Again(Way::Join));
        assert_eq!(after(Way::Join, &Error::Ticket), Next::Again(Way::Join));
        // Removed by the server, or another version: the game closes and says why.
        for error in [
            Error::Kicked(Some("rude".into())),
            Error::Banned,
            Error::Story,
            Error::Refused("Not on the whitelist".into()),
        ] {
            assert_eq!(
                after(Way::Resume, &error),
                Next::End(error.to_string()),
                "{error}"
            );
        }
        assert!(matches!(after(Way::Join, &Error::Version), Next::End(_)));
        // Another key on resume: join again (the launcher brings the key listed now); another
        // key on that join too: the game stops, with the identity message.
        assert_eq!(after(Way::Resume, &Error::Identity), Next::Again(Way::Join));
        assert_eq!(
            after(Way::Join, &Error::Identity),
            Next::End(Error::Identity.to_string())
        );
        assert!(
            Error::Identity
                .to_string()
                .starts_with("This server's identity")
        );
    }

    #[test]
    fn the_notice_counts_down_goes_on_reconnect_and_is_overdue_after_the_window() {
        // One test owns the shared notice, so no other test races it.
        let lost = Instant::now();
        let window = Window::new(lost);
        hide();
        assert_eq!(notice(lost), None);
        assert!(!overdue(lost + WINDOW + LATE));
        show(window.deadline());
        assert_eq!(notice(lost), Some(lines(60)));
        assert_eq!(notice(lost + Duration::from_secs(18)), Some(lines(42)));
        assert_eq!(
            notice(lost + WINDOW + Duration::from_secs(5)),
            Some(lines(0))
        );
        assert!(!overdue(lost + WINDOW));
        assert!(overdue(lost + WINDOW + LATE));
        // Back on: no notice, and nothing for the frame to close.
        hide();
        assert_eq!(notice(lost + Duration::from_secs(18)), None);
        assert!(!overdue(lost + WINDOW + LATE));
    }
}
