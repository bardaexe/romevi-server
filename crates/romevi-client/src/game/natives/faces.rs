// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The faces resources animate themselves (`PLAY_FACIAL_ANIM`): for a while after such a call the
//! framework leaves that face alone (`crate::world::talking`). The game cannot be asked whether a face
//! clip still plays.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

/// `PLAY_FACIAL_ANIM`'s id.
const PLAY: u64 = 0x5363_FF12_1E19_A357;
/// How long a face belongs to the script that animated it: longer than the game's own clips we know.
const LEFT_ALONE: Duration = Duration::from_secs(10);

/// When a resource last animated each face, by its entity as natives take it.
static PLAYED: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());

/// An entity as natives take it, however a script wrote it.
fn name(entity: &Value) -> Option<String> {
    entity.as_str().map(str::to_ascii_uppercase)
}

/// A resource ran `native` with `args`, and the game took it.
pub(super) fn note(native: &romevi_natives::Native, args: &[Value]) {
    if native.hash != PLAY {
        return;
    }
    let wire = romevi_natives::prepare(native, args).ok();
    if let Some(face) = wire.as_ref().and_then(|wire| name(wire.first()?)) {
        played(face, Instant::now());
    }
}

fn played(face: String, now: Instant) {
    let mut played = PLAYED.lock().unwrap_or_else(PoisonError::into_inner);
    played.retain(|_, at| now.saturating_duration_since(*at) < LEFT_ALONE);
    played.insert(face, now);
}

/// Whether a resource animated the face of `ped` lately.
pub(crate) fn is_a_scripts(ped: &Value, now: Instant) -> bool {
    let played = PLAYED.lock().unwrap_or_else(PoisonError::into_inner);
    name(ped)
        .and_then(|ped| played.get(&ped).copied())
        .is_some_and(|at| now.saturating_duration_since(at) < LEFT_ALONE)
}

/// The game left the server.
pub(crate) fn clear() {
    PLAYED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
}

/// Whether anything of a server is kept.
pub(crate) fn holds() -> bool {
    !PLAYED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_face_a_script_animates_is_left_alone_for_a_while() {
        let native = romevi_natives::table().by_hash(PLAY).unwrap();
        assert_eq!(native.name, "PLAY_FACIAL_ANIM");
        let ped = json!("0000000A00000002000000030000000B");
        let other = json!("0000000A00000002000000030000000C");
        clear();
        note(
            native,
            &[
                json!("0000000a00000002000000030000000b"),
                json!(1),
                json!(2),
            ],
        );
        let now = Instant::now();
        assert!(is_a_scripts(&ped, now) && !is_a_scripts(&other, now));
        assert!(!is_a_scripts(&ped, now + LEFT_ALONE));
        assert!(holds());
        clear();
        assert!(!holds() && !is_a_scripts(&ped, now));
    }
}
