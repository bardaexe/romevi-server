// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who talks in this game, for an in-game function: only the voices this game plays, so a
//! resource's page never learns of speech its player does not hear. Nothing is sent.
use std::time::Instant;

use serde_json::Value;

use super::VOICE;
use crate::platform::session::{self, Status};

/// Whether `args`' player talks here now: another player's voice plays, or (0, or the local
/// player's own id) the local player's own voice goes out.
pub(super) fn is_talking(args: &[Value]) -> Result<Vec<Value>, String> {
    let player = args
        .first()
        .and_then(Value::as_u64)
        .ok_or("argument 1 (player) must be a player's id")?;
    let now = Instant::now();
    let talking = if player == 0 || Some(player) == own_id() {
        VOICE.talking_self(now)
    } else {
        VOICE.talking_here(now).contains(&player)
    };
    Ok(vec![talking.into()])
}

/// The ids of the other players whose voice plays here now, ascending, as one list.
pub(super) fn talkers() -> Vec<Value> {
    let ids: Vec<Value> = VOICE
        .talking_here(Instant::now())
        .into_iter()
        .map(Value::from)
        .collect();
    vec![Value::Array(ids)]
}

/// The local player's id on the server, while the game is online.
fn own_id() -> Option<u64> {
    match session::current()?.status() {
        Status::Online { player } => Some(player),
        _ => None,
    }
}
