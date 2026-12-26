// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When a recording under way must end, plain: the player's agreement, the launcher's list, whether
//! the player is at the game, how its upload goes. The time is passed in.

use std::time::{Duration, Instant};

use romevi_session::record::End;

/// A recording whose player is away from the game this long ends (`hidden`). Nothing is recorded
/// all that while.
pub(crate) const AWAY_ENDS: Duration = Duration::from_secs(10);
/// The longest a recording runs, whatever the server says: it ends (`length`).
const LONGEST: Duration = Duration::from_secs(romevi_session::record::LONGEST_SECONDS);

/// What a recording's end depends on, at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Now {
    pub at: Instant,
    /// The player is at the game (`crate::pages::capture::sight`).
    pub at_the_game: bool,
    /// The player ended it in the launcher, or the launcher is gone
    /// (`crate::pages::capture::listed`).
    pub launcher: Option<End>,
    /// The launcher still says the player allows it.
    pub still_allowed: bool,
    /// Voice still runs (for a recording of the microphone).
    pub voice_on: bool,
    /// The upload could not keep up, or failed.
    pub upload: Option<End>,
}

/// One recording's life: when it started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Life {
    pub started: Instant,
    /// When the player was last at the game.
    pub seen: Instant,
}

impl Life {
    /// Why it ends now, if it does.
    pub(crate) fn ends(&mut self, now: &Now) -> Option<End> {
        if now.at_the_game {
            self.seen = now.at;
        }
        if now.launcher.is_some() {
            return now.launcher;
        }
        if !now.still_allowed {
            return Some(End::Revoked);
        }
        if let Some(end) = now.upload {
            return Some(end);
        }
        if !now.voice_on {
            return Some(End::Failed);
        }
        if now.at.saturating_duration_since(self.started) >= LONGEST {
            return Some(End::Length);
        }
        (now.at.saturating_duration_since(self.seen) >= AWAY_ENDS).then_some(End::Hidden)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(at: Instant) -> Now {
        Now {
            at,
            at_the_game: true,
            launcher: None,
            still_allowed: true,
            voice_on: true,
            upload: None,
        }
    }

    fn life(started: Instant) -> Life {
        Life {
            started,
            seen: started,
        }
    }

    #[test]
    fn a_recording_runs_while_everything_holds_and_an_hour_at_most() {
        let start = Instant::now();
        let mut life = life(start);
        assert_eq!(life.ends(&moment(start)), None);
        assert_eq!(life.ends(&moment(start + LONGEST / 2)), None);
        assert_eq!(life.ends(&moment(start + LONGEST)), Some(End::Length));
    }

    #[test]
    fn the_player_ends_it_in_the_launcher() {
        let start = Instant::now();
        let ended = Now {
            launcher: Some(End::Player),
            ..moment(start)
        };
        assert_eq!(life(start).ends(&ended), Some(End::Player));
    }

    #[test]
    fn a_taken_back_yes_a_slow_upload_or_voice_off_ends_it() {
        let start = Instant::now();
        let revoked = Now {
            still_allowed: false,
            ..moment(start)
        };
        assert_eq!(life(start).ends(&revoked), Some(End::Revoked));
        let slow = Now {
            upload: Some(End::Slow),
            ..moment(start)
        };
        assert_eq!(life(start).ends(&slow), Some(End::Slow));
        let off = Now {
            voice_on: false,
            ..moment(start)
        };
        assert_eq!(life(start).ends(&off), Some(End::Failed));
    }

    #[test]
    fn a_player_away_for_a_while_ends_it_and_a_look_aside_does_not() {
        let start = Instant::now();
        let mut life = life(start);
        let away = |at| Now {
            at_the_game: false,
            ..moment(at)
        };
        assert_eq!(life.ends(&away(start + AWAY_ENDS / 2)), None);
        let back = start + AWAY_ENDS;
        assert_eq!(life.ends(&moment(back)), None);
        assert_eq!(life.ends(&away(back + AWAY_ENDS / 2)), None);
        assert_eq!(life.ends(&away(back + AWAY_ENDS)), Some(End::Hidden));
    }
}
