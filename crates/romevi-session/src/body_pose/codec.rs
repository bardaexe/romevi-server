// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A body pose's bytes: written and read, every value checked.

use std::f32::consts::FRAC_1_SQRT_2;

use super::{
    BodyPose, CLIP_BYTES, HEADER, MAX_BODY_POSE, MAX_BONES, MAX_CLIPS, MAX_PLACES, MILLIMETRES,
    PLACE_LIMIT, Place, REQUIRED_PLACES, REQUIRED_TURNS, Rig, TURN_BYTES, Turn, mask_bytes,
};
use crate::Error;
use crate::clip::{Clip, ClipSource};

/// Bits of each of the three parts of a turn that are kept.
const PART_BITS: u32 = 15;
/// The largest number a kept part's bits hold.
const PART_STEPS: f32 = ((1u32 << PART_BITS) - 1) as f32;
/// Where the number of the part left out sits: right after the three kept.
const LEFT_OUT_SHIFT: u32 = 3 * PART_BITS;
/// The bits of a packed turn that are used: three parts and the two-bit number.
const USED_BITS: u32 = LEFT_OUT_SHIFT + 2;
/// The two bits naming the part left out.
const LEFT_OUT_MASK: u64 = 0b11;
/// How much larger than the rebuilt largest part a kept part may read before the turn is not a
/// rotation: the rounding of 15 bits, with room.
const TIE_TOLERANCE: f32 = 0.01;
/// A rotation whose squared length is this far from 1 is not one.
const UNIT_TOLERANCE: f32 = 0.2;

/// A unit rotation `[x, y, z, w]` in six bytes. The part of largest size is left out (it follows
/// from the other three, made positive by turning the rotation to its equal opposite); the other
/// three, each at most 1/√2 in size, are kept in [`PART_BITS`] bits each, and the number of the
/// part left out in two bits after them. A rotation not of unit length is made so first.
pub fn pack_turn(rotation: [f32; 4]) -> [u8; 6] {
    let length = rotation.iter().map(|part| part * part).sum::<f32>().sqrt();
    let unit = if length.is_finite() && length > 0.0 {
        rotation.map(|part| part / length)
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let largest = (0..4)
        .max_by(|&a, &b| unit[a].abs().total_cmp(&unit[b].abs()))
        .unwrap_or(3);
    let sign = if unit[largest] < 0.0 { -1.0 } else { 1.0 };
    let mut bits = 0u64;
    for (slot, part) in (0..4).filter(|&part| part != largest).enumerate() {
        let scaled = (unit[part] * sign / FRAC_1_SQRT_2).clamp(-1.0, 1.0);
        let steps = ((scaled + 1.0) / 2.0 * PART_STEPS).round() as u64;
        bits |= steps << (slot as u32 * PART_BITS);
    }
    bits |= (largest as u64) << LEFT_OUT_SHIFT;
    let bytes = bits.to_le_bytes();
    [bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5]]
}

/// The rotation [`pack_turn`] wrote, or none when the bytes cannot be one: bits past the used
/// ones set, or a kept part larger than the part rebuilt as the largest.
pub fn unpack_turn(packed: [u8; 6]) -> Option<[f32; 4]> {
    let mut bytes = [0u8; 8];
    bytes[..6].copy_from_slice(&packed);
    let bits = u64::from_le_bytes(bytes);
    if bits >> USED_BITS != 0 {
        return None;
    }
    let largest = ((bits >> LEFT_OUT_SHIFT) & LEFT_OUT_MASK) as usize;
    let mut rotation = [0.0f32; 4];
    let mut kept = 0.0f32;
    for (slot, part) in (0..4).filter(|&part| part != largest).enumerate() {
        let steps = (bits >> (slot as u32 * PART_BITS)) & u64::from(PART_STEPS as u32);
        let value = (steps as f32 / PART_STEPS * 2.0 - 1.0) * FRAC_1_SQRT_2;
        rotation[part] = value;
        kept += value * value;
    }
    rotation[largest] = (1.0 - kept).max(0.0).sqrt();
    let odd = rotation
        .iter()
        .any(|part| part.abs() > rotation[largest] + TIE_TOLERANCE);
    (!odd).then_some(rotation)
}

