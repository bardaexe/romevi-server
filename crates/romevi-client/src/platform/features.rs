// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What exists in this game as the server's owner set it ([`Features`]), held for the session
//! thread (which receives) and the game's frame (which reads).
use romevi_session::Error;
use romevi_session::features::{EVENT, Features};
use romevi_session::resource::Event;
use std::sync::{Mutex, MutexGuard, PoisonError};

static FEATURES: Mutex<Option<Features>> = Mutex::new(None);

/// The features held. A thread that panicked while holding them left a whole value (updates
/// only replace it), so a poisoned lock is taken as it is.
fn held() -> MutexGuard<'static, Option<Features>> {
    FEATURES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The session ended: the next server says again.
pub fn clear() {
    *held() = None;
}

/// What the server last said; none before it said anything (an older server never does).
pub fn current() -> Option<Features> {
    held().clone()
}

/// Take the server's `romevi:features` of one synchronisation; an older revision than the one
/// held is dropped.
pub fn receive(events: &[Event]) -> Result<(), Error> {
    for event in events.iter().filter(|event| event.name == EVENT) {
        let features = Features::parse(event.args.first().ok_or(Error::BadFrame)?)?;
        let mut held = held();
        if held
            .as_ref()
            .is_none_or(|old| features.revision >= old.revision)
        {
            *held = Some(features);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn good() -> serde_json::Value {
        json!({
            "schema": 1, "revision": 7, "mapRevealed": true, "mapIdleEntry": false,
            "places": {"gun_shops": true, "banks": false},
            "activities": false, "worldEvents": true
        })
    }

    #[test]
    fn the_newest_revision_is_kept_and_a_change_is_seen() {
        clear();
        let event = |revision: u64, revealed: bool| {
            let mut value = good();
            value["revision"] = json!(revision);
            value["mapRevealed"] = json!(revealed);
            Event::new(EVENT, vec![value]).unwrap()
        };
        receive(&[event(10, true)]).unwrap();
        receive(&[event(9, false)]).unwrap();
        assert!(current().unwrap().map_revealed);
        receive(&[event(11, false)]).unwrap();
        let now = current().unwrap();
        assert!(!now.map_revealed);
        assert!(!now.same_settings(&Features::parse(&good()).unwrap()));
        let mut later = now.clone();
        later.revision = 99;
        assert!(now.same_settings(&later));
        // Other events are not looked at.
        receive(&[Event::new("romevi:world", vec![json!(1)]).unwrap()]).unwrap();
        clear();
        assert!(current().is_none());
    }
}
