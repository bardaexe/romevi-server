// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/crashfix.rs` (`apply`, `later_guards`; the full component pool from commit
// 7e84381). Changed by the ROME VI contributors, 2026: the guards are a list of values (where,
// what is replaced, the stub, the bytes around it that must hold too) that the installer goes
// through, instead of calls in a row; the seat walk's guard is left out (`title.rs` says why).

//! Every guard, for the title at `base`: where it goes, the bytes it replaces, its stub, and
//! the bytes elsewhere its stub relies on (a way out it jumps to, a frame it unwinds), which
//! must be this build's too or the guard is not put in.

use super::code::JUMP_LEN;
use super::{owners, parts, reread, teardown, title, update, vehicle, world};

/// One guard, ready to put in.
pub(crate) struct Site {
    /// What it guards, for the log.
    pub(crate) name: &'static str,
    pub(crate) at: usize,
    /// The bytes that must be at `at`: this build's.
    pub(crate) expect: Vec<u8>,
    /// How many bytes the jump replaces (at least [`JUMP_LEN`]).
    pub(crate) len: usize,
    pub(crate) stub: Vec<u8>,
    /// Bytes elsewhere that must be this build's too: where they are, and what.
    pub(crate) context: Vec<(usize, Vec<u8>)>,
}

impl Site {
    fn new(name: &'static str, at: usize, expect: &[u8], stub: Vec<u8>) -> Self {
        Site {
            name,
            at,
            expect: expect.to_vec(),
            len: expect.len().max(JUMP_LEN),
            stub,
            context: Vec::new(),
        }
    }

    /// The same, as long as the bytes at `at` (relative to `base`) are `bytes` too.
    fn needs(mut self, base: usize, at: usize, bytes: &[u8]) -> Self {
        self.context.push((base + at, bytes.to_vec()));
        self
    }
}

/// What the guards' stubs call that is not the title's: a short sleep (the contact lists'
/// lock waits with it), and a block of zeroed locks of their own.
pub(crate) struct Helpers {
    pub(crate) sleep: usize,
    /// [`LOCK_WORDS`] zeroed u32, or 0 when there was no memory for them: the contact lists'
    /// [`world::CONTACTS_LOCKS`], then the owner map's.
    pub(crate) locks: usize,
}

/// How many u32 locks the guards use: the contact lists', then one for the owner map.
pub(crate) const LOCK_WORDS: usize = world::CONTACTS_LOCKS + 1;

impl Helpers {
    /// The owner map's lock: the word after the contact lists'.
    fn owner_lock(&self) -> usize {
        self.locks + world::CONTACTS_LOCKS * size_of::<u32>()
    }
}

/// The first guards: those of FasterMP's `apply`, in its order.
pub(crate) fn first(base: usize) -> Vec<Site> {
    use title::*;
    let after = |at: usize, bytes: &[u8]| base + at + bytes.len();
    let mut walk = Site::new(
        "list walk",
        base + AT,
        &EXPECT,
        title::walk(base + FINISHED, base + NEXT),
    );
    walk.len = LEN;
    vec![
        walk,
        Site::new(
            "part update",
            base + PART_AT,
            &PART_EXPECT,
            guard_part(base + PART_AT, &PART_EXPECT),
        ),
        Site::new("empty getter", base + GET_AT, &GET_EXPECT, getter()),
        Site::new(
            "part place",
            base + PLACE_AT,
            &PLACE_EXPECT,
            guard_part(base + PLACE_AT, &PLACE_EXPECT),
        ),
        Site::new(
            "vehicle update lookup",
            base + vehicle::VEHICLE_AT,
            &vehicle::VEHICLE_BYTES,
            vehicle::vehicle(
                after(vehicle::VEHICLE_AT, &vehicle::VEHICLE_BYTES),
                base + vehicle::VEHICLE_FAILURE,
            ),
        ),
    ]
    .into_iter()
    .chain(update_machine(base))
    .chain(vehicle_physics(base))
    .collect()
}

