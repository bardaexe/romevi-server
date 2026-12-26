// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The sound of a recording of the game, put together from four sources, none of which can hold
//! another program's sound or the voice of somebody who did not allow it:
//!
//! - the title's own sound, where the title hands it to Windows ([`pass`], in places [`slots`] changes
//!   for the recording's length);
//! - the voices the player hears of those who let this server record them, and the player's own if
//!   they allowed theirs ([`voices`]);
//! - what the server's pages play, from the page host (`romevi_nui::sound_tap`).
//!
//! The recording's thread takes them all ([`Sound::pump`]), lays them on the picture's clock
//! ([`timeline`]) and encodes them ([`aac`]) into the recording's second track. Nothing is taken
//! before the first picture, nor while the player is not at the game. What goes wrong leaves sound
//! out: a recording without a working encoder, or where the places are not as expected, has none; one
//! whose encoder stops has none from there on.

mod aac;
mod downmix;
mod heard;
mod pass;
mod probe;
mod slots;
mod timeline;
mod voices;

#[cfg(test)]
use std::sync::MutexGuard;
use std::sync::{Mutex, TryLockError};

use super::encoder::media_foundation::Com;
use slots::Slots;

pub(super) use heard::Sound;
pub(crate) use voices::own_voice;

/// The one reader of the title's sound: a recording that still ends keeps the next one's sound out.
static READING: Mutex<()> = Mutex::new(());

/// A sound encoder: [`aac::windows`], or a test's.
pub(super) trait SoundEncoder {
    /// The next `romevi_session::screen::SOUND_UNIT` frames of `stereo`: the units it gave back, which
    /// may be of earlier ones.
    fn unit(&mut self, stereo: &[i16]) -> Result<Vec<Vec<u8>>, String>;

    /// No more sound: the units it still held.
    fn end(&mut self) -> Vec<Vec<u8>>;
}

/// What makes a recording's sound: [`start`], or a test's.
pub(super) type Make = fn() -> Result<Sound, String>;

/// The sound of a recording on this thread, its encoder proved and the title's places changed; nothing
/// is taken yet. Or why it can have none.
pub(super) fn start() -> Result<Sound, String> {
    let reading = match READING.try_lock() {
        Ok(reading) => reading,
        Err(TryLockError::Poisoned(reading)) => reading.into_inner(),
        Err(TryLockError::WouldBlock) => {
            return Err("the last recording's sound still ends".to_owned());
        }
    };
    let com = Com::start();
    let encoder = aac::windows()?;
    let slots = Slots::change()?;
    Ok(Sound::new(encoder, slots, reading, com))
}

/// The passes are not taken from now on, on any thread: the recording was ended.
pub(super) fn hush() {
    pass::take(false);
}

/// Held by each test that takes sound: the places are the process's.
#[cfg(test)]
fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod proof_tests;
#[cfg(test)]
mod tests;
