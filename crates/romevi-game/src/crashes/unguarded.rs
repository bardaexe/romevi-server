// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Known crashes of this build that no crash guard holds: the framework never takes the way
//! that leads to them, or refuses it, or they are still open. Their offsets are from crash
//! reports, so the framework's log can name one when a native faults there.

use super::{Check, Crash, State};

pub const CRASHES: &[Crash] = &[
    Crash {
        id: "vehicle-destroy-gone",
        offsets: &[0x236_3D4C],
        what: "A vehicle destroyed after the game already took it away.",
        cause: "The destroy (`+0x2363D20`) looks the vehicle up by its own handle (`+0x4DB6340`) \
                and reads the answer unchecked: 0 when the handle's slot is free.",
        reproduce: "a traffic car the game removed, destroyed again by the code that took it over",
        guard: None,
        check: Check::None,
        state: State::Skipped(
            "the framework deletes only through `DELETE_ENTITY`, and only an entity the game's \
             own lookup still finds",
        ),
    },
    Crash {
        id: "script-fire-owner",
        offsets: &[0x19F_4535],
        what: "A fire started with `START_SCRIPT_FIRE` while no game script runs.",
        cause: "The native makes the fire, then files it in the running script's handle list \
                without checking there is one.",
        reproduce: "`START_SCRIPT_FIRE` called between the game's script runs",
        guard: None,
        check: Check::None,
        state: State::Skipped("the framework's natives run in its own script thread's scope"),
    },
    Crash {
        id: "freed-ped-slot",
        offsets: &[0x76_442A],
        what: "A timed job reads a ped slot freed since the game's own prune of its lists.",
        cause: "The game prunes freed slots from its ped lists, but a timed job walks the same \
                lists without checking a slot is still in use, and reads through a null object.",
        reproduce: "seen after a lost connection, and while falling under the map",
        guard: None,
        check: Check::None,
        state: State::Open,
    },
    Crash {
        id: "stream-name-taken",
        offsets: &[0x258_E3B2],
        what: "A streamed file registered under a name the game already has.",
        cause: "The registration (`+0x258E220`) stops the game (`int3`) when the name belongs to \
                one of its own assets.",
        reproduce: "a server's stream file named like a stock model or texture",
        guard: None,
        check: Check::Framework,
        state: State::Refused,
    },
];