/// The update state machine: setup can leave a partial allocation; take the original failure
/// path, which releases any owned record/array and resets the update state. Recheck after the
/// intervening title helper as well.
fn update_machine(base: usize) -> Vec<Site> {
    use update::*;
    let after = |at: usize, bytes: &[u8]| base + at + bytes.len();
    vec![
        Site::new(
            "update allocation",
            base + SETUP_AT,
            &SETUP_BYTES,
            setup(after(SETUP_AT, &SETUP_BYTES), base + FAILURE),
        ),
        Site::new(
            "update record",
            base + RECORD_AT,
            &RECORD_BYTES,
            record(after(RECORD_AT, &RECORD_BYTES), base + FAILURE),
        ),
        Site::new(
            "update array",
            base + ARRAY_AT,
            &ARRAY_BYTES,
            array(after(ARRAY_AT, &ARRAY_BYTES), base + ARRAY_FAILURE),
        ),
        Site::new(
            "update array scan",
            base + ARRAY_SCAN_AT,
            &ARRAY_SCAN_BYTES,
            array_scan(
                after(ARRAY_SCAN_AT, &ARRAY_SCAN_BYTES),
                base + ARRAY_FAILURE,
            ),
        ),
    ]
}

/// A vehicle's update, motion, parts and collisions; then the linked object, the ground check
/// and the world's unload.
fn vehicle_physics(base: usize) -> Vec<Site> {
    use vehicle::*;
    let after = |at: usize, bytes: &[u8]| base + at + bytes.len();
    vec![
        // The early exit also depends on the original completed stack prologue, not just the
        // displaced call instructions. Refuse a modified frame.
        Site::new(
            "vehicle update boundary",
            base + BOUNDARY_AT,
            &BOUNDARY_BYTES,
            boundary(
                after(BOUNDARY_AT, &BOUNDARY_BYTES),
                base + VEHICLE_LOOKUP,
                base + BOUNDARY_FIRST,
                base + BOUNDARY_SECOND,
            ),
        )
        .needs(base, BOUNDARY_PROLOGUE_AT, &BOUNDARY_PROLOGUE),
        Site::new(
            "vehicle later consumer",
            base + SECOND_VEHICLE_AT,
            &SECOND_VEHICLE_BYTES,
            second_vehicle(
                after(SECOND_VEHICLE_AT, &SECOND_VEHICLE_BYTES),
                base + SECOND_VEHICLE_FAILURE,
                base + VEHICLE_LOOKUP,
            ),
        ),
        Site::new(
            "vehicle motion boundary",
            base + MOTION_ENTRY_AT,
            &MOTION_ENTRY_BYTES,
            motion_entry(
                after(MOTION_ENTRY_AT, &MOTION_ENTRY_BYTES),
                base + VEHICLE_LOOKUP,
            ),
        ),
        Site::new(
            "vehicle motion consumer",
            base + MOTION_AT,
            &MOTION_BYTES,
            motion(
                after(MOTION_AT, &MOTION_BYTES),
                base + MOTION_FAILURE,
                base + VEHICLE_LOOKUP,
            ),
        ),
        Site::new(
            "vehicle part set",
            base + PARTS_AT,
            &PARTS_BYTES,
            parts(after(PARTS_AT, &PARTS_BYTES)),
        ),
        Site::new(
            "vehicle collision target",
            base + COLLISION_AT,
            &COLLISION_BYTES,
            collision(
                after(COLLISION_AT, &COLLISION_BYTES),
                base + COLLISION_COMMON,
                base + VEHICLE_LOOKUP,
            ),
        ),
        Site::new(
            "vehicle part physics",
            base + STEER_AT,
            &STEER_BYTES,
            steer(after(STEER_AT, &STEER_BYTES), base + STEER_EXIT_AT),
        )
        .needs(base, STEER_ENTRY_AT, &STEER_ENTRY)
        .needs(base, STEER_EXIT_AT, &STEER_EXIT),
    ]
    .into_iter()
    .chain(world_objects(base))
    .collect()
}

