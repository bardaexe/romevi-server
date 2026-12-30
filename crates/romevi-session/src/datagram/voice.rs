// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The `VOICE` lane: one datagram for each 40 ms frame of speech, each way, never answered and
//! never sent again. A lost frame is a moment of silence.
//!
//! A game's frame is the header (lane 2, no flags, the frame's sequence, part 0 of 1) and the
//! Opus bytes. The server hands it to each player who hears it with what the game needs to play
//! it (the header's answer flag set, the speaker's sequence kept):
//!
//! ```text
//! [8..16]  speaker   u64 little-endian, the player who spoke
//! [16]     how       0 = near (positioned, fading out at the range), 1 = on a channel; and bit 7
//!                    (0x80) when the speaker lets this server record their voice: only then may a
//!                    recording of the listener's game hold this frame
//! [17..21] range     f32 little-endian, metres: how far the voice carries (0 on a channel)
//! [21..33] at        3 × f32 little-endian, metres: where the speaker is (0 on a channel)
//! [33]     volume    0 to 200: how loud this listener hears this speaker, in percent, as a
//!                    resource set it (100 by default)
//! [34]     effect    0 = none, 1 to 64: the voice effect this listener hears this frame through
//!                    ([`crate::voice_effect`]), as the server chose it for this frame
//! [35..]   the Opus bytes
//! ```
//!
//! A near voice carries where its speaker is, so the game places it there whether or not it
//! shows the speaker: a speaker behind a wall is heard from the right place, and no entity is
//! sent for them. It tells only where a voice is, which the ear knows too.
use super::{CHUNK, HEADER, Packet, VOICE, decode, encode};
use crate::Error;
use crate::voice_effect::MAX_EFFECTS;

/// What the server puts before the Opus bytes of a frame it hands on.
pub const RELAYED_HEADER: usize = 27;
/// The game's voice calls an in-game function makes, through the script runtime's bridge to the
/// game (its voice operation), by number: how this game hears another player, and who it plays.
/// Each takes a player's id first (0 where the call says so). Nothing of them goes over the
/// network.
pub mod local {
    /// `(player, muted)`: this game no longer plays the player (or again); answers true.
    pub const SET_MUTED: u64 = 1;
    /// `(player)`: whether this game mutes the player.
    pub const MUTED: u64 = 2;
    /// `(player, percent)`: how loud this game plays the player, 0 to
    /// [`MAX_VOLUME`](super::MAX_VOLUME); answers whether it was taken.
    pub const SET_VOLUME: u64 = 3;
    /// `(player)`: how loud this game plays the player, in percent.
    pub const VOLUME: u64 = 4;
    /// `(player)`: whether this game plays the player's voice now; player 0 asks whether the
    /// local player's own voice goes out now.
    pub const TALKING: u64 = 5;
    /// `(0)`: the ids of the other players whose voice this game plays now, ascending, as one
    /// list.
    pub const TALKERS: u64 = 6;
}

/// The loudest a resource may make one speaker for one listener, in percent.
pub const MAX_VOLUME: u8 = 200;
/// How loud a speaker is heard when no resource said otherwise, in percent.
pub const DEFAULT_VOLUME: u8 = 100;
/// The most Opus bytes one frame of speech may carry, either way.
pub const MAX_SPEECH: usize = CHUNK - RELAYED_HEADER;
/// `how`: heard near the speaker.
const NEAR: u8 = 0;
/// `how`: heard on a channel.
const CHANNEL: u8 = 1;
/// The bit of `how` that says the speaker lets the server record their voice.
const RECORDABLE: u8 = 0x80;
/// Where the payload's parts start: the way it is heard, the range, the place, the volume.
const HOW_AT: usize = 8;
const RANGE_AT: usize = 9;
const PLACE_AT: usize = 13;
const VOLUME_AT: usize = 25;
const EFFECT_AT: usize = 26;

/// How a listener hears a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    /// Near the speaker, who is at `at` and carries `range` metres: placed and faded by
    /// distance.
    Near { range: f32, at: [f32; 3] },
    /// On a channel both are in: at full volume, wherever the speaker is.
    Channel,
}

/// A frame of speech as a listener's game receives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Relayed<'a> {
    pub speaker: u64,
    pub heard: Heard,
    pub sequence: u32,
    /// How loud this listener hears this speaker, in percent (0 to [`MAX_VOLUME`]).
    pub volume: u8,
    /// The id of the effect this listener hears this frame through (1 to [`MAX_EFFECTS`]), or
    /// [`NO_EFFECT`](crate::voice_effect::NO_EFFECT).
    pub effect: u8,
    /// The speaker lets this server record their voice.
    pub recordable: bool,
    pub speech: &'a [u8],
}

