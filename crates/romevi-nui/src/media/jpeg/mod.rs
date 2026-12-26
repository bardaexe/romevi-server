// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Motion JPEG video in pages (an MP4 whose every frame is a JPEG picture, as a screen recording
//! made without an H.264 encoder is): decoded by ROME VI's own GStreamer element,
//! `romevijpegdec`, on every PC, Wine and Windows N editions included. The host's GStreamer
//! ships no JPEG decoder of its own. Each picture is decoded on its own ([`picture`]); the
//! element ([`register`], feature `media`) hands the pictures to the page's video.

pub mod picture;

#[cfg(feature = "media")]
mod element;

#[cfg(feature = "media")]
pub use element::{NAME, notes, register};
