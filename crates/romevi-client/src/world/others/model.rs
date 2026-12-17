// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A stand-in's model: its player's, once a sample names it, and followed when it changes.

use serde_json::json;

use super::stand_in::StandIn;
use crate::game::making::{FALLBACK_MODEL, LOAD_FRAMES, RETRY_FRAMES, Told, first};
use crate::game::{Game, native};

/// Frames a new stand-in waits for a sample that names its player's model (the first pose is
/// usually the server's spawn pose, which has none) before the story player's is used.
pub(super) const MODEL_WAIT_FRAMES: u32 = 60;

/// The model a stand-in not made yet starts with, once its player's samples have been read
/// for `waited` frames: its player's when `sampled` names one, the story player's after
/// [`MODEL_WAIT_FRAMES`] without; none while it waits.
pub(crate) fn first_model(sampled: u64, waited: u32) -> Option<u64> {
    if sampled != 0 {
        Some(sampled)
    } else if waited >= MODEL_WAIT_FRAMES {
        Some(FALLBACK_MODEL)
    } else {
        None
    }
}

/// What a live stand-in made with model `current` does when its player has `wanted` (0: the
/// sample names none): keep its ped, wait for the model to load, make it again with it
/// (`loaded`), or keep its ped after `waited` frames of asking (and ask again later).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModelStep {
    Keep,
    Wait,
    Swap,
    GiveUp,
}

pub(crate) fn model_step(current: u64, wanted: u64, loaded: bool, waited: u32) -> ModelStep {
    if wanted == 0 || wanted == current {
        ModelStep::Keep
    } else if loaded {
        ModelStep::Swap
    } else if waited >= LOAD_FRAMES {
        ModelStep::GiveUp
    } else {
        ModelStep::Wait
    }
}

/// A live stand-in whose player has model `wanted`: whether it is to be made again with it now
/// (`stand_in.model` is then the new one). The model is asked for each frame until it loads;
/// one that does not load in [`LOAD_FRAMES`] is not asked for again for [`RETRY_FRAMES`] (said
/// once), and the stand-in keeps its ped.
pub(super) fn follow_model(game: &Game, stand_in: &mut StandIn, wanted: u64, name: &str) -> bool {
    if let Some((model, left)) = &mut stand_in.refused {
        if *model == wanted && *left > 0 {
            *left -= 1;
            return false;
        }
        stand_in.refused = None;
    }
    // A streamed model whose files are not live yet is not asked of the game: the stand-in
    // keeps its ped meanwhile.
    if crate::assets::waiting(wanted) {
        return false;
    }
    let waited = match stand_in.asking {
        Some((model, waited)) if model == wanted => waited,
        _ => 0,
    };
    let loaded = wanted != 0 && wanted != stand_in.model && {
        let key = json!(wanted as i64);
        game.run(native!("REQUEST_MODEL"), &[key.clone(), json!(false)]);
        game.bool(native!("HAS_MODEL_LOADED"), &[key])
    };
    match model_step(stand_in.model, wanted, loaded, waited) {
        ModelStep::Keep => {
            stand_in.asking = None;
            false
        }
        ModelStep::Wait => {
            stand_in.asking = Some((wanted, waited.saturating_add(1)));
            false
        }
        ModelStep::Swap => {
            tracing::info!(
                "{name}: its player's model is {wanted:016X} now (it was made as {:016X}); \
                 making it again with it",
                stand_in.model
            );
            stand_in.model = wanted;
            stand_in.asking = None;
            true
        }
        ModelStep::GiveUp => {
            if first(&format!("{name}, model {wanted:016X}"), Told::Unloaded) {
                tracing::info!(
                    "{name}: its player's model {wanted:016X} did not load in {LOAD_FRAMES} \
                     frames; it keeps {:016X}, and the model is asked for again every \
                     {RETRY_FRAMES} frames",
                    stand_in.model
                );
            }
            stand_in.asking = None;
            stand_in.refused = Some((wanted, RETRY_FRAMES));
            false
        }
    }
}
