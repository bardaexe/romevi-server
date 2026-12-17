// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Other players' body poses: the bones an animation moved, as the player's own game drew them,
//! and the clips it played, on a datagram lane of their own ([`crate::datagram::BODY_POSE`]).
//!
//! A person's skeleton has some 560 bones that every body of its model shares. An animation
//! moves some 80 to 130 of them; the game works out the rest (muscles, joints, clothes) from
//! those. A pose carries the moved ones: each one's turn against its parent, and the place of a
//! few (the base of the body, and bones that shift). The game that shows it writes them into the
//! stand-in's skeleton before working out the rest, so the stand-in moves as the player did.
//!
//! Every pose names its rig ([`Rig`]: the model, how many bones it shares, a print of their
//! parents). A game shows a pose only on a body of the same rig; any other keeps its own
//! animation. The world place stays the movement's (`crate::state`): a pose is the body against
//! itself.
//!
//! The wire form ([`BodyPose::encode`], [`BodyPose::decode`]), every number little-endian:
//!
//! ```text
//! [0..4]    model     u32, the model's hash
//! [4..6]    bones     u16, the bones the rig shares, 1..=MAX_BONES
//! [6..10]   print     u32, the rig's print
//! [10..14]  sampled   u32, the sender's clock when it was read, in milliseconds (wrapping)
//! [14..]    mask      one bit a bone (bone 0 in the low bit of the first byte): the bone's
//!                     turn follows; bits past the last bone are 0
//!           turns     6 bytes each, in the bones' order (`codec::pack_turn`)
//!           places    a count (u8, at most MAX_PLACES), then the bone (u16) and its place
//!                     against its parent in millimetres (three i16) each
//!           clips     a count (u8, at most MAX_CLIPS), then the dictionary and the clip
//!                     (u32 each), the phase (u16) and the rate (i16) each
//! ```
//!
//! The first [`REQUIRED_TURNS`] bones' turns and the first [`REQUIRED_PLACES`] bones' places are
//! in every pose: without them there is no body to put the rest on. A turn that cannot be a
//! rotation is dropped on its own; a pose without its required bones is refused whole.
//!
//! What a game does with the poses that come: [`lane::Inbox`] keeps the newest of each player,
//! and [`playback::Playback`] shows each player's at the delay their movement is drawn at.

mod codec;
pub mod lane;
pub mod playback;
#[cfg(test)]
mod tests;

pub use codec::{pack_turn, unpack_turn};

use crate::clip::Clip;

/// The most bones a rig may share and still be sent.
pub const MAX_BONES: u16 = 4095;
/// The most bones whose places one pose carries.
pub const MAX_PLACES: usize = 6;
/// The most clips one pose carries.
pub const MAX_CLIPS: usize = 3;
/// The bones whose turns every pose carries: the body's base and the bones it hangs from.
pub const REQUIRED_TURNS: u16 = 4;
/// The bones whose places every pose carries.
pub const REQUIRED_PLACES: u16 = 2;
/// The fixed part of a pose: the model, the bone count, the print and the time read.
pub const HEADER: usize = 14;
/// A turn's bytes on the wire.
pub const TURN_BYTES: usize = 6;
/// A place's bytes: the bone and three millimetre counts.
pub const PLACE_BYTES: usize = 8;
/// A clip's bytes: the dictionary, the clip, the phase and the rate.
pub const CLIP_BYTES: usize = 12;
/// The largest pose: what one datagram of the lane holds once the server names its sender.
pub const MAX_BODY_POSE: usize = crate::datagram::CHUNK - lane::SENDER_BYTES;
/// Millimetres in a metre: a place's unit on the wire.
pub const MILLIMETRES: f32 = 1000.0;
/// The farthest a place may be from its parent, either way on each axis, in metres: what an
/// `i16` of millimetres holds.
pub const PLACE_LIMIT: f32 = i16::MAX as f32 / MILLIMETRES;

/// The skeleton a pose was read from: only a body with the same one may show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rig {
    /// The model's hash.
    pub model: u32,
    /// How many bones every body of the model has.
    pub bones: u16,
    /// A print of those bones' parents.
    pub print: u32,
}

/// One bone's turn against its parent: a unit rotation `[x, y, z, w]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub bone: u16,
    pub rotation: [f32; 4],
}

/// One bone's place against its parent, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub bone: u16,
    pub offset: [f32; 3],
}

/// A body pose: what a player's game drew, for the stand-ins of that player in other games.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyPose {
    pub rig: Rig,
    /// The sender's clock when it was read, in milliseconds (wrapping).
    pub sampled: u32,
    /// The turns sent, in the bones' order, each bone once.
    pub turns: Vec<Turn>,
    /// The places sent, each bone once.
    pub places: Vec<Place>,
    /// The clips the player's body played, the latest started first. Their source is
    /// [`crate::clip::ClipSource::Observed`] and their flags 0: the lane does not carry them.
    pub clips: Vec<Clip>,
}

/// How many turns a pose of a rig of `bones` bones holds besides `places` places and `clips`
/// clips: what a sender may choose.
pub fn turns_that_fit(bones: u16, places: usize, clips: usize) -> usize {
    let fixed = HEADER
        + mask_bytes(bones)
        + 1
        + places * PLACE_BYTES
        + 1
        + clips.min(MAX_CLIPS) * CLIP_BYTES;
    MAX_BODY_POSE.saturating_sub(fixed) / TURN_BYTES
}

/// The bytes of a rig's mask: one bit a bone.
pub fn mask_bytes(bones: u16) -> usize {
    usize::from(bones).div_ceil(u8::BITS as usize)
}
