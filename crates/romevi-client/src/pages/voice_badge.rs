// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The voice's sign over the game, in the bottom-left corner: "MIC" while the player's speech
//! goes out, "OPEN MIC" while the open microphone listens. Drawn by `crate::pages::compose` as
//! the notice is (a small picture painted with GDI only when its word or the frame's size
//! change). The frame says which sign to show ([`set`]); the compose step says when it drew it
//! ([`drawn`]), and the open microphone listens only while it was drawn lately ([`seen`]).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Gdi::FW_BOLD;

use super::notice::{Ground, Line, Panel, paint_lines};

/// The sign to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Badge {
    /// Speech goes out now.
    Talking,
    /// The open microphone listens.
    Listening,
}

impl Badge {
    fn word(self) -> &'static str {
        match self {
            Badge::Talking => "MIC",
            Badge::Listening => "OPEN MIC",
        }
    }
}

/// The sign counts as showing this long after it was last drawn.
pub(crate) const BADGE_SEEN: Duration = Duration::from_millis(140);

/// The sign is this share of the frame's height tall, at least [`MIN_HEIGHT`] pixels, and
/// [`ASPECT`] times as wide as tall; it sits half its height from the frame's left and bottom.
const HEIGHT_SHARE: u32 = 28;
const MIN_HEIGHT: u32 = 24;
const ASPECT: u32 = 4;
/// Its background: black, this opaque.
const DIM: f32 = 0.6;
/// Its word's letters, as a share of its height.
const LETTERS: f32 = 0.55;

struct Shown {
    badge: Option<Badge>,
    drawn: Option<Instant>,
}

static SHOWN: Mutex<Shown> = Mutex::new(Shown {
    badge: None,
    drawn: None,
});

fn shown() -> std::sync::MutexGuard<'static, Shown> {
    SHOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The sign to show from now on; none hides it.
pub(crate) fn set(badge: Option<Badge>) {
    shown().badge = badge;
}

/// The sign to draw now.
pub(crate) fn current() -> Option<Badge> {
    shown().badge
}

/// The compose step drew the sign at `now`.
pub(crate) fn drawn(now: Instant) {
    shown().drawn = Some(now);
}

/// Whether the sign was drawn within [`BADGE_SEEN`] of `now`.
pub(crate) fn seen(now: Instant) -> bool {
    shown()
        .drawn
        .is_some_and(|at| now.saturating_duration_since(at) < BADGE_SEEN)
}

/// Where the sign goes on a `width` x `height` frame: the bottom-left corner, within the frame.
pub(crate) fn panel(width: u32, height: u32) -> Panel {
    let tall = (height / HEIGHT_SHARE).max(MIN_HEIGHT).min(height);
    let wide = tall.saturating_mul(ASPECT).min(width);
    let margin = (tall / 2).min(width - wide).min(height - tall);
    Panel {
        x: margin,
        y: height - tall - margin,
        width: wide,
        height: tall,
    }
}

/// The sign's picture, `width` x `height`: its word, white on a dimmed background. None when
/// the system cannot draw text.
pub(crate) fn paint(badge: Badge, width: u32, height: u32) -> Option<Vec<u8>> {
    let line = Line {
        text: badge.word(),
        top: 0.0,
        bottom: 1.0,
        size: LETTERS,
        weight: FW_BOLD,
    };
    paint_lines(&[line], width, height, Ground::Panel(DIM))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_sits_bottom_left_within_the_frame() {
        let on_screen = panel(1920, 1080);
        assert_eq!(on_screen.height, 38);
        assert_eq!(on_screen.width, 38 * ASPECT);
        assert_eq!((on_screen.x, on_screen.y), (19, 1080 - 38 - 19));
        let tiny = panel(50, 20);
        assert!(tiny.x + tiny.width <= 50 && tiny.y + tiny.height <= 20);
    }

    #[test]
    fn the_sign_counts_as_seen_only_lately() {
        let start = Instant::now();
        drawn(start);
        assert!(seen(start + BADGE_SEEN / 2));
        assert!(!seen(start + BADGE_SEEN));
        assert!(paint(Badge::Listening, 152, 38).is_some_and(|p| p.len() == 152 * 38 * 4));
    }
}
