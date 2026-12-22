// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The crashes the older crash guards hold (`crate::guards`, the lists `sites::first` and
//! `sites::later`): each at its guard's site, found in crash reports with other players about.
//! Each guard's stub is run by its stub test; whether it keeps the game running there can only
//! be seen in the game.

use super::{Check, Crash, State};

/// Each such crash's cause and how it was reached.
const CAUSE: &str = "The game reads through a pointer it does not check; the guard checks it and \
                     takes the function's own way out.";
const REPORTS: &str = "playing with other players near (crash reports)";

/// The crash its guard `name` holds at `offsets`.
const fn guarded(name: &'static str, offsets: &'static [u64], what: &'static str) -> Crash {
    Crash {
        id: name,
        offsets,
        what,
        cause: CAUSE,
        reproduce: REPORTS,
        guard: Some(name),
        check: Check::Stub,
        state: State::Guarded,
    }
}

pub const CRASHES: &[Crash] = &[
    guarded(
        "list walk",
        &[0x1EC_8C2F],
        "A list walk reaches an entry that is gone.",
    ),
    guarded(
        "part update",
        &[0x506_E0A0],
        "A part's update reads a part that is gone.",
    ),
    guarded(
        "empty getter",
        &[0x4E3_FA80],
        "A getter reads through an object that is empty.",
    ),
    guarded(
        "part place",
        &[0x5CA_E950],
        "Placing a part reads a part that is gone.",
    ),
    guarded(
        "vehicle update lookup",
        &[0x35F_43BA],
        "A vehicle's update looks up a vehicle that is gone.",
    ),
    guarded(
        "update allocation",
        &[0x153_7542],
        "The update queue allocates for an entity that is gone.",
    ),
    guarded(
        "update record",
        &[0x153_7562],
        "The update queue writes a record for an entity that is gone.",
    ),
    guarded(
        "update array",
        &[0x153_73FA],
        "The update queue's array holds an entry that is gone.",
    ),
    guarded(
        "update array scan",
        &[0x153_744C],
        "The update queue's scan reaches an entry that is gone.",
    ),
    guarded(
        "vehicle update boundary",
        &[0x3D0_12A9],
        "A vehicle's update reads its bounds without them.",
    ),
    guarded(
        "vehicle later consumer",
        &[0x388_9977],
        "A later step reads a vehicle that is gone.",
    ),
    guarded(
        "vehicle motion boundary",
        &[0x3CF_ED30],
        "A vehicle's motion reads its bounds without them.",
    ),
    guarded(
        "vehicle motion consumer",
        &[0x3D0_3745],
        "A vehicle's motion reads a vehicle that is gone.",
    ),
    guarded(
        "vehicle part set",
        &[0x518_D3C0],
        "A vehicle's part set reads a part that is gone.",
    ),
    guarded(
        "vehicle collision target",
        &[0x505_AC22],
        "A vehicle's collision reads a target that is gone.",
    ),
    guarded(
        "vehicle part physics",
        &[0x513_64AE],
        "A vehicle part's physics reads a part that is gone.",
    ),
    guarded(
        "linked object",
        &[0x81_2884],
        "An object's link reads an object that is gone.",
    ),
    guarded(
        "ground check",
        &[0x33A_E923],
        "A ground check reads an entity that is gone.",
    ),
    guarded(
        "world unload",
        &[0x81_0BB0],
        "Unloading part of the world reads what is gone.",
    ),
    guarded(
        "vehicle contact surface",
        &[0x2C_7B4C],
        "A vehicle's contact reads a surface that is gone.",
    ),
    guarded(
        "missing movement",
        &[0x19E_3406],
        "A ped's movement is missing when it is copied.",
    ),
    guarded(
        "contacts given back",
        &[0x4E5_10E0],
        "The contact lists are given back while in use.",
    ),
    guarded(
        "held object",
        &[0x518_D310],
        "An object a ped holds is gone.",
    ),
    guarded("vehicle piece", &[0xDE_33DB], "A vehicle's piece is gone."),
    guarded(
        "missing list",
        &[0x519_FF3C],
        "A list is read that is not there.",
    ),
    guarded(
        "model part",
        &[0x521_967C],
        "A model's part is read that is not there.",
    ),
    guarded(
        "driver's animation",
        &[0x4E6_EA20],
        "A driver's animation reads a subject that is gone.",
    ),
    guarded(
        "handbrake",
        &[0x529_9B00],
        "The handbrake reads a vehicle that is gone.",
    ),
    guarded(
        "vehicle controls",
        &[0x4EC_2F60],
        "A vehicle's controls read a vehicle that is gone.",
    ),
    guarded(
        "blip lookup",
        &[0x548_F2D0],
        "A blip's lookup reads an entity that is gone.",
    ),
    guarded(
        "frame flip",
        &[0x9B_2AF4],
        "The frame's flip reads what is gone.",
    ),
    guarded(
        "missing model info",
        &[0x62_568F],
        "An entity's model information is missing.",
    ),
];
