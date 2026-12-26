// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the model screens read of the game: an entity's model and place, and whether it is
//! still there.

use serde_json::json;

use crate::game::{Game, entity, native};

/// The game behind the model screens.
pub(super) trait Look {
    /// Whether `entity` (as natives take it) is a live entity.
    fn alive(&self, entity: u128) -> bool;
    /// Its 64-bit model key and where it stands, when it is live.
    fn model_and_place(&self, entity: u128) -> Option<(u64, [f32; 3])>;
}

impl Look for Game<'_> {
    fn alive(&self, guid: u128) -> bool {
        self.valid(guid)
    }

    fn model_and_place(&self, guid: u128) -> Option<(u64, [f32; 3])> {
        if !self.valid(guid) {
            return None;
        }
        let one = entity(guid);
        let model = self.int(native!("GET_ENTITY_MODEL"), std::slice::from_ref(&one))? as u64;
        let place = self.vector(native!("GET_ENTITY_COORDS"), &[one, json!(false)])?;
        Some((model, place))
    }
}
