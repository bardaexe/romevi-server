// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The speakers the voices play on: opened when there is something to play, opened anew when the
//! player chose others, and tried again when they go away. Windows takes an output away whenever its
//! settings change, it is unplugged or another becomes the default: the voices go on after it.

use std::time::{Duration, Instant};

use crate::{VoiceError, device::Speakers, state::Choice};

/// How long after a failure the speakers are tried again.
const TRY_AGAIN: Duration = Duration::from_secs(1);

/// Something that plays stereo frames: [`Speakers`], or a test's.
pub(super) trait Plays {
    /// Plays one frame, waiting while the ones before it play.
    fn play(&mut self, stereo: &[f32]) -> Result<(), VoiceError>;
}

impl Plays for Speakers {
    fn play(&mut self, stereo: &[f32]) -> Result<(), VoiceError> {
        Speakers::play(self, stereo)
    }
}

/// The speakers, and how it goes with them.
pub(super) struct Output<D> {
    /// The open ones, and those the player had chosen when they opened.
    open: Option<(D, Option<Choice>)>,
    /// When they last failed, until they play again.
    failed: Option<Instant>,
}

impl<D> Default for Output<D> {
    fn default() -> Self {
        Self {
            open: None,
            failed: None,
        }
    }
}

impl<D: Plays> Output<D> {
    /// Nothing is to be played for a while: the device is let go.
    pub(super) fn close(&mut self) {
        self.open = None;
    }

    /// Plays `stereo` on the speakers `chosen` at `now`, opening them with `open` where they are not. A
    /// frame that cannot be played is lost. What the player is told, when that changes: that the voices
    /// cannot play and why, or that they play again.
    pub(super) fn play(
        &mut self,
        chosen: Option<Choice>,
        stereo: &[f32],
        now: Instant,
        open: impl FnOnce(Option<&Choice>) -> Result<D, VoiceError>,
    ) -> Option<String> {
        if self.open.as_ref().is_some_and(|(_, with)| *with != chosen) {
            self.open = None;
        }
        let waits = self
            .failed
            .is_some_and(|at| now.saturating_duration_since(at) < TRY_AGAIN);
        if self.open.is_none() && waits {
            return None;
        }
        let played = match &mut self.open {
            Some((device, _)) => device.play(stereo),
            None => open(chosen.as_ref()).and_then(|mut device| {
                let played = device.play(stereo);
                self.open = Some((device, chosen));
                played
            }),
        };
        match played {
            Ok(()) => {
                let again = self.failed.take().is_some();
                again.then(|| "Voices play again.".to_owned())
            }
            Err(error) => {
                self.open = None;
                let first = self.failed.replace(now).is_none();
                first.then(|| format!("Voices cannot play now: {error}. Trying again."))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    /// What the test's Windows does: whether there is a device, and the frames played on it.
    #[derive(Default)]
    struct Windows {
        gone: bool,
        opened: usize,
        played: usize,
    }

    struct Fake(Rc<RefCell<Windows>>);

    impl Plays for Fake {
        fn play(&mut self, _stereo: &[f32]) -> Result<(), VoiceError> {
            let mut windows = self.0.borrow_mut();
            if windows.gone {
                return Err(VoiceError::Start("the device went away".into()));
            }
            windows.played += 1;
            Ok(())
        }
    }

    /// A frame at `now`: what the player is told.
    fn frame(
        output: &mut Output<Fake>,
        windows: &Rc<RefCell<Windows>>,
        now: Instant,
    ) -> Option<String> {
        output.play(None, &[0.0; 2], now, |_| {
            if windows.borrow().gone {
                return Err(VoiceError::Start("no device".into()));
            }
            windows.borrow_mut().opened += 1;
            Ok(Fake(Rc::clone(windows)))
        })
    }

    #[test]
    fn voices_go_on_when_windows_took_the_output_away() {
        let windows = Rc::new(RefCell::new(Windows::default()));
        let mut output = Output::default();
        let start = Instant::now();
        assert_eq!(frame(&mut output, &windows, start), None);
        windows.borrow_mut().gone = true;
        let said = frame(&mut output, &windows, start).expect("told once");
        assert!(said.contains("cannot play"), "{said}");
        // Tried again only after a while, and nothing is said of it twice.
        assert_eq!(frame(&mut output, &windows, start + TRY_AGAIN / 2), None);
        assert_eq!(frame(&mut output, &windows, start + TRY_AGAIN), None);
        windows.borrow_mut().gone = false;
        let soon = start + TRY_AGAIN + TRY_AGAIN / 2;
        assert_eq!(frame(&mut output, &windows, soon), None, "not yet");
        let later = start + 2 * TRY_AGAIN;
        let said = frame(&mut output, &windows, later).expect("and when it is over");
        assert!(said.contains("play again"), "{said}");
        assert_eq!(frame(&mut output, &windows, later), None);
        assert_eq!((windows.borrow().opened, windows.borrow().played), (2, 3));
    }

    #[test]
    fn other_speakers_are_opened_when_the_player_chooses_them() {
        let windows = Rc::new(RefCell::new(Windows::default()));
        let mut output = Output::default();
        let start = Instant::now();
        frame(&mut output, &windows, start);
        let other = Choice {
            id: "2".into(),
            name: "Headphones".into(),
        };
        let mut asked = None;
        output.play(Some(other.clone()), &[0.0; 2], start, |chosen| {
            asked = chosen.cloned();
            Ok(Fake(Rc::clone(&windows)))
        });
        assert_eq!(asked, Some(other));
        output.close();
        frame(&mut output, &windows, start);
        assert_eq!(windows.borrow().opened, 2, "opened again after a rest");
    }
}
