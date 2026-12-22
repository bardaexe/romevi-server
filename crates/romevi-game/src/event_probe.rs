// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Development probe for the game's own street events: with the word `events` in
//! `ROMEVI_WORLD_PROBE` ([`crate::probe`]), the events of [`EVENTS`] may start and run in free
//! roam, one at a time, when the game itself asks for them. Never on for players.
//!
//! The framework cannot start one itself: each entry of these programs takes one argument the
//! game's own script makes, and the game starts nothing without it (`crate::hooks::starts`).
//!
//! What the probe learns is written by the client (`frame/event_probe.rs`).

use std::sync::{Mutex, MutexGuard};

use crate::probe::Start;

/// The street events the probe lets run: the hash and the game's own name of each program. By
/// the natives they call, none of them changes the clock, the weather or the time scale, asks
/// for a save, uses the mission screen, needs a second protagonist, or holds the camera for long.
/// Every name hashes to its program's hash (a test below).
pub const EVENTS: [(u32, &str); 55] = [
    (0x12EB_4CC4, "carjackingadvancedai"),
    (0x1A15_2111, "hauntedfreewaytrunkhaunting"),
    (0x1BD9_0394, "flashrobbery"),
    (0x2687_E54E, "freewaychase"),
    (0x2DAA_3DE8, "nighttimeunloading"),
    (0x394F_3921, "gangcarfollow"),
    (0x3A43_19F1, "dumpsterped"),
    (0x3D09_3AE9, "carthieffail"),
    (0x4167_1DD4, "trunkopenpython"),
    (0x4188_2CB2, "hopoutattack_kingfishers"),
    (0x4688_E4A2, "gasfillup"),
    (0x4831_3B4A, "emergentmeleeexpertsparring"),
    (0x5165_6EA9, "beachinfluencer"),
    (0x5363_26CA, "passedouthungover"),
    (0x5B71_12B4, "carjackingfightback"),
    (0x6410_1D5D, "vehiclehitsquad"),
    (0x6981_A5D5, "hopoutattack_san4san"),
    (0x7270_8A7D, "carcrash"),
    (0x7E32_D3BD, "vehicleinfluencer"),
    (0x7F6F_5CF3, "hauntedfreewaycarfire"),
    (0x80B1_DD74, "swatraidgarage"),
    (0x8215_9DAF, "playervehiclecarjacking"),
    (0x9055_121A, "atmmugging"),
    (0x9513_BB24, "emergentrobbery"),
    (0x981C_2EB3, "pilotcar"),
    (0x9BFD_44E8, "quickquestionmoneyforadvice"),
    (0x9DE1_E5F8, "blockingvehiclegang"),
    (0xA29B_7E66, "drunkthiefbeergrab"),
    (0xAA96_85BB, "dogthief"),
    (0xAB00_00A4, "carjackingcat"),
    (0xAB45_96F9, "mistakenvalet"),
    (0xAB5C_A883, "escapetime"),
    (0xAB79_7626, "iecarcrashtrappedinfire"),
    (0xB0AA_0DAC, "stalkedhiker"),
    (0xB4D0_C0E0, "duisobrietytestrichgirl"),
    (0xB724_10B4, "hauntedfreewaybackseathaunting"),
    (0xBA93_C454, "highwayheistaccident"),
    (0xCA62_933D, "duisobrietytestdragqueen"),
    (0xCA6D_261C, "criminalfail"),
    (0xCB3A_3310, "killerkarenconfrontation"),
    (0xD4BF_F336, "vanloadrobbery"),
    (0xD72B_258A, "overpassidiots"),
    (0xD75E_BAA9, "boatdisaster"),
    (0xDE58_0022, "gasfillupconfrontation"),
    (0xE0A2_1F1F, "feralpethouse"),
    (0xE275_26D0, "freewaychallenge"),
    (0xE94F_3148, "muggingmobilityscooter"),
    (0xEB01_2729, "quickquestionpartygirl"),
    (0xEFA5_7AFC, "drivebyplayer"),
    (0xF0E8_FC3E, "ganginitiation"),
    (0xF33E_13F9, "emergentslapoff"),
    (0xF6A7_7E46, "runawaycow"),
    (0xF6D6_0699, "bangsonwindow"),
    (0xFA51_10C5, "emergentmeleeexpert"),
    (0xFEBE_BB22, "towerinfluencer"),
];

