// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a piece of work on one thread says, listened to while it runs: the answer of a command run
//! for somebody who is not at the server's window. Other threads' lines are never in it.
use super::Level;
use std::cell::RefCell;

/// The most lines one answer keeps.
pub(crate) const MOST_LINES: usize = 500;
/// The most bytes one answer keeps.
pub(crate) const MOST_BYTES: usize = 64 * 1024;

/// What was said while [`listen`] ran.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Heard {
    /// Line by line, without colours.
    pub(crate) lines: Vec<String>,
    /// Something was refused or failed.
    pub(crate) failed: bool,
    /// Lines left out: the answer was full.
    pub(crate) left_out: usize,
}

/// A thread that listens to itself.
struct Listening {
    lowest: Level,
    heard: Heard,
    bytes: usize,
}

thread_local! {
    static LISTENING: RefCell<Option<Listening>> = const { RefCell::new(None) };
}

/// Puts back what listened before, also when the work panics.
struct Before(Option<Listening>);

impl Drop for Before {
    fn drop(&mut self) {
        let before = self.0.take();
        LISTENING.with_borrow_mut(|listening| *listening = before);
    }
}

/// Runs `work` on this thread; what it said to the console, and the log's lines up to `lowest`.
pub(crate) fn listen<T>(lowest: Level, work: impl FnOnce() -> T) -> (T, Heard) {
    let started = Listening {
        lowest,
        heard: Heard::default(),
        bytes: 0,
    };
    let before = Before(LISTENING.with_borrow_mut(|listening| listening.replace(started)));
    let done = work();
    let heard = LISTENING.with_borrow_mut(|listening| listening.take());
    drop(before);
    (done, heard.map(|ended| ended.heard).unwrap_or_default())
}

/// Whether this thread listens to itself.
pub(crate) fn listening() -> bool {
    LISTENING.with_borrow(Option::is_some)
}

/// Whether this thread listens to the log's lines of `level`.
pub(super) fn wants(level: Level) -> bool {
    LISTENING.with_borrow(|listening| listening.as_ref().is_some_and(|on| level <= on.lowest))
}

/// Keeps `text` for who listens on this thread. False when nobody does.
pub(crate) fn say(text: &str) -> bool {
    LISTENING.with_borrow_mut(|listening| {
        let Some(on) = listening else {
            return false;
        };
        for line in text.trim_end().split('\n') {
            on.bytes += line.len();
            if on.heard.lines.len() < MOST_LINES && on.bytes <= MOST_BYTES {
                on.heard.lines.push(line.trim_end().to_owned());
            } else {
                on.heard.left_out += 1;
            }
        }
        true
    })
}

/// What this thread runs was refused or failed.
pub(crate) fn failed() {
    LISTENING.with_borrow_mut(|listening| {
        if let Some(on) = listening {
            on.heard.failed = true;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_work_on_this_thread_is_heard() {
        assert!(!say("before"));
        let ((), heard) = listen(Level::Info, || {
            say("one\ntwo");
            std::thread::spawn(|| assert!(!say("another thread")))
                .join()
                .unwrap();
            let ((), inner) = listen(Level::Error, || {
                say("inside");
                failed();
            });
            assert_eq!(inner.lines, ["inside"]);
            assert!(inner.failed);
            say("three");
        });
        assert_eq!(heard.lines, ["one", "two", "three"]);
        assert!(!heard.failed, "what failed inside was heard there");
        assert!(!listening());
    }

    #[test]
    fn an_answer_without_end_is_cut() {
        let ((), heard) = listen(Level::Info, || {
            for _ in 0..MOST_LINES + 3 {
                say("line");
            }
        });
        assert_eq!((heard.lines.len(), heard.left_out), (MOST_LINES, 3));
        let ((), heard) = listen(Level::Info, || {
            say(&"x".repeat(MOST_BYTES + 1));
        });
        assert_eq!((heard.lines.len(), heard.left_out), (0, 1));
    }

    #[test]
    fn a_panic_leaves_nobody_listening() {
        let panicked = std::panic::catch_unwind(|| listen(Level::Info, || panic!("on purpose")));
        assert!(panicked.is_err());
        assert!(!listening());
    }

    #[test]
    fn the_log_is_heard_up_to_the_level_asked_for() {
        let ((), heard) = listen(Level::Warn, || {
            crate::warn!("command", "refused");
            crate::info!("command", "ran");
        });
        assert_eq!(heard.lines, ["refused"]);
    }
}
