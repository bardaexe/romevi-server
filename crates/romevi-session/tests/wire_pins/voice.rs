// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The speech samples the wire pins hold (`datagram.voice*`): a game's frame, and the frame the
//! server hands on, heard near, on a channel and through an effect.

use romevi_session::datagram::voice::{self, Heard, Relayed};
use romevi_session::voice_effect::NO_EFFECT;

use crate::common::Pins;

/// The bytes of one short frame of speech.
const SPEECH: [u8; 3] = [0x01, 0x02, 0x03];
/// The frame's number.
const SEQUENCE: u32 = 9;
/// Who spoke it.
const SPEAKER: u64 = 3;
/// How far the near frame carries, in metres.
const RANGE_METRES: f32 = 30.0;
/// Where the server last placed the speaker.
const SPEAKER_AT: [f32; 3] = [10.0, -20.0, 5.0];
/// The effect the last frame is heard through.
const EFFECT: u8 = 3;

/// Pin a frame up and the frame handed on both ways it is heard.
pub(crate) fn pin_voice(pins: &mut Pins) {
    let spoken = voice::speak(SEQUENCE, &SPEECH).unwrap();
    pins.bytes("datagram.voice", &spoken);
    for (name, heard, effect) in [
        (
            "datagram.voice_near",
            Heard::Near {
                range: RANGE_METRES,
                at: SPEAKER_AT,
            },
            NO_EFFECT,
        ),
        ("datagram.voice_channel", Heard::Channel, NO_EFFECT),
        ("datagram.voice_effect", Heard::Channel, EFFECT),
    ] {
        let frame = Relayed {
            speaker: SPEAKER,
            heard,
            sequence: SEQUENCE,
            volume: voice::DEFAULT_VOLUME,
            effect,
            recordable: false,
            speech: &SPEECH,
        };
        let bytes = voice::relay(&frame).unwrap();
        assert_eq!(voice::relayed(&bytes).unwrap(), frame);
        pins.bytes(name, &bytes);
    }
}