/// The name of the street event `hash`, if it is one of [`EVENTS`].
pub fn name(hash: u32) -> Option<&'static str> {
    EVENTS
        .binary_search_by_key(&hash, |&(event, _)| event)
        .ok()
        .map(|at| EVENTS[at].1)
}

/// Which event runs, and whether it was told to leave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Turn {
    /// The running event's program; 0 while none runs.
    running: u32,
    dismissed: bool,
}

impl Turn {
    const fn new() -> Self {
        Self {
            running: 0,
            dismissed: false,
        }
    }

    /// Whether the event `hash` may start: one of the list, while none runs.
    fn may_start(self, hash: u32) -> bool {
        self.running == 0 && name(hash).is_some()
    }

    /// Whether free roam leaves the thread of `hash` alone: the running event, until dismissed.
    fn keeps(self, hash: u32) -> bool {
        hash != 0 && hash == self.running && !self.dismissed
    }

    /// The game started `start`: an event takes the turn.
    fn started(&mut self, start: &Start) {
        if start.allowed && start.thread != 0 && self.may_start(start.hash) {
            *self = Self {
                running: start.hash,
                dismissed: false,
            };
        }
    }
}

static TURN: Mutex<Turn> = Mutex::new(Turn::new());

fn turn() -> MutexGuard<'static, Turn> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the probe lets the script `hash` start now.
pub fn may_start(hash: u32) -> bool {
    crate::probe::events() && turn().may_start(hash)
}

/// Whether the probe keeps the script `hash` running in free roam.
pub fn keeps(hash: u32) -> bool {
    crate::probe::events() && turn().keeps(hash)
}

/// From the start hook: what the game started.
pub(crate) fn started(start: &Start) {
    if crate::probe::events() {
        turn().started(start);
    }
}

/// The running event is to leave: free roam asks it to exit, and ends it when it stays.
pub fn dismiss() {
    turn().dismissed = true;
}

/// The running event's thread is gone: another may start.
pub fn ended() {
    *turn() = Turn::new();
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAR_CRASH: u32 = 0x7270_8A7D;
    const ATM_MUGGING: u32 = 0x9055_121A;
    const MISSION: u32 = 0x72E7_3A29;

    /// The game's hash of a program's name.
    fn name_hash(name: &str) -> u32 {
        let mixed = name.bytes().fold(0u32, |hash, byte| {
            let hash = hash.wrapping_add(u32::from(byte.to_ascii_lowercase()));
            let hash = hash.wrapping_add(hash << 10);
            hash ^ (hash >> 6)
        });
        let mixed = mixed.wrapping_add(mixed << 3);
        let mixed = mixed ^ (mixed >> 11);
        mixed.wrapping_add(mixed << 15)
    }

    fn start(hash: u32, thread: u32) -> Start {
        Start {
            hash,
            entry: 1,
            argument: 0,
            allowed: true,
            thread,
        }
    }

    #[test]
    fn every_name_is_its_program_s_and_the_list_is_in_order() {
        for (hash, name) in EVENTS {
            assert_eq!(name_hash(name), hash, "{name}");
        }
        assert!(EVENTS.is_sorted_by(|one, next| one.0 < next.0));
        assert_eq!(name(CAR_CRASH), Some("carcrash"));
        assert_eq!(name(MISSION), None);
    }

    #[test]
    fn one_event_runs_at_a_time() {
        let mut turn = Turn::new();
        assert!(turn.may_start(CAR_CRASH) && !turn.may_start(MISSION));
        assert!(!turn.keeps(CAR_CRASH) && !turn.keeps(0));
        turn.started(&start(CAR_CRASH, 0));
        assert!(turn.may_start(ATM_MUGGING), "the game started nothing");
        turn.started(&start(CAR_CRASH, 9));
        assert!(turn.keeps(CAR_CRASH) && !turn.may_start(ATM_MUGGING));
        turn.dismissed = true;
        assert!(!turn.keeps(CAR_CRASH), "free roam asks it to leave");
        assert!(!turn.may_start(ATM_MUGGING), "not before it is gone");
    }

    #[test]
    fn nothing_starts_while_the_probe_is_off() {
        assert!(!may_start(CAR_CRASH) && !keeps(CAR_CRASH));
    }
}