/// The linked object, the ground check, the world's unload; then the contact surface.
fn world_objects(base: usize) -> Vec<Site> {
    use world::*;
    let after = |at: usize, bytes: &[u8]| base + at + bytes.len();
    vec![
        Site::new(
            "linked object",
            base + LINK_AT,
            &LINK_BYTES,
            link(after(LINK_AT, &LINK_BYTES), base + LINK_GONE),
        )
        .needs(base, LINK_GONE, &LINK_GONE_BYTES),
        Site::new(
            "ground check",
            base + GROUND_AT,
            &GROUND_BYTES,
            ground(after(GROUND_AT, &GROUND_BYTES), base + GROUND_NONE),
        )
        .needs(base, GROUND_NONE, &GROUND_NONE_BYTES),
        Site::new(
            "world unload",
            base + DESTROY_AT,
            &DESTROY_BYTES,
            destroy(after(DESTROY_AT, &DESTROY_BYTES), base + REGISTERED),
        ),
        // Keep the original missing-contact continuation: it writes the loop's zero vector,
        // then runs the normal per-part cleanup and next iteration.
        Site::new(
            "vehicle contact surface",
            base + vehicle::CONTACT_AT,
            &vehicle::CONTACT_BYTES,
            vehicle::contact(
                after(vehicle::CONTACT_AT, &vehicle::CONTACT_BYTES),
                base + vehicle::CONTACT_EMPTY,
                base + vehicle::CONTACT_SAMPLER,
            ),
        )
        .needs(base, vehicle::CONTACT_EMPTY, &vehicle::CONTACT_EMPTY_BYTES)
        .needs(base, vehicle::CONTACT_ARGS_AT, &vehicle::CONTACT_ARGS)
        .needs(base, vehicle::CONTACT_ZERO_AT, &vehicle::CONTACT_ZERO),
    ]
}

/// Found from crash reports on 2026-12-12 and after: FasterMP's `later_guards`, in its order.
pub(crate) fn later(base: usize, helpers: &Helpers) -> Vec<Site> {
    let after = |at: usize, bytes: &[u8]| base + at + bytes.len();
    let mut missing_movement = Site::new(
        "missing movement",
        base + title::CLONE,
        &title::CLONE_HEAD,
        title::clone_guard(base),
    );
    for (at, bytes) in title::clone_context() {
        missing_movement = missing_movement.needs(base, at, bytes);
    }
    let full_components = Site::new(
        "full component pool",
        base + title::COMPONENT_AT,
        &title::COMPONENT_BYTES,
        title::component_guard(base),
    )
    .needs(base, title::COMPONENT_NONE, &title::COMPONENT_NONE_BYTES)
    .needs(
        base,
        title::COMPONENT_NONE - title::COMPONENT_RETURN_BEFORE,
        &title::COMPONENT_RETURN,
    );
    let mut sites = vec![missing_movement, full_components];
    if helpers.locks != 0 {
        sites.push(Site::new(
            "contacts given back",
            base + world::CONTACTS_AT,
            &world::CONTACTS_BYTES,
            world::contacts(
                after(world::CONTACTS_AT, &world::CONTACTS_BYTES),
                base + world::CONTACTS_FIRST,
                helpers.locks,
                helpers.sleep,
            ),
        ));
    }
    sites.extend(later_objects(base));
    sites.extend(later_natives(base));
    sites.extend(vehicle_parts(base));
    sites.extend(owned(base, helpers));
    sites.extend(read_again(base));
    sites.extend(task_teardown(base));
    sites
}

