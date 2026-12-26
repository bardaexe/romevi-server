// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! H.264 as an encoder gives it (the byte stream of ITU-T H.264 Annex B: units after start
//! codes) and as MP4 keeps it (ISO/IEC 14496-15: each unit after its length, the parameter sets
//! in the track's `avcC`).

/// The low bits of a unit's first byte that say its type (ITU-T H.264, 7.3.1).
const TYPE_BITS: u8 = 0x1F;
/// A slice of a key frame (an IDR picture).
const KEY_SLICE: u8 = 5;
/// A sequence parameter set.
const SPS: u8 = 7;
/// A picture parameter set.
const PPS: u8 = 8;
/// An access unit delimiter: MP4 keeps none.
const DELIMITER: u8 = 9;
/// The bytes a unit's length takes in a sample (`avcC`'s `lengthSizeMinusOne` is this less one).
const LENGTH_BYTES: usize = 4;
/// `avcC`'s fixed first byte: configuration version 1.
const CONFIGURATION_VERSION: u8 = 1;
/// `avcC`'s byte with six reserved bits set and the length size less one (3: four bytes).
const LENGTH_SIZE_BYTE: u8 = 0xFC | (LENGTH_BYTES as u8 - 1);
/// `avcC`'s byte with three reserved bits set and one sequence parameter set.
const ONE_SPS_BYTE: u8 = 0xE0 | 1;
/// The profiles past which `avcC` carries the chroma and bit-depth bytes (ISO/IEC 14496-15,
/// 5.3.3.1.2): High (100) and above; Baseline (66), Main (77) and Extended (88) do not.
const PROFILES_WITHOUT_EXTENSION: [u8; 3] = [66, 77, 88];
/// The extension's bytes for 4:2:0 at 8 bits (what NV12 is), reserved bits set, and no
/// sequence parameter set extensions.
const EXTENSION_420_8BIT: [u8; 4] = [0xFC | 1, 0xF8, 0xF8, 0];
/// Where a sequence parameter set keeps its profile, its constraints and its level.
const SPS_PROFILE_AT: usize = 1;
const SPS_LEVEL_AT: usize = 3;

/// The units of `stream`, an Annex B byte stream, without their start codes.
pub(super) fn units(stream: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut at = 0;
    while at + 3 <= stream.len() {
        if stream[at..at + 3] == [0, 0, 1] {
            starts.push(at + 3);
            at += 3;
        } else {
            at += 1;
        }
    }
    let mut units = Vec::with_capacity(starts.len());
    for (index, &start) in starts.iter().enumerate() {
        let mut end = starts.get(index + 1).map_or(stream.len(), |next| next - 3);
        // A four-byte start code's leading zero, and zeros that trail a unit, are not its own.
        while end > start && stream[end - 1] == 0 {
            end -= 1;
        }
        if end > start {
            units.push(&stream[start..end]);
        }
    }
    units
}

fn kind(unit: &[u8]) -> u8 {
    unit.first().map_or(0, |byte| byte & TYPE_BITS)
}

/// An access unit as an MP4 sample: its units after their lengths, without the parameter sets
/// and delimiters; and whether it is a key frame.
pub(super) fn sample(stream: &[u8]) -> (Vec<u8>, bool) {
    let mut bytes = Vec::with_capacity(stream.len());
    let mut key = false;
    for unit in units(stream) {
        match kind(unit) {
            SPS | PPS | DELIMITER => continue,
            KEY_SLICE => key = true,
            _ => {}
        }
        let length = u32::try_from(unit.len()).unwrap_or(u32::MAX);
        bytes.extend_from_slice(&length.to_be_bytes());
        bytes.extend_from_slice(unit);
    }
    (bytes, key)
}

/// The encoder's parameter sets, which the track's `avcC` carries: learnt from the encoder's
/// header or from its first key frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParameterSets {
    sps: Option<Vec<u8>>,
    pps: Option<Vec<u8>>,
}

impl ParameterSets {
    /// Keep the parameter sets in `stream` (an Annex B byte stream), the first of each kind.
    pub fn learn(&mut self, stream: &[u8]) {
        for unit in units(stream) {
            match kind(unit) {
                SPS if unit.len() > SPS_LEVEL_AT => {
                    self.sps.get_or_insert_with(|| unit.to_vec());
                }
                PPS => {
                    self.pps.get_or_insert_with(|| unit.to_vec());
                }
                _ => {}
            }
        }
    }

    /// Whether both are known.
    pub fn ready(&self) -> bool {
        self.sps.is_some() && self.pps.is_some()
    }

    /// The body of the `avcC` box, once both are known.
    pub(super) fn configuration(&self) -> Option<Vec<u8>> {
        let (sps, pps) = (self.sps.as_ref()?, self.pps.as_ref()?);
        let profile = sps[SPS_PROFILE_AT];
        let mut body = vec![CONFIGURATION_VERSION];
        body.extend_from_slice(&sps[SPS_PROFILE_AT..=SPS_LEVEL_AT]);
        body.push(LENGTH_SIZE_BYTE);
        body.push(ONE_SPS_BYTE);
        body.extend_from_slice(&u16::try_from(sps.len()).ok()?.to_be_bytes());
        body.extend_from_slice(sps);
        body.push(1);
        body.extend_from_slice(&u16::try_from(pps.len()).ok()?.to_be_bytes());
        body.extend_from_slice(pps);
        if !PROFILES_WITHOUT_EXTENSION.contains(&profile) {
            body.extend_from_slice(&EXTENSION_420_8BIT);
        }
        Some(body)
    }
}
