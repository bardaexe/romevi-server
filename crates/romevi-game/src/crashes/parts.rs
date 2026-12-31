// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The crashes the guards put in by a near jump hold: the game reads through a part of an
//! entity, a car or a person that is not there, or through a list or table entry that went
//! away, or stops where it could wait. Each guard's crash offset is its guard's
//! (`crate::guards::missing_parts::CRASHES`). None of these places was read in this build's own
//! image yet: every guard checks the bytes at its site and its ways out, and stays out on any
//! other bytes.

use super::{Check, Crash, State};

/// How most of them were reached.
const MANY_ABOUT: &str = "many cars and people made and removed, not on demand (seen once)";
/// How the far move ones were reached.
const FAR_MOVE: &str = "seconds after a far move of the player, not on demand (seen once)";
/// How the ones found by reading the code were reached.
const READ_ONLY: &str = "not seen; found by reading the same code as a crash that was";

pub const CRASHES: &[Crash] = &[
    Crash {
        id: "entity-update-no-object",
        offsets: &[0x3BE_2871],
        what: "The entity update calls through an entity's object pointer, which is empty.",
        cause: "The pointer is used without a look; the guard takes the update's own way past \
                the call, as for an entity marked to be passed over.",
        reproduce: MANY_ABOUT,
        guard: Some("entity-update-no-object"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "wheel-car-instance-missing",
        offsets: &[0x11_19BD],
        what: "A wheel's update looks something up in its car's instance, which is missing.",
        cause: "The lookup reads the instance without a look; the guard answers nothing found.",
        reproduce: "many copies of cars made at once, not on demand (seen once)",
        guard: Some("wheel-car-instance-missing"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "siren-control-part-missing",
        offsets: &[0x3D2_051F],
        what: "A setter of a car's controls, reached by the siren native, given no control part.",
        cause: "A car just made has no control part yet; the guard returns without setting \
                anything.",
        reproduce: "the siren native on a car just made (seen once, in a player's report)",
        guard: Some("siren-control-part-missing"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "siren-control-part-missing-2",
        offsets: &[0x121_DDFF],
        what: "The second setter of a car's controls given no control part.",
        cause: "The same code as the first setter; the same guard.",
        reproduce: READ_ONLY,
        guard: Some("siren-control-part-missing-2"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "attach-mark-part-missing",
        offsets: &[0x128_ACF0],
        what: "Fastening an entity to one in another place marks a part the entity lacks.",
        cause: "Most callers check for the part and this one does not; the guard returns \
                without the mark.",
        reproduce: "seconds after a player came near another who held something (seen once)",
        guard: Some("attach-mark-part-missing"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "new-entity-bone-missing",
        offsets: &[0xBA_4B35],
        what: "Making a part of a new entity reads a bone's number through an empty pointer.",
        cause: "The model's bone data is read without a look; the guard takes the function's \
                way for a model without that bone.",
        reproduce: "many cars made after a teleport, not on demand (seen once)",
        guard: Some("new-entity-bone-missing"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "ped-writhe-part-missing",
        offsets: &[0x44F_41A4],
        what: "`IS_PED_IN_WRITHE` asked about a person without the part it reads.",
        cause: "The native reads a flag of the part at once; the guard answers no.",
        reproduce: "a script asking about a street person (seen in a player's report)",
        guard: Some("ped-writhe-part-missing"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "task-tree-missing",
        offsets: &[0x4F3_EA40],
        what: "The search of a person's task tree, given no tree (`IS_PED_ACTIVE_IN_SCENARIO`).",
        cause: "The native hands the tree on without a look; the guard finds no task.",
        reproduce: READ_ONLY,
        guard: Some("task-tree-missing"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "scenario-task-tree-missing",
        offsets: &[0x4FE_B671],
        what: "`GET_SCENARIO_POINT_TYPE_PED_IS_USING` asked about a person without a task tree.",
        cause: "The native reads the tree without a look; the guard answers 0.",
        reproduce: READ_ONLY,
        guard: Some("scenario-task-tree-missing"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "handle-sweep-shrunk",
        offsets: &[0x550_57FF],
        what: "An entity's handle list, swept while what the sweep calls shrinks it.",
        cause: "The count read again can be below the entries still to visit, and at 0 the \
                index wraps; the guard ends the sweep through its own end.",
        reproduce: "two players and many street people (seen twice)",
        guard: Some("handle-sweep-shrunk"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "timed-value-no-variants",
        offsets: &[0x4_BE1A],
        what: "A named value with time-of-day variants read from an item that has none.",
        cause: "The item's array of variants is read without a look; the guard answers the \
                function's value for an unknown entry.",
        reproduce: FAR_MOVE,
        guard: Some("timed-value-no-variants"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "timed-colour-no-variants",
        offsets: &[0x4_BFF4],
        what: "A named colour with time-of-day variants read from an item that has none.",
        cause: "The same read as the value's; the guard answers the table's default colour.",
        reproduce: READ_ONLY,
        guard: Some("timed-colour-no-variants"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "stream-reference-add-dead-head",
        offsets: &[0x503_67EC],
        what: "A stream reference added to a chain whose first entry was freed.",
        cause: "The old first entry's liveness test finds it dead, and the add reads through \
                it anyway; the guard starts a chain of its own, as for an empty one.",
        reproduce: FAR_MOVE,
        guard: Some("stream-reference-add-dead-head"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "job-wait-slots-full",
        offsets: &[0xC6_9488],
        what: "Every slot for a thread that waits for the game's jobs is taken.",
        cause: "The search for a slot stops the game (`int3`) instead of waiting; the guard \
                waits a millisecond and searches again.",
        reproduce: "ten seconds after a player was moved into a new session (seen once)",
        guard: Some("job-wait-slots-full"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "loading-screen-before-buffers",
        offsets: &[0x3_1F50],
        what: "The loading screen is drawn before the frame buffers it builds in exist.",
        cause: "The render thread can draw before the graphics setup ran, and the buffer stops \
                the game (`int3`); the guard leaves the picture out until the buffer is there.",
        reproduce: "a cold start (a few in a hundred on a test machine)",
        guard: Some("loading-screen-before-buffers"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "freed-part-layers",
        offsets: &[0x11_622F],
        what: "A drawn part of a car is asked whether it has anything to draw after its list of \
               layers was freed.",
        cause: "The drawn part keeps the list's address without a reference, and the list goes \
                when the part is taken off; the guard answers nothing to draw when the list has \
                no vtable of the game's before it or holds more than its room.",
        reproduce: "not reproduced on demand; seen once about a minute and a half after many \
                    parts of a street car in view were changed",
        guard: Some("freed-part-layers"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "car-bone-matrices-missing",
        offsets: &[0x2_F049],
        what: "A car's bones are placed while the car has no matrices for them.",
        cause: "The placing clears a mark in each bone's matrix without a look; the guard takes \
                the function's own way out, and the car's bones keep their place for that frame.",
        reproduce: "many cars about, not on demand (seen once)",
        guard: Some("car-bone-matrices-missing"),
        check: Check::Stub,
        state: State::Guarded,
    },
    Crash {
        id: "prop-holder-gone",
        offsets: &[0x197_B407],
        what: "A prop a person held in a scenario is let go after the person was removed.",
        cause: "The letting go reads the person who held the prop without a look; the guard \
                takes the function's own way out when the holder is gone, and the prop is not \
                let go that once.",
        reproduce: "not reproduced on demand; reported once, right after a person in a scenario \
                    was removed",
        guard: Some("prop-holder-gone"),
        check: Check::Stub,
        state: State::Guarded,
    },
];
