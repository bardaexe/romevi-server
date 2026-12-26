// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Proximity voice: players hear the players near them, and those on the channels they share.
//!
//! The game sends each 40 ms Opus frame of its speech as a datagram of the `VOICE` lane of its
//! connection to the server, and the server hands each frame on at once to everyone who hears
//! it ([`client`], [`packet`]). The server decides who hears whom and how far each voice
//! carries; the game only fades and pans what it receives by distance and direction
//! ([`codec::gains`]), and plays what comes on a channel as it is. A frame the server says is
//! heard through an effect (a radio's thin sound, a muffled voice, an echo) goes through it
//! first ([`effects`]); without one a voice stays as it is.
//!
//! The game side ([`engine`]) is a set of background workers (capture, receive, playback)
//! that the game's own threads drive through a small shared state ([`state::Voice`]) without
//! ever waiting on a device or the network. What the game does to speech on its way (noise
//! suppression, telling speech from silence) it brings as [`stages`]. Audio devices are
//! Windows' own (WinMM): the ones the player chose in the launcher, or Windows' default.
//!
//! A recording of the microphone (`player:RecordVoice`) is written as an Ogg Opus clip
//! ([`clip`]) from the frames the capture worker hands to a [`stages::RecordSink`], and only from
//! the microphone the player chose ([`microphone`]).
//!
//! Local companion speech (speech recognition and synthesis for an in-game companion) is not
//! part of this crate.

pub mod client;
pub mod clip;
pub mod codec;
mod device;
pub mod effects;
pub mod engine;
pub mod microphone;
pub mod packet;
mod speech;
pub mod stages;
pub mod state;
pub mod wav;

/// Samples a second, captured, sent and played.
pub const SAMPLE_RATE: u32 = 48_000;
/// One frame of audio: what one packet carries.
pub const FRAME_MS: u32 = 40;
/// Samples (a channel) in one frame: 40 ms at 48 kHz.
pub const FRAME_SAMPLES: usize = 1920;
/// The most bytes one Opus frame may take: what one datagram carries (at the voice's bitrate a
/// frame takes about 160).
pub const MAX_PACKET: usize = romevi_session::datagram::voice::MAX_SPEECH;

/// Everything that can go wrong with voice.
#[derive(Debug, thiserror::Error)]
pub enum VoiceError {
    /// A line, packet or sample buffer that is malformed or out of bounds.
    #[error("malformed or oversized voice data")]
    Frame,
    /// No usable world position to hear from or speak at, or a radius out of range.
    #[error("no usable world position for voice")]
    Position,
    /// Too many packets in one second.
    #[error("voice packets are coming too fast")]
    Rate,
    /// A packet that is not newer than the last one taken from its speaker.
    #[error("a replayed or stale voice packet")]
    Sequence,
    /// The other side speaks another version, or not this protocol at all.
    #[error("the server does not speak this voice protocol")]
    Protocol,
    /// The server refused the seat (or has no voice).
    #[error("the server refused voice for this seat")]
    Authentication,
    /// An audio device call failed with this system error code.
    #[error("audio device error {0}")]
    Device(u32),
    /// The Opus encoder or decoder failed.
    #[error("voice codec error: {0}")]
    Codec(String),
    /// Voice could not start.
    #[error("voice could not start: {0}")]
    Start(String),
    /// The connection failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
