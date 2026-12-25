// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The captures' sign over the game, in the top-left corner: the framework's own, drawn by
//! `crate::pages::compose` after every page, so no page covers or hides it. While a screenshot
//! was just taken it says so ([`noticed`], for [`NOTICE_FOR`]). The compose step says when it
//! drew the sign ([`drawn`]); a screenshot leaves the game only once its notice was drawn
//! ([`drawn_since`]).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Gdi::FW_BOLD;

use crate::pages::notice::{Line, Panel, paint_lines};

/// How long the notice of a screenshot shows.
pub(crate) const NOTICE_FOR: Duration = Duration::from_secs(4);
/// The longest server name the notice shows, in characters.
const MAX_SERVER: usize = 40;

/// The sign is this share of the frame's height tall, at least [`MIN_HEIGHT`] pixels, and
/// [`ASPECT`] times as wide as tall; it sits half its height from the frame's left and top.
const HEIGHT_SHARE: u32 = 28;
const MIN_HEIGHT: u32 = 24;
const ASPECT: u32 = 14;
/// Its background: black, this opaque.
const DIM: f32 = 0.7;
/// Its letters, as a share of its height.
const LETTERS: f32 = 0.5;

/// What the sign says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sign {
    pub text: String,
}

struct Shown {
    /// The notice's words and when they were set.
    notice: Option<(String, Instant)>,
    drawn: Option<Instant>,
}

static SHOWN: Mutex<Shown> = Mutex::new(Shown {
    notice: None,
    drawn: None,
});

fn shown() -> std::sync::MutexGuard<'static, Shown> {
    SHOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The words of the notice that `server` took a screenshot.
pub(crate) fn screenshot_words(server: &str) -> String {
    let server: String = server.chars().take(MAX_SERVER).collect();
    if server.is_empty() {
        "\u{25CF} The server took a screenshot".to_owned()
    } else {
        format!("\u{25CF} {server} took a screenshot")
    }
}

/// Show `words` as the notice from `now`, for [`NOTICE_FOR`].
pub(crate) fn noticed(words: String, now: Instant) {
    shown().notice = Some((words, now));
}

/// The sign to draw at `now`, if any.
pub(crate) fn current(now: Instant) -> Option<Sign> {
    let shown = shown();
    let (words, at) = shown.notice.as_ref()?;
    (now.saturating_duration_since(*at) < NOTICE_FOR).then(|| Sign {
        text: words.clone(),
    })
}

/// The compose step drew the sign at `now`.
pub(crate) fn drawn(now: Instant) {
    shown().drawn = Some(now);
}

/// Whether the sign was drawn at `at` or later.
pub(crate) fn drawn_since(at: Instant) -> bool {
    shown().drawn.is_some_and(|drawn| drawn >= at)
}

/// The sign and its notice go (the game left the server).
pub(crate) fn clear() {
    let mut shown = shown();
    shown.notice = None;
    shown.drawn = None;
}

/// Where the sign goes on a `width` x `height` frame: the top-left corner, within the frame.
pub(crate) fn panel(width: u32, height: u32) -> Panel {
    let tall = (height / HEIGHT_SHARE).max(MIN_HEIGHT).min(height);
    let wide = tall.saturating_mul(ASPECT).min(width);
    let margin = (tall / 2).min(width - wide).min(height - tall);
    Panel {
        x: margin,
        y: margin,
        width: wide,
        height: tall,
    }
}

/// The sign's picture, `width` x `height`: its words, white on a dimmed background. None when
/// the system cannot draw text.
pub(crate) fn paint(sign: &Sign, width: u32, height: u32) -> Option<Vec<u8>> {
    let line = Line {
        text: &sign.text,
        top: 0.0,
        bottom: 1.0,
        size: LETTERS,
        weight: FW_BOLD,
    };
    paint_lines(&[line], width, height, DIM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_sits_top_left_within_the_frame() {
        let on_screen = panel(1920, 1080);
        assert_eq!(on_screen.height, 38);
        assert_eq!(on_screen.width, 38 * ASPECT);
        assert_eq!((on_screen.x, on_screen.y), (19, 19));
        let tiny = panel(50, 20);
        assert!(tiny.x + tiny.width <= 50 && tiny.y + tiny.height <= 20);
    }

    #[test]
    fn a_screenshots_notice_shows_for_a_while_and_says_who() {
        let _alone = crate::pages::capture::prompt::tests::ALONE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        clear();
        let start = Instant::now();
        noticed(screenshot_words("Leaf City"), start);
        let sign = current(start + NOTICE_FOR / 2).unwrap();
        assert!(sign.text.contains("Leaf City took a screenshot"));
        assert!(current(start + NOTICE_FOR).is_none());
        assert!(!drawn_since(start + NOTICE_FOR));
        drawn(start + NOTICE_FOR);
        assert!(drawn_since(start));
        assert!(screenshot_words(&"x".repeat(200)).len() < 100);
        clear();
    }
}
