// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The voices in a recording of the game: of those the player hears, the mix of the ones who let this
//! server record them (`romevi_voice::stages::HeardSink`), and the player's own while they talk, if
//! they allowed their microphone. Only what comes here is in the recording: everyone else's voice is
//! never mixed for it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use romevi_nui::sound::{Reader, Ring};
use romevi_voice::stages::HeardSink;

use super::heard::moment;
use crate::pages::capture::sight;

/// Whether the player allows this server their own microphone, as their launcher last said.
static OWN_ALLOWED: AtomicBool = AtomicBool::new(false);

/// The launcher says whether the player allows this server their microphone.
pub(crate) fn own_voice(allowed: bool) {
    OWN_ALLOWED.store(allowed, Ordering::Release);
}

/// Where the voice's threads leave their frames.
struct Rings {
    others: Box<Ring>,
    own: Box<Ring>,
    /// Whether the player has to be at the game (false in the tests, which have none).
    needs_sight: bool,
}

impl Rings {
    fn open(&self, at: Instant) -> bool {
        !self.needs_sight || sight::at_the_game(at)
    }
}

impl HeardSink for Rings {
    fn voices(&self, at: Instant, stereo: &[f32]) {
        if self.open(at) {
            self.others.write_stereo(moment(at), stereo);
        }
    }

    fn own(&self, at: Instant, mono: &[f32]) {
        if !OWN_ALLOWED.load(Ordering::Acquire) || !self.open(at) {
            return;
        }
        self.own.write(moment(at), mono.len(), |place| {
            for (frame, sample) in mono.iter().enumerate() {
                place.add(frame, [*sample, *sample]);
            }
        });
    }
}

/// The voices of one recording, while it runs.
pub(super) struct Voices {
    rings: Arc<Rings>,
    others: Reader,
    own: Reader,
}

impl Voices {
    /// The voice engine hands its frames over from now on.
    pub(super) fn listen() -> Self {
        let voices = Self::new(true);
        crate::voice::heard_by(Some(voices.rings.clone()));
        voices
    }

    fn new(needs_sight: bool) -> Self {
        let rings = Arc::new(Rings {
            others: Ring::new(),
            own: Ring::new(),
            needs_sight,
        });
        Self {
            others: Reader::new(&rings.others),
            own: Reader::new(&rings.own),
            rings,
        }
    }

    /// What was heard and said since the last time: when, and left and right in turn.
    pub(super) fn drain(&mut self, others: impl FnMut(u64, &[f32]), own: impl FnMut(u64, &[f32])) {
        self.others.drain(&self.rings.others, others);
        self.own.drain(&self.rings.own, own);
    }

    /// The frames left out: the recording's thread was late.
    pub(super) fn left_out(&self) -> u64 {
        self.rings.others.dropped() + self.rings.own.dropped()
    }
}

impl Drop for Voices {
    fn drop(&mut self) {
        if self.rings.needs_sight {
            crate::voice::heard_by(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(voices: &mut Voices) -> (usize, usize) {
        let (mut others, mut own) = (0, 0);
        voices.drain(
            |_, stereo| others += stereo.len(),
            |_, stereo| own += stereo.len(),
        );
        (others, own)
    }

    #[test]
    fn the_players_own_voice_is_in_it_only_while_they_allow_their_microphone() {
        let mut voices = Voices::new(false);
        let sink = Arc::clone(&voices.rings);
        let say = || {
            sink.own(Instant::now(), &[0.1; 10]);
            sink.voices(Instant::now(), &[0.1; 20]);
        };
        own_voice(false);
        say();
        assert_eq!(heard(&mut voices), (20, 0));
        own_voice(true);
        say();
        assert_eq!(heard(&mut voices), (20, 20));
        own_voice(false);
        say();
        assert_eq!(heard(&mut voices), (20, 0), "taken back");
    }
}