/// A vehicle part's update reading its entity and its physics body again, and the frame's
/// ranking of parts past its list's room. Each needs its way out to be this build's too.
fn vehicle_parts(base: usize) -> Vec<Site> {
    use parts::*;
    let after = |at: usize, bytes: &[u8]| base + at + bytes.len();
    vec![
        Site::new(
            "part entity",
            base + LINK_AT,
            &LINK_BYTES,
            link(after(LINK_AT, &LINK_BYTES), base + LINK_OTHER),
        )
        .needs(base, LINK_OTHER, &LINK_OTHER_BYTES),
        Site::new(
            "part entity kind",
            base + KIND_AT,
            &KIND_BYTES,
            kind(after(KIND_AT, &KIND_BYTES), base + KIND_OTHER),
        )
        .needs(base, KIND_OTHER, &KIND_OTHER_BYTES),
        Site::new(
            "part entity nearby",
            base + NEAR_AT,
            &NEAR_BYTES,
            near(
                after(NEAR_AT, &NEAR_BYTES),
                base + UPDATE_END,
                base + NEAR_LOOKUP,
            ),
        )
        .needs(base, UPDATE_END, &UPDATE_END_BYTES),
        Site::new(
            "part body",
            base + BODY_AT,
            &BODY_BYTES,
            body(after(BODY_AT, &BODY_BYTES), base + UPDATE_END),
        )
        .needs(base, UPDATE_END, &UPDATE_END_BYTES),
        Site::new(
            "ranked parts",
            base + RANK_AT,
            &RANK_BYTES,
            rank(after(RANK_AT, &RANK_BYTES), base + RANK_NEXT),
        )
        .needs(base, RANK_NEXT, &RANK_NEXT_BYTES)
        .needs(base, RANK_FRAME_AT, &RANK_FRAME_BYTES)
        .needs(base, RANK_LIST_AT, &RANK_LIST_BYTES),
        Site::new(
            "vehicle record",
            base + RECORD_AT,
            &RECORD_BYTES,
            record(after(RECORD_AT, &RECORD_BYTES), base + RECORD_EMPTY),
        )
        .needs(base, RECORD_EMPTY, &RECORD_EMPTY_BYTES),
    ]
}

/// What an owner holds: its map of the entities touching it (both jobs under one lock, or
/// neither), a motion task's link, a person's record, an object's handle.
fn owned(base: usize, helpers: &Helpers) -> Vec<Site> {
    use owners::*;
    let after = |at: usize, bytes: &[u8]| base + at + bytes.len();
    let mut sites = Vec::new();
    if helpers.locks != 0 && helpers.sleep != 0 {
        for (name, at, bytes) in [
            ("owner map", OWNER_JOB_AT, &OWNER_JOB_BYTES),
            ("owner map reader", OWNER_READ_AT, &OWNER_READ_BYTES),
        ] {
            let stub = serial(bytes, after(at, bytes), helpers.owner_lock(), helpers.sleep);
            sites.push(
                Site::new(name, base + at, bytes, stub)
                    .needs(base, OWNER_JOB_MAP_AT, &OWNER_JOB_MAP_BYTES)
                    .needs(base, OWNER_READ_MAP_AT, &OWNER_READ_MAP_BYTES),
            );
        }
    }
    let vtables = Range {
        from: base + TITLE_RDATA.0,
        to: base + TITLE_RDATA.1,
    };
    let code = Range {
        from: base + TITLE_CODE.0,
        to: base + TITLE_CODE.1,
    };
    for (name, at, bytes, none, none_bytes) in [
        (
            "task link",
            TASK_AT,
            &TASK_BYTES,
            TASK_NONE,
            &TASK_NONE_BYTES,
        ),
        (
            "task link twin",
            TWIN_AT,
            &TWIN_BYTES,
            TWIN_NONE,
            &TWIN_NONE_BYTES,
        ),
    ] {
        let call_at = after(at, bytes);
        let stub = task_link(call_at, base + none, &vtables, &code, base + world::STOP_AT);
        sites.push(
            Site::new(name, base + at, bytes, stub)
                .needs(base, none, none_bytes)
                .needs(base, at + bytes.len(), &TASK_CALL)
                .needs(base, world::STOP_AT, &world::STOP_BYTES),
        );
    }
    sites.push(
        Site::new(
            "record owner",
            base + RECORD_OWNER_AT,
            &RECORD_OWNER_BYTES,
            record_owner(
                after(RECORD_OWNER_AT, &RECORD_OWNER_BYTES),
                base + RECORD_OWNER_NONE,
            ),
        )
        .needs(base, RECORD_OWNER_NONE, &RECORD_OWNER_NONE_BYTES),
    );
    sites.push(
        Site::new(
            "person entering",
            base + ENTERING_AT,
            &ENTERING_BYTES,
            entering(
                after(ENTERING_AT, &ENTERING_BYTES),
                base + ENTERING_NOTHING,
                base + ENTERING_LOOKUP,
            ),
        )
        .needs(base, ENTERING_NOTHING, &ENTERING_NOTHING_BYTES),
    );
    sites.push(
        Site::new(
            "update handle",
            base + HANDLE_AT,
            &HANDLE_BYTES,
            handle(base + HANDLE_END),
        )
        .needs(base, HANDLE_END, &HANDLE_END_BYTES),
    );
    sites
}

