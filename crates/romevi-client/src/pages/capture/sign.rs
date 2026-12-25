// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The captures' sign over the game, in the top-left corner: the framework's own, drawn by
//! `crate::pages::compose` after every page, so no page covers or hides it. While a recording
//! runs it says `REC` and what is recorded, and names the key that stops it ([`set_recording`]);
//! while a screenshot was just taken it says so ([`noticed`], for [`NOTICE_FOR`]). The compose
//! step says when it drew the sign ([`drawn`]); a screenshot leaves the game only once its
//! notice was drawn ([`drawn_since`]), and a recording takes frames only while the sign was
//! drawn lately ([`seen`]).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Gdi::FW_BOLD;

use crate::pages::notice::{Line, Panel, paint_lines};

/// The sign counts as showing this long after it was last drawn: a recording takes frames only
/// within it.
pub(crate) const SIGN_SEEN: Duration = Duration::from_millis(500);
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

/// What is being recorded, for the sign.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Recording {
    pub microphone: bool,
    pub screen: bool,
    /// The key that stops every recording when held.
    pub stop_key: &'static str,
}

impl Recording {
    /// The sign's words while recording, none when nothing is.
    fn words(self) -> Option<String> {
        let what = match (self.microphone, self.screen) {
            (true, true) => "MIC + SCREEN",
            (true, false) => "MIC",
            (false, true) => "SCREEN",
            (false, false) => return None,
        };
        Some(format!(
            "\u{25CF} REC {what} \u{2014} hold {} to stop",
            self.stop_key
        ))
    }
}

struct Shown {
    /// The notice's words and when they were set.
    notice: Option<(String, Instant)>,
    recording: Recording,
    drawn: Option<Instant>,
}

static SHOWN: Mutex<Shown> = Mutex::new(Shown {
    notice: None,
    recording: Recording {
        microphone: false,
        screen: false,
        stop_key: "",
    },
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

/// What is being recorded from now on (nothing: the sign shows only notices).
pub(crate) fn set_recording(recording: Recording) {
    shown().recording = recording;
}

/// The sign to draw at `now`, if any: the recording's words, then the notice's.
pub(crate) fn current(now: Instant) -> Option<Sign> {
    let shown = shown();
    let notice = shown
        .notice
        .as_ref()
        .filter(|(_, at)| now.saturating_duration_since(*at) < NOTICE_FOR)
        .map(|(words, _)| words.clone());
    let text = match (shown.recording.words(), notice) {
        (Some(recording), Some(notice)) => format!("{recording} \u{00B7} {notice}"),
        (Some(words), None) | (None, Some(words)) => words,
        (None, None) => return None,
    };
    Some(Sign { text })
}

/// Whether the sign was drawn within [`SIGN_SEEN`] of `now`.
pub(crate) fn seen(now: Instant) -> bool {
    shown()
        .drawn
        .is_some_and(|at| now.saturating_duration_since(at) < SIGN_SEEN)
}

/// When the sign was last drawn, if ever since the game came to this server.
pub(crate) fn last_drawn() -> Option<Instant> {
    shown().drawn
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
    shown.recording = Recording::default();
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

    #[test]
    fn a_recording_shows_while_it_runs_and_names_its_stop_key() {
        let _alone = crate::pages::capture::prompt::tests::ALONE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        clear();
        let start = Instant::now();
        assert!(current(start).is_none());
        set_recording(Recording {
            microphone: true,
            screen: false,
            stop_key: "F10",
        });
        let sign = current(start).unwrap();
        assert!(
            sign.text.contains("REC MIC") && sign.text.contains("hold F10"),
            "{}",
            sign.text
        );
        assert!(!seen(start));
        drawn(start);
        assert!(seen(start + SIGN_SEEN / 2));
        assert!(!seen(start + SIGN_SEEN));
        noticed(screenshot_words("Leaf City"), start);
        assert!(current(start).unwrap().text.contains("took a screenshot"));
        clear();
        assert!(current(start).is_none());
    }
}
