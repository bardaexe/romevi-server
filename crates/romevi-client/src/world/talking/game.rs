// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A talking clip started on a face: its dictionary asked for until the game has it loaded, then
//! the clip laid over the face's moods.

use serde_json::{Value, json};

use crate::game::{Game, native};

use super::turns::{CLIPS, DICTIONARY};

/// What came of a clip asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Played {
    Started,
    /// The dictionary is still loading: ask again next frame.
    Loading,
    /// This game has no such dictionary.
    Missing,
}

/// Start clip `clip` (an index of [`CLIPS`]) on `ped`.
pub(super) fn play(game: &Game, ped: &Value, clip: usize) -> Played {
    let dictionary = json!(romevi_natives::joaat(DICTIONARY));
    if !game.bool(
        native!("DOES_ANIM_DICT_EXIST"),
        std::slice::from_ref(&dictionary),
    ) {
        return Played::Missing;
    }
    game.run(
        native!("REQUEST_ANIM_DICT"),
        std::slice::from_ref(&dictionary),
    );
    if !game.bool(
        native!("HAS_ANIM_DICT_LOADED"),
        std::slice::from_ref(&dictionary),
    ) {
        return Played::Loading;
    }
    let (name, _) = CLIPS[clip];
    game.run(
        native!("PLAY_FACIAL_ANIM"),
        &[ped.clone(), json!(romevi_natives::joaat(name)), dictionary],
    );
    Played::Started
}
