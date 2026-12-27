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
    Crash {
        id: "script-null-pointer-read",
        offsets: &[0x3DE_5770, 0x3DE_5F4F],
        what: "The story script reads or writes a field of an object that is not there.",
        cause: "Two of the script interpreter's instructions go through a pointer off the \
                script's stack without a look (the read often after a change of the player's \
                model). No guard: the only way out ends or unwinds the script's run inside the \
                interpreter, and the framework's own script thread runs the same program.",
        reproduce: "player reports, half of them after a change of the player's model",
        guard: None,
        check: Check::None,
        state: State::Open,
    },
    Crash {
        id: "skeleton-element-past-end",
        offsets: &[0x4DA_10B9],
        what: "A skeleton element looked up past the last one, as a breakable object updates.",
        cause: "The walk over the skeleton's parts does not stop at their count. No guard: the \
                function has no answer for \"not found\", and every caller reads the element at \
                once, so a guard would have to make one up.",
        reproduce: "one old player report, never seen again",
        guard: None,
        check: Check::None,
        state: State::Open,
    },
    Crash {
        id: "entity-lookup-destroyed",
        offsets: &[0xD3_506D],
        what: "A script's handle still leads to a car that was destroyed.",
        cause: "The typed lookup calls through what is left of the entity's vtable. No guard: \
                the check would sit in the lookup every entity native goes through, on one \
                report; the framework's natives refuse a handle the game's lookup does not find.",
        reproduce: "one player report, from a car native",
        guard: None,
        check: Check::None,
        state: State::Open,
    },
    Crash {
        id: "listener-list-unmapped",
        offsets: &[0x4E9_8DDF],
        what: "The listener broadcast walks a list that is no longer there.",
        cause: "The list pointer looks good and points at nothing. No guard: no stub can tell \
                that without a memory query on a function with more than a thousand callers.",
        reproduce: "seconds after a far move of the player (one report)",
        guard: None,
        check: Check::None,
        state: State::Open,
    },
    Crash {
        id: "handling-name-unknown",
        offsets: &[0x54D_0809],
        what: "A car whose variation names a handling the game does not have.",
        cause: "The handling is looked up by name and copied without a look. No guard yet: only \
                a car a server adds can name one, and servers do not give the game cars yet.",
        reproduce: "a server with added cars (one player report)",
        guard: None,
        check: Check::None,
        state: State::Open,
    },
    Crash {
        id: "vehicle-part-walk-endless",
        offsets: &[0x7C_A89A],
        what: "A car's chassis part that lists no parts is put on again and again.",
        cause: "Putting a chassis part on calls itself for every part without parts of its own, \
                this one included, until the stack is full. No guard yet: only a car a server \
                adds can have such a chassis.",
        reproduce: "a server's menu making the same added car (two player reports)",
        guard: None,
        check: Check::None,
        state: State::Open,
    },
    Crash {
        id: "freed-model-part",
        offsets: &[0x506_5288],
        what: "A person's model part looked up in a model resource that was freed.",
        cause: "The lookup calls through the resource's first field, which a freed block has \
                cleared. No guard: the test would read through a register whose meaning at the \
                place no byte of the game's code there shows, so it could fault where the game \
                does not.",
        reproduce: "a test with two games and shared traffic (seen once)",
        guard: None,
        check: Check::None,
        state: State::Open,
    },
];