impl BodyPose {
    /// The pose's bytes. Refused: a rig of no bones or more than [`MAX_BONES`], a bone past the
    /// rig's, a bone twice, a required bone missing, a turn that is not a rotation, a place
    /// past [`PLACE_LIMIT`] or not finite, more than [`MAX_PLACES`] places or [`MAX_CLIPS`]
    /// clips, a clip no game may act on, or more than [`MAX_BODY_POSE`] bytes in all.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        self.check()?;
        let bones = self.rig.bones;
        let mut out = Vec::with_capacity(MAX_BODY_POSE);
        out.extend_from_slice(&self.rig.model.to_le_bytes());
        out.extend_from_slice(&bones.to_le_bytes());
        out.extend_from_slice(&self.rig.print.to_le_bytes());
        out.extend_from_slice(&self.sampled.to_le_bytes());
        let mut mask = vec![0u8; mask_bytes(bones)];
        let mut turns = self.turns.clone();
        turns.sort_by_key(|turn| turn.bone);
        for turn in &turns {
            mask[usize::from(turn.bone / 8)] |= 1 << (turn.bone % 8);
        }
        out.extend_from_slice(&mask);
        for turn in &turns {
            out.extend_from_slice(&pack_turn(turn.rotation));
        }
        out.push(self.places.len() as u8);
        for place in &self.places {
            out.extend_from_slice(&place.bone.to_le_bytes());
            for axis in place.offset {
                let millimetres = (axis * MILLIMETRES).round() as i16;
                out.extend_from_slice(&millimetres.to_le_bytes());
            }
        }
        out.push(self.clips.len() as u8);
        for clip in &self.clips {
            out.extend_from_slice(&clip.dictionary.to_le_bytes());
            out.extend_from_slice(&clip.clip.to_le_bytes());
            out.extend_from_slice(&clip.phase.to_le_bytes());
            out.extend_from_slice(&clip.rate.to_le_bytes());
        }
        if out.len() > MAX_BODY_POSE {
            return Err(Error::BadFrame);
        }
        Ok(out)
    }

    /// What [`BodyPose::encode`] refuses.
    fn check(&self) -> Result<(), Error> {
        let bones = self.rig.bones;
        let within = |bone: u16| bone < bones;
        let unique = |list: &mut Vec<u16>| {
            list.sort_unstable();
            list.windows(2).all(|pair| pair[0] != pair[1])
        };
        let mut turned: Vec<u16> = self.turns.iter().map(|turn| turn.bone).collect();
        let mut placed: Vec<u16> = self.places.iter().map(|place| place.bone).collect();
        let fine = (1..=MAX_BONES).contains(&bones)
            && turned.iter().chain(&placed).all(|&bone| within(bone))
            && unique(&mut turned)
            && unique(&mut placed)
            && (0..REQUIRED_TURNS.min(bones)).all(|bone| turned.binary_search(&bone).is_ok())
            && (0..REQUIRED_PLACES.min(bones)).all(|bone| placed.binary_search(&bone).is_ok())
            && self.turns.iter().all(|turn| rotation(turn.rotation))
            && self.places.len() <= MAX_PLACES
            && self.places.iter().all(|place| placeable(place.offset))
            && self.clips.len() <= MAX_CLIPS
            && self.clips.iter().all(Clip::valid);
        if fine { Ok(()) } else { Err(Error::BadFrame) }
    }

    /// Read a pose; anything out of the layout's bounds or the checks [`BodyPose::encode`] makes
    /// is refused, but a single turn that is not a rotation is dropped (not one the first
    /// [`REQUIRED_TURNS`]: then the pose goes).
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if !(HEADER..=MAX_BODY_POSE).contains(&bytes.len()) {
            return Err(Error::BadFrame);
        }
        let mut input = Input(bytes);
        let rig = Rig {
            model: input.u32()?,
            bones: input.u16()?,
            print: input.u32()?,
        };
        let sampled = input.u32()?;
        if !(1..=MAX_BONES).contains(&rig.bones) {
            return Err(Error::BadFrame);
        }
        let turns = turns(&mut input, rig.bones)?;
        let places = places(&mut input, rig.bones)?;
        let clips = clips(&mut input)?;
        if !input.0.is_empty() {
            return Err(Error::BadFrame);
        }
        let pose = BodyPose {
            rig,
            sampled,
            turns,
            places,
            clips,
        };
        pose.check()?;
        Ok(pose)
    }
}

