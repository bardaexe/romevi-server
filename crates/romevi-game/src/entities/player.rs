// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The local player as the game holds it: where they are and which way they face.

use crate::image::{Image, plausible};

/// Pointer to the local player.
pub const LOCAL_PLAYER: u64 = 0xAB5_6E38;
/// The player's pose block, and its length.
const POSE: u64 = 48;
const POSE_LEN: usize = 80;
/// The pose block's first byte for a live player.
const POSE_KIND_LIVE: u8 = 3;

/// One reading of the local player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// World position, in metres.
    pub position: [f32; 3],
    /// Facing, in radians (atan2 of the forward vector's y and x).
    pub heading: f32,
}

/// Read the local player's pose, or `None` while there is no live player (loading, cutscene).
pub fn local(image: &Image) -> Option<Pose> {
    let slot = image.at(LOCAL_PLAYER);
    let player = image.read_u64(slot)?;
    if !plausible(player) {
        return None;
    }
    let mut block = [0u8; POSE_LEN];
    if !image.read_into(player + POSE, &mut block) || block[0] != POSE_KIND_LIVE {
        return None;
    }
    // The player can change while we copy: keep the reading only if the pointer did not.
    if image.read_u64(slot)? != player {
        return None;
    }
    decode(&block)
}

/// The pose of any live ped, by its address (the pose block is the same as the player's).
pub fn pose_of(image: &Image, ped: u64) -> Option<Pose> {
    if !plausible(ped) {
        return None;
    }
    let mut block = [0u8; POSE_LEN];
    if !image.read_into(ped + POSE, &mut block) || block[0] != POSE_KIND_LIVE {
        return None;
    }
    decode(&block)
}

/// Where any entity is (a vehicle, an object, a projectile), by its address: the same block as a
/// ped's, whatever its kind. Checked statically for peds only; for the others it is the hooks'
/// best guess until the game confirms it (`docs/design/GAME-HOOKS.md` section 7).
pub fn position_of(image: &Image, entity: u64) -> Option<[f32; 3]> {
    if !plausible(entity) {
        return None;
    }
    let mut block = [0u8; POSE_LEN];
    if !image.read_into(entity + POSE, &mut block) || !(2..=5).contains(&block[0]) {
        return None;
    }
    decode(&block).map(|pose| pose.position)
}

/// Decode a pose block: forward vector at 32/36, position at 64/68/72 with 32-metre sectors at 76/78.
pub fn decode(block: &[u8; POSE_LEN]) -> Option<Pose> {
    let f32_at = |at: usize| f32::from_le_bytes(block[at..at + 4].try_into().expect("4 bytes"));
    let i16_at = |at: usize| i16::from_le_bytes(block[at..at + 2].try_into().expect("2 bytes"));
    let (fx, fy) = (f32_at(32), f32_at(36));
    let length = fx.hypot(fy);
    if !length.is_finite() || !(0.05..=1.1).contains(&length) {
        return None;
    }
    let position = [
        f32::from(i16_at(76)).mul_add(32.0, f32_at(64)),
        f32::from(i16_at(78)).mul_add(32.0, f32_at(68)),
        f32_at(72),
    ];
    position.iter().all(|v| v.is_finite()).then(|| Pose {
        position,
        heading: fy.atan2(fx),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(forward: [f32; 2], local: [f32; 3], sectors: [i16; 2]) -> [u8; POSE_LEN] {
        let mut b = [0u8; POSE_LEN];
        b[0] = POSE_KIND_LIVE;
        b[32..36].copy_from_slice(&forward[0].to_le_bytes());
        b[36..40].copy_from_slice(&forward[1].to_le_bytes());
        for (i, v) in local.iter().enumerate() {
            b[64 + i * 4..68 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        b[76..78].copy_from_slice(&sectors[0].to_le_bytes());
        b[78..80].copy_from_slice(&sectors[1].to_le_bytes());
        b
    }

    #[test]
    fn position_adds_the_32_metre_sectors_and_heading_follows_the_forward_vector() {
        let pose = decode(&block([0.0, 1.0], [1.5, -2.0, 30.0], [10, -3])).unwrap();
        assert_eq!(pose.position, [321.5, -98.0, 30.0]);
        assert!((pose.heading - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }

    #[test]
    fn a_missing_or_broken_forward_vector_means_no_pose() {
        assert!(decode(&block([0.0, 0.0], [0.0; 3], [0, 0])).is_none());
        assert!(decode(&block([f32::NAN, 1.0], [0.0; 3], [0, 0])).is_none());
        assert!(decode(&block([2.0, 0.0], [0.0; 3], [0, 0])).is_none());
    }
}
