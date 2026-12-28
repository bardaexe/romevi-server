// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's explosion types by number, as `tools/natives/explosions.py` made them from the game
//! catalog. Not edited by hand.
use super::kinds::{Kind, kind};

/// Damage, its edge's, inner radius, radius, and whether it leaves a fire, by type number.
pub(super) const TABLE: [Kind; 68] = [
    // 0: grenade
    kind(100.0, 37.5, 0.0, 6.0, false),
    // 1: stickybomb
    kind(100.0, 37.5, 0.0, 3.0, false),
    // 2: molotov
    kind(15.0, 2.0, 0.0, 2.0, true),
    // 3: molotov volatile
    kind(30.0, 4.5, 0.0, 6.0, true),
    // 4: hi octane
    kind(25.0, 2.5, 0.0, 5.0, true),
    // 5: car
    kind(100.0, 30.0, 5.19, 7.0, true),
    // 6: plane
    kind(100.0, 37.5, 7.33, 9.0, true),
    // 7: petrol pump
    kind(100.0, 37.5, 6.93, 8.5, true),
    // 8: dir steam
    kind(5.0, 0.0, 0.0, 3.0, false),
    // 9: dir flame
    kind(20.0, 0.0, 0.0, 1.5, true),
    // 10: dir water hydrant
    kind(0.0, 0.0, 0.0, 3.0, false),
    // 11: boat
    kind(100.0, 30.0, 5.19, 7.0, true),
    // 12: bullet
    kind(100.0, 25.0, 0.0, 2.0, false),
    // 13: smokegrenade
    kind(5.0, 0.0, 0.0, 3.0, false),
    // 14: bzgas
    kind(5.0, 0.0, 0.0, 3.0, false),
    // 15: gas canister
    kind(75.0, 50.0, 0.0, 3.0, true),
    // 16: extinguisher
    kind(37.5, 25.0, 0.0, 1.5, false),
    // 17: train
    kind(100.0, 100.0, 9.0, 9.0, true),
    // 18: dir flame explode
    kind(15.0, 2.0, 0.0, 2.5, true),
    // 19: vehicle bullet
    kind(100.0, 10.0, 0.0, 2.0, false),
    // 20: bird crap
    kind(0.0, 0.0, 0.0, 1.0, false),
    // 21: firework
    kind(25.0, 7.5, 0.0, 3.0, false),
    // 22: torpedo
    kind(100.0, 37.5, 3.53, 5.0, false),
    // 23: torpedo underwater
    kind(100.0, 37.5, 3.53, 5.0, false),
    // 24: lantern
    kind(25.0, 25.0, 0.0, 3.0, false),
    // 25: dynamite
    kind(100.0, 37.5, 4.24, 6.0, false),
    // 26: dynamitestack
    kind(100.0, 12.5, 5.68, 9.0, false),
    // 27: dynamite volatile
    kind(100.0, 37.5, 6.11, 7.5, false),
    // 28: no known name
    kind(25.0, 25.0, 0.0, 2.0, false),
    // 29: placed dynamite
    kind(100.0, 37.5, 4.24, 6.0, false),
    // 30: fire arrow
    kind(0.0, 0.0, 0.0, 0.5, false),
    // 31: dynamite arrow
    kind(100.0, 37.5, 4.15, 6.0, false),
    // 32: phosphorous bullet
    kind(100.0, 25.0, 0.0, 2.0, false),
    // 33: lightning strike
    kind(100.0, 37.5, 3.53, 5.0, false),
    // 34: tracking arrow
    kind(0.0, 0.0, 0.0, 0.5, false),
    // 35: no known name
    kind(100.0, 15.0, 2.55, 4.0, false),
    // 36: dir gas canister
    kind(50.0, 50.0, 0.0, 0.5, true),
    // 37: flare
    kind(0.0, 0.0, 0.0, 1.0, false),
    // 38: rocket
    kind(100.0, 25.0, 4.67, 7.0, false),
    // 39: tanker
    kind(100.0, 25.0, 6.67, 10.0, true),
    // 40: no known name
    kind(100.0, 100.0, 5.0, 5.0, false),
    // 41: gas canister small
    kind(100.0, 37.5, 1.06, 1.5, true),
    // 42: gas canister medium
    kind(100.0, 37.5, 3.18, 4.5, true),
    // 43: gas canister large
    kind(100.0, 37.5, 8.15, 10.0, true),
    // 44: petrol can
    kind(100.0, 12.5, 1.34, 6.01, true),
    // 45: truck
    kind(100.0, 30.0, 4.44, 6.0, true),
    // 46: no known name
    kind(0.0, 0.0, 0.0, 1.5, false),
    // 47: no known name
    kind(0.0, 0.0, 0.0, 1.5, false),
    // 48: extinguisher water
    kind(0.0, 0.0, 0.0, 1.5, false),
    // 49: no known name
    kind(0.0, 0.0, 0.0, 1.0, false),
    // 50: no known name
    kind(100.0, 15.0, 2.22, 6.0, false),
    // 51: no known name
    kind(100.0, 37.5, 7.33, 9.0, false),
    // 52: dir air
    kind(5.0, 0.0, 0.0, 1.5, false),
    // 53: no known name
    kind(0.25, 0.0, 0.0, 15.0, false),
    // 54: no known name
    kind(100.0, 37.5, 2.12, 3.0, false),
    // 55: gas barrel
    kind(100.0, 25.0, 0.0, 7.5, true),
    // 56: heli
    kind(100.0, 25.0, 5.0, 7.5, true),
    // 57: car engine
    kind(0.0, 0.0, 0.0, 0.5, false),
    // 58: no known name
    kind(62.5, 12.5, 0.0, 1.0, false),
    // 59: no known name
    kind(15.0, 2.0, 0.0, 2.0, false),
    // 60: no known name
    kind(12.5, 5.0, 0.0, 1.0, false),
    // 61: car electric
    kind(100.0, 30.0, 5.19, 7.0, false),
    // 62: no known name
    kind(0.0, 0.0, 0.0, 3.0, false),
    // 63: no known name
    kind(0.0, 0.0, 0.0, 3.0, false),
    // 64: no known name
    kind(75.0, 25.0, 0.0, 3.0, false),
    // 65: no known name
    kind(37.5, 25.0, 0.0, 1.5, false),
    // 66: no known name
    kind(15.0, 2.0, 0.0, 1.25, false),
    // 67: no known name
    kind(0.0, 0.0, 0.0, 1.5, false),
];
