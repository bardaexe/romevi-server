// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When a recording under way must end, plain: the player's agreement, the sign over the game,
//! the stop key, how its upload goes. The time is passed in.

use std::time::{Duration, Instant};

use romevi_session::record::End;

/// A recording whose sign was not drawn this long ends (`hidden`): the window was minimised, or
/// the pages' drawing broke.
pub(crate) const HIDDEN_ENDS: Duration = Duration::from_secs(10);
/// How long the stop key is held to end every recording.
pub(crate) const STOP_HOLD: Duration = Duration::from_secs(1);

/// What a recording's end depends on, at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Now {
    pub at: Instant,
    /// When the sign was last drawn, if ever.
    pub sign_drawn: Option<Instant>,
    /// Since when the stop key is held, if it is.
    pub stop_held: Option<Instant>,
    /// The launcher still keeps the player's yes (for a recording allowed by a kept answer).
    pub still_allowed: bool,
    /// Voice still runs (for a recording of the microphone).
    pub voice_on: bool,
    /// The upload could not keep up, or failed.
    pub upload: Option<End>,
}

/// One recording's life: when it started, and how it was allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Life {
    pub started: Instant,
    /// Allowed by an answer the launcher keeps (not "only this time").
    pub kept: bool,
}

impl Life {
    /// Why it ends now, if it does.
    pub(crate) fn ends(&self, now: &Now) -> Option<End> {
        if now
            .stop_held
            .is_some_and(|since| now.at.saturating_duration_since(since) >= STOP_HOLD)
        {
            return Some(End::Player);
        }
        if self.kept && !now.still_allowed {
            return Some(End::Revoked);
        }
        if let Some(end) = now.upload {
            return Some(end);
        }
        if !now.voice_on {
            return Some(End::Failed);
        }
        let seen_since = now
            .sign_drawn
            .map_or(self.started, |at| at.max(self.started));
        (now.at.saturating_duration_since(seen_since) >= HIDDEN_ENDS).then_some(End::Hidden)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(at: Instant) -> Now {
        Now {
            at,
            sign_drawn: Some(at),
            stop_held: None,
            still_allowed: true,
            voice_on: true,
            upload: None,
        }
    }

    #[test]
    fn a_recording_runs_while_everything_holds() {
        let start = Instant::now();
        let life = Life {
            started: start,
            kept: true,
        };
        assert_eq!(life.ends(&moment(start)), None);
        let held = Now {
            stop_held: Some(start),
            ..moment(start + STOP_HOLD / 2)
        };
        assert_eq!(life.ends(&held), None, "the key must be held a while");
        let held = Now {
            stop_held: Some(start),
            ..moment(start + STOP_HOLD)
        };
        assert_eq!(life.ends(&held), Some(End::Player));
    }

    #[test]
    fn a_taken_back_yes_a_slow_upload_voice_off_or_a_hidden_sign_end_it() {
        let start = Instant::now();
        let kept = Life {
            started: start,
            kept: true,
        };
        let once = Life {
            kept: false,
            ..kept
        };
        let revoked = Now {
            still_allowed: false,
            ..moment(start)
        };
        assert_eq!(kept.ends(&revoked), Some(End::Revoked));
        assert_eq!(
            once.ends(&revoked),
            None,
            "only this time is not the launcher's"
        );
        let slow = Now {
            upload: Some(End::Slow),
            ..moment(start)
        };
        assert_eq!(kept.ends(&slow), Some(End::Slow));
        let off = Now {
            voice_on: false,
            ..moment(start)
        };
        assert_eq!(kept.ends(&off), Some(End::Failed));
        let hidden = Now {
            sign_drawn: Some(start),
            ..moment(start + HIDDEN_ENDS)
        };
        assert_eq!(kept.ends(&hidden), Some(End::Hidden));
        let never = Now {
            sign_drawn: None,
            ..moment(start + HIDDEN_ENDS / 2)
        };
        assert_eq!(
            kept.ends(&never),
            None,
            "the sign has a while to show first"
        );
    }
}
