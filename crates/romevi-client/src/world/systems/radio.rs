// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `unlock_radio` (on by default) opens the radio station and the track lists the game's story adds
//! later ([`super::radio_lists`]), with the game's own natives, [`LISTS_PER_FRAME`] a frame. Only
//! what reads locked is unlocked, and exactly that is locked again when the system is off,
//! outside the server's world and on the way to another server.
//!
//! Unlike the other unlocks this changes the game's state: the lock bits in its audio data. The
//! game keeps the opened lists in an array of its own, which its audio's reset locks again and
//! empties (`+0x2430230`); nothing else was found to read it, so no sign that a save holds it.
//! That is a reading of the code, not a test, so nothing is opened unless the game's story saves
//! are refused ([`romevi_game::saves::refused`]), and the log says so once.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use romevi_session::features::Features;
use serde_json::json;

use super::radio_lists::{LOCKED_LISTS, LOCKED_STATION};
use crate::game::{Game, native};

/// The system's name.
pub(super) const SYSTEM: &str = "unlock_radio";
/// The most track lists looked at in one frame.
pub(super) const LISTS_PER_FRAME: usize = 8;
/// The game counts its open stations again at its radio's next update. A count that has not
/// risen after this long: the station was open before.
pub(super) const STATION_COUNTED_WITHIN: Duration = Duration::from_secs(2);

/// The game's radio as this step uses it.
pub(super) trait Radio {
    fn list_open(&self, station: u32, list: u32) -> bool;
    fn set_list(&self, station: u32, list: u32, open: bool);
    /// How many stations are open.
    fn stations(&self) -> i64;
    fn set_station(&self, station: u32, open: bool);
}

impl Radio for Game<'_> {
    fn list_open(&self, station: u32, list: u32) -> bool {
        self.bool(
            native!("_IS_RADIO_STATION_TRACK_LIST_UNLOCKED"),
            &[json!(station), json!(list)],
        )
    }

    fn set_list(&self, station: u32, list: u32, open: bool) {
        if open {
            self.run(
                native!("UNLOCK_RADIO_STATION_TRACK_LIST"),
                &[json!(station), json!(list)],
            );
        } else {
            self.run(
                native!("LOCK_RADIO_STATION_TRACK_LIST"),
                &[json!(station), json!(list)],
            );
        }
    }

    fn stations(&self) -> i64 {
        self.int(native!("GET_NUM_UNLOCKED_RADIO_STATIONS"), &[])
            .unwrap_or(0)
    }

    fn set_station(&self, station: u32, open: bool) {
        if open {
            self.run(native!("_UNLOCK_RADIO_STATION"), &[json!(station)]);
        } else {
            self.run(native!("LOCK_RADIO_STATION"), &[json!(station)]);
        }
    }
}

/// The locked station, as far as this step knows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Station {
    #[default]
    Untouched,
    /// Asked to open when so many were open.
    Asked { before: i64, at: Instant },
    /// Opened here.
    Ours,
    /// Open before, or not in this game.
    NotOurs,
}

/// What this step opened, and how far it is.
#[derive(Debug, Default)]
pub(super) struct Opened {
    /// The next of [`LOCKED_LISTS`] to look at.
    next: usize,
    /// Those of [`LOCKED_LISTS`] opened here, by index.
    lists: BTreeSet<usize>,
    station: Station,
}

impl Opened {
    /// One frame's part of the opening; the log's line when it is the last.
    pub(super) fn open(&mut self, radio: &impl Radio, now: Instant) -> Option<String> {
        if self.next < LOCKED_LISTS.len() {
            let end = LOCKED_LISTS.len().min(self.next + LISTS_PER_FRAME);
            for (index, (station, list)) in
                LOCKED_LISTS.iter().enumerate().take(end).skip(self.next)
            {
                if radio.list_open(*station, *list) {
                    continue;
                }
                radio.set_list(*station, *list, true);
                // A list this game does not have stays locked: nothing to give back.
                if radio.list_open(*station, *list) {
                    self.lists.insert(index);
                }
            }
            self.next = end;
            return None;
        }
        self.station = match self.station {
            Station::Untouched => {
                let before = radio.stations();
                radio.set_station(LOCKED_STATION, true);
                Station::Asked { before, at: now }
            }
            Station::Asked { before, .. } if radio.stations() > before => Station::Ours,
            Station::Asked { at, .. }
                if now.saturating_duration_since(at) >= STATION_COUNTED_WITHIN =>
            {
                Station::NotOurs
            }
            Station::Asked { .. } | Station::Ours | Station::NotOurs => return None,
        };
        let settled = matches!(self.station, Station::Ours | Station::NotOurs);
        settled.then(|| {
            format!(
                "systems: radio: {} of {} track lists and {} station opened (unlock_radio on)",
                self.lists.len(),
                LOCKED_LISTS.len(),
                usize::from(self.station == Station::Ours)
            )
        })
    }

    /// One frame's part of locking again what was opened here.
    pub(super) fn give_back(&mut self, radio: &impl Radio, now: Instant) {
        self.next = 0;
        for index in self
            .lists
            .iter()
            .copied()
            .take(LISTS_PER_FRAME)
            .collect::<Vec<_>>()
        {
            let (station, list) = LOCKED_LISTS[index];
            radio.set_list(station, list, false);
            self.lists.remove(&index);
        }
        let ours = match self.station {
            Station::Ours => true,
            Station::Asked { before, .. } if radio.stations() > before => true,
            // Not counted yet: whether it was opened here is known at a later frame.
            Station::Asked { at, .. }
                if now.saturating_duration_since(at) < STATION_COUNTED_WITHIN =>
            {
                return;
            }
            Station::Asked { .. } | Station::Untouched | Station::NotOurs => false,
        };
        if ours {
            radio.set_station(LOCKED_STATION, false);
        }
        self.station = Station::Untouched;
    }

    /// Whether something opened here is still open.
    pub(super) fn any(&self) -> bool {
        !self.lists.is_empty() || matches!(self.station, Station::Asked { .. } | Station::Ours)
    }
}

static OPENED: Mutex<Option<Opened>> = Mutex::new(None);
/// The log said that the saves are not refused here.
static SAID: AtomicBool = AtomicBool::new(false);

/// Once a frame; `features` only in free roam: without them everything is locked again.
pub(super) fn tick(game: &Game, features: Option<&Features>, now: Instant) {
    if !features.is_some_and(|features| features.system(SYSTEM)) {
        give_back(game, now);
        return;
    }
    if !romevi_game::saves::refused() {
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                "systems: radio: this game's saves are not refused, so unlock_radio does nothing"
            );
        }
        return;
    }
    let Ok(mut opened) = OPENED.lock() else {
        return;
    };
    if let Some(line) = opened.get_or_insert_default().open(game, now) {
        tracing::info!("{line}");
    }
}

/// Once a frame until [`holds`] says no: the next part of what was opened is locked again.
pub(super) fn give_back(game: &Game, now: Instant) {
    let Ok(mut opened) = OPENED.lock() else {
        return;
    };
    let Some(kept) = opened.as_mut() else {
        return;
    };
    kept.give_back(game, now);
    if !kept.any() {
        *opened = None;
        tracing::info!("systems: radio: what was opened is locked again");
    }
}

/// Whether something opened here is still open.
pub(super) fn holds() -> bool {
    OPENED
        .lock()
        .is_ok_and(|opened| opened.as_ref().is_some_and(Opened::any))
}