/// Links read again after they were checked: a body's physics link, an entity's target, a bone
/// target, a scene list's processor. Each needs the function's own way for a missing link to be
/// this build's too.
fn read_again(base: usize) -> Vec<Site> {
    use reread::*;
    let after = |at: usize, bytes: &[u8]| base + at + bytes.len();
    vec![
        Site::new(
            "body link",
            base + BODY_LINK_AT,
            &BODY_LINK_BYTES,
            body_link(after(BODY_LINK_AT, &BODY_LINK_BYTES), base + BODY_LINK_NONE),
        )
        .needs(base, BODY_LINK_NONE, &BODY_LINK_NONE_BYTES),
        Site::new(
            "gone target",
            base + TARGET_AT,
            &TARGET_BYTES,
            target(
                after(TARGET_AT, &TARGET_BYTES),
                base + TARGET_OUT,
                base + TARGET_RESOLVE,
            ),
        )
        .needs(base, TARGET_OUT, &TARGET_OUT_BYTES),
        Site::new(
            "bone target",
            base + BONE_TARGET_AT,
            &BONE_TARGET_BYTES,
            bone_target(
                after(BONE_TARGET_AT, &BONE_TARGET_BYTES),
                base + BONE_TARGET_NONE,
                base + BONE_TARGET_LOOKUP,
            ),
        )
        .needs(base, BONE_TARGET_NONE, &BONE_TARGET_NONE_BYTES),
        Site::new(
            "scene list processor",
            base + SUBMIT_AT,
            &SUBMIT_BYTES,
            submit(after(SUBMIT_AT, &SUBMIT_BYTES), base + SUBMIT_NONE),
        )
        .needs(base, SUBMIT_NONE, &SUBMIT_NONE_BYTES),
    ]
}

/// A person's task teardown: the link set and cleared on its owner, and the listeners' match.
/// Each site goes in on its own: one refused never keeps another out.
fn task_teardown(base: usize) -> Vec<Site> {
    use teardown::*;
    vec![
        Site::new(
            "ped teardown link set",
            base + SET_AT,
            &SET_BYTES,
            set(base + SET_AT + SET_BYTES.len(), base + SET_HELPER),
        )
        .needs(base, ENTRY_AT, &ENTRY_BYTES)
        .needs(base, SET_HELPER, &SET_HELPER_BYTES),
        Site::new(
            "ped teardown link clear",
            base + CLEAR_AT,
            &CLEAR_BYTES,
            clear(base + CLEAR_HELPER),
        )
        .needs(base, CLEAR_HELPER, &CLEAR_HELPER_BYTES),
        Site::new(
            "ped teardown owner match",
            base + OWNER_MATCH_AT,
            &OWNER_MATCH_BYTES,
            owner_match(base + OWNER_MATCH_CALLEE),
        ),
    ]
}

/// What an object holds, a vehicle's piece, a list, a model's part.
fn later_objects(base: usize) -> Vec<Site> {
    use vehicle::*;
    use world::*;
    let after = |at: usize, bytes: &[u8]| base + at + bytes.len();
    vec![
        Site::new(
            "held object",
            base + HELD_AT,
            &HELD_BYTES,
            held(after(HELD_AT, &HELD_BYTES)),
        ),
        Site::new(
            "vehicle piece",
            base + PIECE_AT,
            &PIECE_BYTES,
            piece(after(PIECE_AT, &PIECE_BYTES), base + PIECE_OTHER),
        ),
        Site::new(
            "missing list",
            base + LIST_AT,
            &LIST_BYTES,
            list(after(LIST_AT, &LIST_BYTES), base + LIST_EMPTY),
        ),
        Site::new(
            "model part",
            base + MODEL_PART_AT,
            &MODEL_PART_BYTES,
            model_part(
                after(MODEL_PART_AT, &MODEL_PART_BYTES),
                base + MODEL_PART_SKIP,
            ),
        ),
    ]
}

