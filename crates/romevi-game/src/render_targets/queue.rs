// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The events the detours record, until the framework's frame takes them: bounded, and never
//! waited for (a detour that finds the queue taken drops its event and counts it).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::Event;

/// Events kept between two frames; past this the newest are dropped. A visit to a screen makes
/// a handful.
const EVENTS_MOST: usize = 64;

static EVENTS: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());
/// Whether the detours record (a model screen is claimed, or the trace switch is on).
static LISTENING: AtomicBool = AtomicBool::new(false);
/// Events dropped since the game started: the queue was full or being drained.
static DROPPED: AtomicU32 = AtomicU32::new(0);

/// The detours record from now (`on`), or pass every call through untouched.
pub fn listen(on: bool) {
    LISTENING.store(on, Ordering::Release);
    if !on && let Ok(mut events) = EVENTS.lock() {
        events.clear();
    }
}

/// Whether the detours record.
pub fn listening() -> bool {
    LISTENING.load(Ordering::Acquire)
}

/// Events dropped so far.
pub fn dropped() -> u32 {
    DROPPED.load(Ordering::Acquire)
}

/// From a detour: `event` kept, unless the queue is full or taken this instant.
pub(super) fn record(event: Event) {
    match EVENTS.try_lock() {
        Ok(mut events) if events.len() < EVENTS_MOST => events.push_back(event),
        _ => {
            DROPPED.fetch_add(1, Ordering::AcqRel);
        }
    }
}

/// Everything recorded since the last call, oldest first.
pub(super) fn drain() -> Vec<Event> {
    EVENTS
        .lock()
        .map(|mut events| events.drain(..).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_queue_is_bounded_and_drained_in_order() {
        drain();
        for id in 0..EVENTS_MOST as i32 + 3 {
            record(Event::Freed { id });
        }
        let events = drain();
        assert_eq!(events.len(), EVENTS_MOST);
        assert_eq!(events[0], Event::Freed { id: 0 });
        assert!(dropped() >= 3);
        assert!(drain().is_empty());
    }
}
