// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How far somebody is through a clip, for another person who goes on with it in their place.

use serde_json::{Value, json};

use super::{Game, native};

/// How far (0 to 1) `ped` is through `clip` of `dictionary` (their hashes); none when they do not play it.
pub(crate) fn phase(game: &Game, ped: &Value, dictionary: u32, clip: u32) -> Option<f32> {
    let arguments = [ped.clone(), json!(dictionary), json!(clip)];
    let phase = game.float(native!("GET_ENTITY_ANIM_CURRENT_TIME"), &arguments)?;
    played(phase)
}

/// The game answers 0 for a clip that is not played too: one that has just begun may begin again.
fn played(phase: f32) -> Option<f32> {
    (phase > 0.0 && phase <= 1.0).then_some(phase)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_that_is_not_played_has_no_phase() {
        assert_eq!(played(0.25), Some(0.25));
        assert_eq!(played(1.0), Some(1.0));
        for none in [0.0, -1.0, 1.5, f32::NAN] {
            assert_eq!(played(none), None);
        }
    }
}
