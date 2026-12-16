// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's hashes of names: `joaat` and the 64-bit model keys.

/// The game's name hash (Jenkins one-at-a-time over the lowercased name).
pub fn joaat(text: &str) -> u32 {
    let mut hash = 0u32;
    for byte in text.bytes() {
        hash = hash.wrapping_add(u32::from(byte.to_ascii_lowercase()));
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash.wrapping_add(hash << 15)
}

/// The game's 64-bit model key of a vehicle, ped or object name: what model natives
/// (`REQUEST_MODEL`, `IS_MODEL_VALID`, `GET_ENTITY_MODEL`, ...) take and give. It is
/// MurmurHash3_x64_128 of the lowercased name, seed 0, its first 64-bit half (`airbus`:
/// `0xEEBAE6AD3830E800`). Not [`joaat`]: the game keeps that 32-bit name hash too, but model
/// natives never take it.
pub fn model_key(name: &str) -> u64 {
    const C1: u64 = 0x87C3_7B91_1142_53D5;
    const C2: u64 = 0x4CF5_AD43_2745_937F;
    /// MurmurHash3's finalizer's first multiplier.
    const FMIX1: u64 = 0xFF51_AFD7_ED55_8CCD;
    /// MurmurHash3's finalizer's second multiplier.
    const FMIX2: u64 = 0xC4CE_B9FE_1A85_EC53;
    /// What MurmurHash3_x64_128 adds to its first half after each block.
    const H1_STEP: u64 = 0x52DC_E729;
    /// What MurmurHash3_x64_128 adds to its second half after each block.
    const H2_STEP: u64 = 0x3849_5AB5;
    fn mix1(k: u64) -> u64 {
        k.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2)
    }
    fn mix2(k: u64) -> u64 {
        k.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1)
    }
    fn fmix(mut k: u64) -> u64 {
        k ^= k >> 33;
        k = k.wrapping_mul(FMIX1);
        k ^= k >> 33;
        k = k.wrapping_mul(FMIX2);
        k ^ (k >> 33)
    }
    /// Up to eight bytes, little-endian.
    fn word(bytes: &[u8]) -> u64 {
        bytes
            .iter()
            .rev()
            .fold(0, |word, byte| (word << 8) | u64::from(*byte))
    }
    let bytes: Vec<u8> = name.bytes().map(|b| b.to_ascii_lowercase()).collect();
    let (mut h1, mut h2) = (0u64, 0u64);
    let (blocks, tail) = bytes.as_chunks::<16>();
    for block in blocks {
        h1 ^= mix1(word(&block[..8]));
        h1 = h1
            .rotate_left(27)
            .wrapping_add(h2)
            .wrapping_mul(5)
            .wrapping_add(H1_STEP);
        h2 ^= mix2(word(&block[8..]));
        h2 = h2
            .rotate_left(31)
            .wrapping_add(h1)
            .wrapping_mul(5)
            .wrapping_add(H2_STEP);
    }
    if tail.len() > 8 {
        h2 ^= mix2(word(&tail[8..]));
    }
    if !tail.is_empty() {
        h1 ^= mix1(word(&tail[..tail.len().min(8)]));
    }
    let length = bytes.len() as u64;
    h1 ^= length;
    h2 ^= length;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    h1 = fmix(h1);
    h2 = fmix(h2);
    h1.wrapping_add(h2)
}