/// Whether a turn is near enough a unit rotation to send.
fn rotation(turn: [f32; 4]) -> bool {
    let squared = turn.iter().map(|part| part * part).sum::<f32>();
    turn.iter().all(|part| part.is_finite()) && (squared - 1.0).abs() <= UNIT_TOLERANCE
}

/// Whether a place fits the wire.
fn placeable(offset: [f32; 3]) -> bool {
    offset
        .iter()
        .all(|axis| axis.is_finite() && axis.abs() <= PLACE_LIMIT)
}

/// The mask and the turns after it.
fn turns(input: &mut Input<'_>, bones: u16) -> Result<Vec<Turn>, Error> {
    let mask = input.take(mask_bytes(bones))?;
    let spare = (mask.len() * 8) as u16 - bones;
    if spare > 0 && mask[mask.len() - 1] >> (8 - spare) != 0 {
        return Err(Error::BadFrame);
    }
    let mut turns = Vec::new();
    for bone in 0..bones {
        if mask[usize::from(bone / 8)] & (1 << (bone % 8)) == 0 {
            continue;
        }
        let packed: [u8; TURN_BYTES] = input
            .take(TURN_BYTES)?
            .try_into()
            .map_err(|_| Error::BadFrame)?;
        match unpack_turn(packed) {
            Some(rotation) => turns.push(Turn { bone, rotation }),
            None if bone < REQUIRED_TURNS => return Err(Error::BadFrame),
            None => {}
        }
    }
    Ok(turns)
}

/// The places' count and the places.
fn places(input: &mut Input<'_>, bones: u16) -> Result<Vec<Place>, Error> {
    let count = usize::from(input.u8()?);
    if count > MAX_PLACES {
        return Err(Error::BadFrame);
    }
    let mut places = Vec::with_capacity(count);
    for _ in 0..count {
        let bone = input.u16()?;
        if bone >= bones {
            return Err(Error::BadFrame);
        }
        let mut offset = [0.0f32; 3];
        for axis in &mut offset {
            *axis = f32::from(input.i16()?) / MILLIMETRES;
        }
        places.push(Place { bone, offset });
    }
    Ok(places)
}

/// The clips' count and the clips.
fn clips(input: &mut Input<'_>) -> Result<Vec<Clip>, Error> {
    let count = usize::from(input.u8()?);
    if count > MAX_CLIPS || input.0.len() != count * CLIP_BYTES {
        return Err(Error::BadFrame);
    }
    let mut clips = Vec::with_capacity(count);
    for _ in 0..count {
        clips.push(Clip {
            dictionary: input.u32()?,
            clip: input.u32()?,
            phase: input.u16()?,
            rate: input.i16()?,
            flags: 0,
            source: ClipSource::Observed,
        });
    }
    Ok(clips)
}

/// The bytes still to read.
struct Input<'a>(&'a [u8]);

impl<'a> Input<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], Error> {
        if self.0.len() < count {
            return Err(Error::BadFrame);
        }
        let (taken, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?.try_into().map_err(|_| Error::BadFrame)
    }

    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.array::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, Error> {
        self.array().map(u16::from_le_bytes)
    }

    fn i16(&mut self) -> Result<i16, Error> {
        self.array().map(i16::from_le_bytes)
    }

    fn u32(&mut self) -> Result<u32, Error> {
        self.array().map(u32::from_le_bytes)
    }
}