/// The datagram of a game's frame `sequence` (not 0) of 1 to [`MAX_SPEECH`] Opus bytes.
pub fn speak(sequence: u32, speech: &[u8]) -> Result<Vec<u8>, Error> {
    if speech.is_empty() || speech.len() > MAX_SPEECH {
        return Err(Error::BadFrame);
    }
    encode(&Packet {
        lane: VOICE,
        response: false,
        sequence,
        part: 0,
        count: 1,
        payload: speech,
    })
}

/// A game's frame, as the server reads it: its sequence and Opus bytes.
pub fn spoken<'a>(packet: &Packet<'a>) -> Result<(u32, &'a [u8]), Error> {
    if packet.lane != VOICE
        || packet.response
        || packet.payload.is_empty()
        || packet.payload.len() > MAX_SPEECH
    {
        return Err(Error::BadFrame);
    }
    Ok((packet.sequence, packet.payload))
}

/// The datagram that hands `frame` to a listener.
pub fn relay(frame: &Relayed<'_>) -> Result<Vec<u8>, Error> {
    if frame.speech.is_empty()
        || frame.speech.len() > MAX_SPEECH
        || frame.volume > MAX_VOLUME
        || frame.effect > MAX_EFFECTS
    {
        return Err(Error::BadFrame);
    }
    let (how, range, at) = match frame.heard {
        Heard::Near { range, at } if usable(range, at) => (NEAR, range, at),
        Heard::Near { .. } => return Err(Error::BadFrame),
        Heard::Channel => (CHANNEL, 0.0, [0.0; 3]),
    };
    let mut payload = Vec::with_capacity(RELAYED_HEADER + frame.speech.len());
    payload.extend_from_slice(&frame.speaker.to_le_bytes());
    payload.push(if frame.recordable {
        how | RECORDABLE
    } else {
        how
    });
    payload.extend_from_slice(&range.to_le_bytes());
    for axis in at {
        payload.extend_from_slice(&axis.to_le_bytes());
    }
    payload.push(frame.volume);
    payload.push(frame.effect);
    payload.extend_from_slice(frame.speech);
    encode(&Packet {
        lane: VOICE,
        response: true,
        sequence: frame.sequence,
        part: 0,
        count: 1,
        payload: &payload,
    })
}

/// A datagram the server handed on, as the listener's game reads it; anything else is refused.
pub fn relayed(bytes: &[u8]) -> Result<Relayed<'_>, Error> {
    let packet = decode(bytes)?;
    let payload = packet.payload;
    if packet.lane != VOICE || !packet.response || payload.len() <= RELAYED_HEADER {
        return Err(Error::BadFrame);
    }
    let speaker = u64::from_le_bytes(payload[..HOW_AT].try_into().map_err(|_| Error::BadFrame)?);
    let float = |from: usize| -> Result<f32, Error> {
        let bytes = payload[from..from + 4].try_into();
        Ok(f32::from_le_bytes(bytes.map_err(|_| Error::BadFrame)?))
    };
    let range = float(RANGE_AT)?;
    let at = [float(PLACE_AT)?, float(PLACE_AT + 4)?, float(PLACE_AT + 8)?];
    let recordable = payload[HOW_AT] & RECORDABLE != 0;
    let heard = match payload[HOW_AT] & !RECORDABLE {
        NEAR if usable(range, at) => Heard::Near { range, at },
        CHANNEL => Heard::Channel,
        _ => return Err(Error::BadFrame),
    };
    let (volume, effect) = (payload[VOLUME_AT], payload[EFFECT_AT]);
    if speaker == 0 || volume > MAX_VOLUME || effect > MAX_EFFECTS {
        return Err(Error::BadFrame);
    }
    Ok(Relayed {
        speaker,
        heard,
        sequence: packet.sequence,
        volume,
        effect,
        recordable,
        speech: &payload[RELAYED_HEADER..],
    })
}

/// Whether a near voice's range and place can be heard: a range above 0, every number finite.
fn usable(range: f32, at: [f32; 3]) -> bool {
    range.is_finite() && range > 0.0 && at.iter().all(|axis| axis.is_finite())
}

