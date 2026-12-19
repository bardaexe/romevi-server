// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The screen fades resources asked for and did not take back, so the framework takes them
//! back when the resource stops or the session ends: a black screen must not outlive its
//! resource.
//!
//! A fade is a request the game keeps by the script that asked and an owner of its choosing
//! (`_INITIATE_SCREEN_FADE_OUT(owner, duration, …, kind)`); the screen comes back once each
//! request is revoked (`_REVOKE_SCREEN_FADE_OUT(owner, duration, kind)`). Resources' natives all
//! run on the framework's script, so the owner and the kind tell their requests apart. A
//! successful call is noted here ([`note`]); [`taken_back`] hands over what a stopped resource
//! left.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use serde_json::Value;

/// `_INITIATE_SCREEN_FADE_OUT`'s id (`docs/design/NATIVES-TRACED.md`, "Blips, fades and passing
/// through").
const FADE_OUT: u64 = 0xF9D8_9F59_6FC8_A650;
/// `_REVOKE_SCREEN_FADE_OUT`'s id.
const REVOKE: u64 = 0x4CEE_DCC2_4AA1_0604;
/// Where the kind is among `_INITIATE_SCREEN_FADE_OUT`'s arguments (its last).
const FADE_OUT_KIND: usize = 7;
/// Where the kind is among `_REVOKE_SCREEN_FADE_OUT`'s arguments (its last).
const REVOKE_KIND: usize = 2;
/// The most requests kept for one resource: a script asking again and again keeps no more.
const MOST_A_RESOURCE: usize = 64;

/// A request: its owner and its kind.
pub(crate) type Fade = (u32, i64);

/// The requests not taken back, by resource.
static OPEN: Mutex<BTreeMap<String, BTreeSet<Fade>>> = Mutex::new(BTreeMap::new());

/// The request a call names, from its arguments as the game took them.
fn fade_of(native: &romevi_natives::Native, args: &[Value], kind_at: usize) -> Option<Fade> {
    let wire = romevi_natives::prepare(native, args).ok()?;
    let owner = u32::try_from(wire.first()?.as_u64()?).ok()?;
    Some((owner, wire.get(kind_at)?.as_i64()?))
}

/// `resource` ran `native` with `args`, and the game took it: a fade asked for is kept, one
/// revoked forgotten.
pub(crate) fn note(resource: &str, native: &romevi_natives::Native, args: &[Value]) {
    let (asked, kind_at) = match native.hash {
        FADE_OUT => (true, FADE_OUT_KIND),
        REVOKE => (false, REVOKE_KIND),
        _ => return,
    };
    let Some(fade) = fade_of(native, args, kind_at) else {
        return;
    };
    let mut open = OPEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if asked {
        let kept = open.entry(resource.to_owned()).or_default();
        if kept.len() < MOST_A_RESOURCE {
            kept.insert(fade);
        }
    } else if let Some(kept) = open.get_mut(resource) {
        kept.remove(&fade);
        if kept.is_empty() {
            open.remove(resource);
        }
    }
}

/// What `resource` (every resource, for none) left asked for, forgotten here: the caller
/// revokes each.
pub(crate) fn taken_back(resource: Option<&str>) -> Vec<Fade> {
    let mut open = OPEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match resource {
        Some(resource) => open
            .remove(resource)
            .map(|kept| kept.into_iter().collect())
            .unwrap_or_default(),
        None => std::mem::take(&mut *open).into_values().flatten().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `IS_SCREEN_FADED_IN`'s id: a native that is no fade request.
    const IS_SCREEN_FADED_IN: u64 = 0x0430_B50D_C806_5BD9;
    /// A fade's length a script might give, in milliseconds.
    const DURATION: u32 = 500;
    /// A kind a script might give.
    const KIND: i64 = 21;

    fn native(hash: u64) -> &'static romevi_natives::Native {
        romevi_natives::table().by_hash(hash).expect("in the table")
    }

    fn fade_out(resource: &str, owner: u32) {
        let args = [owner, DURATION, 0, 0, 0].map(|value| json!(value));
        let args: Vec<Value> = args
            .into_iter()
            .chain([json!(false), json!(0), json!(KIND)])
            .collect();
        note(resource, native(FADE_OUT), &args);
    }

    #[test]
    fn a_fade_left_asked_for_is_taken_back_once_and_a_revoked_one_never() {
        // The one test that touches the shared book, so no other test races it.
        taken_back(None);
        fade_out("garage", 7);
        fade_out("garage", 8);
        fade_out("doors", 7);
        note(
            "garage",
            native(REVOKE),
            &[json!(8), json!(DURATION), json!(KIND)],
        );
        assert_eq!(taken_back(Some("garage")), [(7, KIND)]);
        assert!(taken_back(Some("garage")).is_empty());
        // Another native, or a resource that asked for nothing, changes nothing.
        note("doors", native(IS_SCREEN_FADED_IN), &[]);
        assert!(taken_back(Some("shops")).is_empty());
        // The session ended: every resource's.
        fade_out("garage", 9);
        let mut all = taken_back(None);
        all.sort_unstable();
        assert_eq!(all, [(7, KIND), (9, KIND)]);
        assert!(taken_back(None).is_empty());
    }
}
