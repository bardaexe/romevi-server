// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The microphones voice opens, as a part the engine is given ([`Microphones`]; Windows' own are
//! [`of_windows`]), and which one a recording takes.
//!
//! Voice chat takes Windows' default when the microphone the player chose is not there. A
//! recording does not: the player allowed the microphone they chose, or Windows' default if they
//! chose none. It keeps to the one it began with ([`Kept`]); when that is not there any more, or
//! another took its place (a new default, another choice in the launcher), the recording ends.

use crate::{VoiceError, state::Choice};

/// Why a recording gets no more frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    /// The recording's own microphone is not there, or another took its place.
    Microphone,
    /// The microphone did not open (the player's Windows refuses it) or stopped.
    Failed,
}

/// Which microphone was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// The one the player chose, by its name to Windows ([`Microphones::named`]).
    Chosen(String),
    /// Windows' default, as the player set it: whichever that is at the moment.
    Default,
    /// Windows' default in place of the one the player chose, which is not there.
    StandIn,
}

/// The microphones of a PC.
pub trait Microphones: Send {
    /// The microphone `choice` means now (none: Windows' default), by the name Windows knows it
    /// by; none when it is not there. Nothing is opened.
    fn named(&mut self, choice: Option<&Choice>) -> Option<String>;

    /// Opens the microphone `choice` means. When it is not there, Windows' default is opened if
    /// `stand_in` allows it.
    fn open(
        &mut self,
        choice: Option<&Choice>,
        stand_in: bool,
    ) -> Result<Box<dyn OpenMicrophone>, VoiceError>;
}

/// An open microphone; it closes when dropped.
pub trait OpenMicrophone {
    /// The next frame of `FRAME_SAMPLES` samples.
    fn read(&mut self) -> Result<Vec<i16>, VoiceError>;

    /// Which one it is.
    fn opened(&self) -> &Opened;
}

/// Windows' own microphones.
pub fn of_windows() -> Box<dyn Microphones> {
    Box::new(crate::device::WindowsMicrophones)
}

/// The microphone a recording keeps to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kept {
    /// Not known yet: the first one it hears.
    #[default]
    Open,
    /// The capture worker is asked which one it is.
    Asked,
    /// This one; none: it is not there.
    One(Option<String>),
}

impl Kept {
    /// Whether the recording may hear the microphone `named` now, which it keeps to from then on.
    pub(crate) fn takes(&mut self, named: Option<&str>) -> bool {
        match (&*self, named) {
            (_, None) => false,
            (Kept::One(kept), Some(named)) => kept.as_deref() == Some(named),
            (Kept::Open | Kept::Asked, Some(named)) => {
                *self = Kept::One(Some(named.to_owned()));
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_keeps_to_the_microphone_it_began_with() {
        let mut kept = Kept::default();
        assert!(!kept.takes(None), "a stand-in is nobody's choice");
        assert!(kept.takes(Some("desk")));
        assert!(kept.takes(Some("desk")));
        assert!(!kept.takes(Some("webcam")));
        assert!(!kept.takes(None));
        assert!(kept.takes(Some("desk")), "what it keeps to stays");
        assert!(!Kept::One(None).takes(Some("webcam")), "it was not there");
    }
}
