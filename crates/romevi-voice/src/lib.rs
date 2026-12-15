// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Opt-in proximity speech. The server attaches authenticated seats; packets carry no identity claims.
pub mod client;
pub mod codec;
pub mod control;
#[cfg(windows)]
mod device;
pub mod packet;
pub mod speech;
pub mod worker;

pub const SAMPLE_RATE: usize = 48_000;
pub const FRAME_SAMPLES: usize = 1920;
pub const FRAME_MS: u64 = 40;
pub const MAX_PACKET: usize = 1275;
pub const DEFAULT_RADIUS: f32 = 30.0;

#[derive(Debug, thiserror::Error)]
pub enum VoiceError {
    #[error("invalid voice frame")]
    Frame,
    #[error("voice sender is not positioned in this world")]
    Position,
    #[error("voice rate exceeded")]
    Rate,
    #[error("stale voice sequence")]
    Sequence,
    #[error("voice protocol unavailable or incompatible")]
    Protocol,
    #[error("voice authentication refused")]
    Authentication,
    #[error("audio device failed (code {0})")]
    Device(u32),
    #[error("voice codec failed: {0}")]
    Codec(String),
    #[error("speech service failed: {0}")]
    Speech(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