/// What natives reach: a driver's animation, the handbrake, the steer bias, a blip; a frame's
/// buffer flip; a person's model flags.
fn later_natives(base: usize) -> Vec<Site> {
    use vehicle::*;
    use world::*;
    let after = |at: usize, bytes: &[u8]| base + at + bytes.len();
    vec![
        Site::new(
            "driver's animation",
            base + SUBJECT_AT,
            &SUBJECT_BYTES,
            subject(
                after(SUBJECT_AT, &SUBJECT_BYTES),
                base + SUBJECT_NONE,
                base + SUBJECT_OTHER,
            ),
        ),
        Site::new(
            "handbrake",
            base + HANDBRAKE_AT,
            &HANDBRAKE_BYTES,
            handbrake(
                after(HANDBRAKE_AT, &HANDBRAKE_BYTES),
                base + HANDBRAKE_FIRST,
            ),
        ),
        Site::new(
            "vehicle controls",
            base + CONTROL_AT,
            &CONTROL_BYTES,
            nothing(&CONTROL_BYTES, after(CONTROL_AT, &CONTROL_BYTES)),
        ),
        Site::new(
            "blip lookup",
            base + BLIP_AT,
            &BLIP_BYTES,
            nothing(&BLIP_BYTES, after(BLIP_AT, &BLIP_BYTES)),
        ),
        Site::new(
            "frame flip",
            base + FLIP_AT,
            &FLIP_BYTES,
            flip(
                base + FLIP_CALL_AT,
                base + FLIP_CALL_AT + FLIP_CALL.len(),
                base + STOP_AT,
            ),
        )
        .needs(base, STOP_AT, &STOP_BYTES)
        .needs(base, FLIP_CALL_AT, &FLIP_CALL),
        Site::new(
            "missing model info",
            base + MODEL_FLAGS_AT,
            &MODEL_FLAGS_BYTES,
            model_flags(
                after(MODEL_FLAGS_AT, &MODEL_FLAGS_BYTES),
                base + MODEL_FLAGS_NONE,
                base + MODEL_INFO,
            ),
        )
        .needs(base, MODEL_FLAGS_NONE, &MODEL_FLAGS_NONE_BYTES),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An address the title could be at.
    const BASE: usize = 0x1_4000_0000;

    fn all() -> Vec<Site> {
        let helpers = Helpers {
            sleep: 0x7FF0_0000_1000,
            locks: 0x7FF0_0000_2000,
        };
        first(BASE)
            .into_iter()
            .chain(later(BASE, &helpers))
            .collect()
    }

    #[test]
    fn every_guard_has_room_for_its_jump_and_a_name_of_its_own() {
        let sites = all();
        // 52 of FasterMP's 53 (the seat walk is ROME VI's repair's), and ROME VI's "person entering".
        assert_eq!(sites.len(), 53);
        let mut names: Vec<&str> = sites.iter().map(|site| site.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), sites.len());
        for site in &sites {
            assert!(site.len >= JUMP_LEN, "{}", site.name);
            assert!(site.expect.len() <= site.len, "{}", site.name);
            assert!(!site.stub.is_empty(), "{}", site.name);
        }
    }

    #[test]
    fn no_two_guards_overlap_and_none_touches_the_seat_repair() {
        let mut ranges: Vec<(usize, usize, &str)> = all()
            .iter()
            .map(|site| (site.at - BASE, site.at - BASE + site.len, site.name))
            .collect();
        ranges.sort_unstable();
        for pair in ranges.windows(2) {
            assert!(pair[0].1 <= pair[1].0, "{} and {}", pair[0].2, pair[1].2);
        }
        let repair = crate::image::repair::CLOSEST_VEHICLE_SEATS as usize;
        assert!(
            ranges
                .iter()
                .all(|(start, end, _)| !(*start..*end).contains(&repair))
        );
    }

    #[test]
    fn without_memory_for_its_locks_the_contact_guard_is_left_out() {
        let helpers = Helpers { sleep: 1, locks: 0 };
        let names: Vec<&str> = later(BASE, &helpers).iter().map(|site| site.name).collect();
        assert!(!names.contains(&"contacts given back"));
        assert!(!names.contains(&"owner map"));
        assert!(!names.contains(&"owner map reader"));
        assert_eq!(names.len(), 30);
    }
}
