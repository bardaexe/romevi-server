// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The development probe's lines in `framework.log` (`romevi_game::probe`; nothing unless it is
//! on): each start asked in free roam, and the save requests when their count changes.
//!
//! The game may ask for one start again on every frame, so a refused start is told the first
//! time, with where the player stood and what its argument looks like, and then counted: every
//! [`TELL_AGAIN`] one line says how often it was asked again.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::image::Image;
use romevi_game::probe::{Saves, Start};

/// How often the refused starts asked again are told.
const TELL_AGAIN: Duration = Duration::from_secs(30);
/// How much of a start's argument, and of the class it names, is written: enough to find the
/// class again in a listing of the game's classes.
const ARGUMENT_BYTES: usize = 0x40;
const CLASS_BYTES: usize = 0x80;

/// A program and the entry asked for.
type Place = (u32, u32);

/// The refused starts told already, and how often each was asked again.
#[derive(Debug, Default)]
struct Asked {
    again: BTreeMap<Place, u64>,
    told: Option<Instant>,
}

impl Asked {
    const fn new() -> Self {
        Self {
            again: BTreeMap::new(),
            told: None,
        }
    }

    /// A refused start of `place`: whether it is the first.
    fn first(&mut self, place: Place) -> bool {
        match self.again.get_mut(&place) {
            Some(count) => {
                *count += 1;
                false
            }
            None => {
                self.again.insert(place, 0);
                true
            }
        }
    }

    /// The places asked for again since they were last told, when it is time to tell them.
    fn due(&mut self, now: Instant) -> Vec<(Place, u64)> {
        let since = *self.told.get_or_insert(now);
        if now.saturating_duration_since(since) < TELL_AGAIN {
            return Vec::new();
        }
        self.told = Some(now);
        self.again
            .iter_mut()
            .filter(|(_, count)| **count > 0)
            .map(|(&place, count)| (place, std::mem::take(count)))
            .collect()
    }
}

static ASKED: Mutex<Asked> = Mutex::new(Asked::new());

/// Once a frame, in free roam: the lines there are.
pub(super) fn probe_log(image: &Image) {
    let (starts, dropped) = romevi_game::probe::starts();
    let player = (!starts.is_empty())
        .then(|| romevi_game::player::local(image))
        .flatten()
        .map(|pose| pose.position);
    if let Ok(mut asked) = ASKED.lock() {
        for start in starts {
            let first = asked.first((start.hash, start.entry));
            if first || start.allowed {
                tell(image, &start, player);
            }
        }
        for ((hash, entry), count) in asked.due(Instant::now()) {
            tracing::info!(
                "world probe: start of {} at entry {entry:08X} asked {count} more times ({dropped} starts not counted so far)",
                named(hash)
            );
        }
    }
    saves();
}

/// A program by its hash, with its name when it is one of the game's street events.
fn named(hash: u32) -> String {
    match romevi_game::script::events::program(hash) {
        Some(program) => format!("script {hash:08X} ({})", program.name),
        None => format!("script {hash:08X}"),
    }
}

/// A place, for the log.
pub(super) fn place(at: Option<[f32; 3]>) -> String {
    at.map_or_else(
        || "an unknown place".to_owned(),
        |[x, y, z]| format!("{x:.1}, {y:.1}, {z:.1}"),
    )
}

fn tell(image: &Image, start: &Start, player: Option<[f32; 3]>) {
    let result = match (start.allowed, start.thread) {
        (false, _) => "refused".to_owned(),
        (true, 0) => "allowed, but the game started nothing".to_owned(),
        (true, thread) => format!("allowed, thread {thread}"),
    };
    tracing::info!(
        "world probe: start of {} at entry {:08X} {result}; player at {}; argument {}",
        named(start.hash),
        start.entry,
        place(player),
        argument(image, start.argument)
    );
}

/// What a start's boxed argument looks like: its first bytes, and those of the class it names.
fn argument(image: &Image, address: u64) -> String {
    if address == 0 {
        return "none".to_owned();
    }
    let Some(bytes) = image.read::<ARGUMENT_BYTES>(address) else {
        return "not readable".to_owned();
    };
    let class = u64::from_le_bytes(bytes[..8].try_into().expect("eight bytes"));
    let class = image
        .read::<CLASS_BYTES>(class)
        .map_or_else(|| "not readable".to_owned(), |class| hex(&class));
    format!("{}, its class {class}", hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The save requests, when their count changed.
fn saves() {
    static SAVES: Mutex<Saves> = Mutex::new(Saves {
        auto: 0,
        script: 0,
        queued: 0,
    });
    let now = romevi_game::probe::saves();
    if let Ok(mut seen) = SAVES.lock()
        && *seen != now
    {
        *seen = now;
        tracing::warn!(
            "world probe: save requests so far: {} autosave, {} script save, {} queued",
            now.auto,
            now.script,
            now.queued
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVENT: Place = (0x7270_8A7D, 0x5003_AFC3);
    const OTHER_PLACE: Place = (0x7270_8A7D, 0x2A4A_8C16);

    #[test]
    fn a_start_asked_every_frame_is_told_once_and_then_counted() {
        let start = Instant::now();
        let mut asked = Asked::new();
        assert!(asked.first(EVENT));
        assert!(asked.first(OTHER_PLACE), "another place of the same event");
        assert!(asked.due(start).is_empty());
        for _ in 0..500 {
            assert!(!asked.first(EVENT));
        }
        assert!(asked.due(start + TELL_AGAIN / 2).is_empty());
        assert_eq!(asked.due(start + TELL_AGAIN), [(EVENT, 500)]);
        assert!(asked.due(start + TELL_AGAIN * 2).is_empty(), "told already");
    }

    #[test]
    fn a_known_event_is_told_by_name() {
        assert_eq!(named(EVENT.0), "script 72708A7D (carcrash)");
        assert_eq!(named(0x72E7_3A29), "script 72E73A29");
        assert_eq!(place(Some([1.0, -2.25, 3.0])), "1.0, -2.2, 3.0");
        assert_eq!(hex(&[0x0a, 0xff]), "0aff");
    }
}