/// Whether a datagram is of the `VOICE` lane, by its first byte.
pub fn is_voice(bytes: &[u8]) -> bool {
    bytes.first() == Some(&VOICE) && bytes.len() >= HEADER
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice_effect::NO_EFFECT;

    #[test]
    fn a_frame_goes_up_and_comes_down_with_who_spoke_and_how() {
        let up = speak(7, b"opus").unwrap();
        assert_eq!(&up[..HEADER], &[VOICE, 0, 7, 0, 0, 0, 0, 1]);
        assert!(is_voice(&up));
        let packet = decode(&up).unwrap();
        assert_eq!(spoken(&packet).unwrap(), (7, &b"opus"[..]));

        let near = Relayed {
            speaker: 3,
            heard: Heard::Near {
                range: 8.5,
                at: [1.0, -2.0, 30.5],
            },
            sequence: 7,
            volume: 150,
            effect: NO_EFFECT,
            recordable: false,
            speech: b"opus",
        };
        let down = relay(&near).unwrap();
        assert_eq!(&down[..HEADER], &[VOICE, 1, 7, 0, 0, 0, 0, 1]);
        assert_eq!(&down[HEADER..HEADER + 9], &[3, 0, 0, 0, 0, 0, 0, 0, NEAR]);
        assert_eq!(relayed(&down).unwrap(), near);
        let radio = Relayed {
            heard: Heard::Channel,
            effect: MAX_EFFECTS,
            ..near.clone()
        };
        assert_eq!(relayed(&relay(&radio).unwrap()).unwrap(), radio);
        // A frame going down is not one going up, and the reverse.
        assert!(spoken(&decode(&down).unwrap()).is_err());
        assert!(relayed(&up).is_err());
    }

    #[test]
    fn frames_out_of_bounds_are_refused() {
        let most = vec![1; MAX_SPEECH];
        assert_eq!(
            speak(1, &most).unwrap().len(),
            super::super::MAX_DATAGRAM - RELAYED_HEADER
        );
        assert!(speak(1, &[1; MAX_SPEECH + 1]).is_err());
        assert!(speak(1, &[]).is_err());
        assert!(speak(0, b"x").is_err());
        let frame = |heard| Relayed {
            speaker: 3,
            heard,
            sequence: 1,
            volume: DEFAULT_VOLUME,
            effect: NO_EFFECT,
            recordable: false,
            speech: &most,
        };
        let down = relay(&frame(Heard::Channel)).unwrap();
        assert_eq!(down.len(), super::super::MAX_DATAGRAM);
        let near = |range, at| Heard::Near { range, at };
        for heard in [
            near(0.0, [0.0; 3]),
            near(f32::NAN, [0.0; 3]),
            near(-1.0, [0.0; 3]),
            near(10.0, [0.0, f32::INFINITY, 0.0]),
        ] {
            assert!(relay(&frame(heard)).is_err(), "{heard:?}");
        }
        // Speech in more than one part, an unknown way of hearing, or speaker 0.
        let mut parts = down.clone();
        parts[7] = 2;
        assert!(decode(&parts).is_err());
        let mut how = down.clone();
        how[HEADER + HOW_AT] = 2;
        assert!(relayed(&how).is_err());
        let mut nobody = down.clone();
        nobody[HEADER..HEADER + HOW_AT].fill(0);
        assert!(relayed(&nobody).is_err());
        // Louder than a resource may make a voice.
        let mut loud = down.clone();
        loud[HEADER + VOLUME_AT] = MAX_VOLUME + 1;
        assert!(relayed(&loud).is_err());
        assert!(
            relay(&Relayed {
                volume: MAX_VOLUME + 1,
                ..frame(Heard::Channel)
            })
            .is_err()
        );
        // An effect past the most a server has.
        let mut unknown = down;
        unknown[HEADER + EFFECT_AT] = MAX_EFFECTS + 1;
        assert!(relayed(&unknown).is_err());
        assert!(
            relay(&Relayed {
                effect: MAX_EFFECTS + 1,
                ..frame(Heard::Channel)
            })
            .is_err()
        );
    }

    #[test]
    fn a_frame_says_whether_its_speaker_may_be_recorded_however_it_is_heard() {
        let near = Heard::Near {
            range: 8.5,
            at: [1.0, 2.0, 3.0],
        };
        for heard in [near, Heard::Channel] {
            for recordable in [false, true] {
                let frame = Relayed {
                    speaker: 3,
                    heard,
                    sequence: 7,
                    volume: 100,
                    effect: NO_EFFECT,
                    recordable,
                    speech: b"opus",
                };
                assert_eq!(relayed(&relay(&frame).unwrap()).unwrap(), frame);
            }
        }
    }
}
