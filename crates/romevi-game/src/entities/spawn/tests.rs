// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

#[test]
fn the_game_s_lookup_finds_the_framework_s_program_in_its_frame_and_none_in_an_empty_stack() {
    // An idle context as the dump shows one: the top is the stack's base less one frame,
    // and the frames below hold nothing live.
    let memory: std::collections::BTreeMap<u64, u64> =
        (0..64u64).map(|cell| (0x1000 + cell * 8, 0)).collect();
    let read = |address: u64| memory.get(&address).copied();
    assert_eq!(walk(0x1000 + 4 * 0x38, 16, read), None);
    // With the framework's frame on top, its program, whatever lies below.
    let frame = ScriptFrame::new(0x1714_6800_0000, [0x1309_C6E20, 0x1309_C2E20]);
    let at = 0x8000u64;
    let read = |address: u64| {
        let cell = address.checked_sub(at)? / 8;
        frame.0.get(usize::try_from(cell).ok()?).copied()
    };
    assert_eq!(walk(at, 16, read), Some(0x1714_6800_0000));
    // A stack address of 0 would make the frame look dead: it is made 1.
    let frame = ScriptFrame::new(7, [0, 0]);
    assert!(frame.0[3] != 0 && frame.0[1] == 7 && frame.0[5] == u64::MAX);
    assert_eq!(
        std::mem::size_of::<ScriptFrame>(),
        0x38 + 8,
        "seven cells, 16-aligned"
    );
    // The pin helper's table of handle mode 2.
    assert_eq!(HANDLES, 0xABC_3C30);
}

#[test]
fn cells_are_laid_out_as_the_game_s_own_calls() {
    let ped = ped_cells(0x6B13_B6B4_3F95_9856, [1.0, 2.0, 3.0], 90.0, 77);
    assert_eq!(ped[0], 0x6B13_B6B4_3F95_9856);
    assert_eq!(
        ped[1],
        u64::from(1f32.to_bits()) | u64::from(2f32.to_bits()) << 32
    );
    assert_eq!(ped[3], u64::from(90f32.to_bits()));
    assert_eq!(ped[9], 0xFF0F_0403);
    assert_eq!(ped[13], 77);
    // The table agrees on fourteen cells.
    let table = romevi_session_cells("VI_CREATE_PED_ASYNC");
    assert_eq!(table, (CREATE_PED.0, CREATE_PED.1, 14));
    let vehicle = vehicle_cells(5, [1.0, 2.0, 3.0], 0.0, 9);
    assert_eq!((vehicle[0], vehicle[7], vehicle[13]), (5, 0x10100, 9));
    assert_eq!(
        romevi_session_cells("VI_CREATE_VEHICLE_ASYNC").0,
        CREATE_VEHICLE.0
    );
}

#[test]
fn a_task_type_is_found_among_the_records() {
    let mut records = vec![0u8; 136 * 3];
    records[136 * 2 + 0x10..136 * 2 + 0x18].copy_from_slice(&PED_TASK.to_le_bytes());
    assert_eq!(find_type(&records, PED_TASK), Some(2));
    assert_eq!(find_type(&records, VEHICLE_TASK), None);
}

/// The game's name hash, as `romevi_natives::joaat` has it.
fn joaat(text: &str) -> u32 {
    let mut hash = 0u32;
    for byte in text.bytes() {
        hash = hash.wrapping_add(u32::from(byte.to_ascii_lowercase()));
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash.wrapping_add(hash << 15)
}

#[test]
fn an_object_is_asked_for_as_the_game_s_own_calls_do() {
    let cells = object_cells(0x69A9_0EE1_8852_48A2, [1.0, 2.0, 3.0], 1443);
    assert_eq!(
        cells,
        [
            0x69A9_0EE1_8852_48A2,
            u64::from(1f32.to_bits()) | u64::from(2f32.to_bits()) << 32,
            u64::from(3f32.to_bits()),
            0,
            1,
            0,
            0,
            0,
            0,
            0,
            1443
        ]
    );
    assert_eq!(
        romevi_session_cells("VI_CREATE_OBJECT_ASYNC"),
        (CREATE_OBJECT.0, CREATE_OBJECT.1, 11)
    );
}

#[test]
fn a_give_is_the_ped_a_48_byte_request_and_two_tokens() {
    assert_eq!(GIVE_REASON, joaat("Default"));
    let pistol = joaat("WEAPONSPEC_PISTOL_SERVICE_DEFAULT");
    assert_eq!(pistol, 0x6370_1876);
    let request = give_request(pistol);
    assert_eq!(
        request,
        [0, 0, 0, 0, pistol, 0, 2, u32::MAX, 0, GIVE_REASON, 0, 0]
    );
    let ped = 0x1111_2222_3333_4444_5555_6666_7777_8888u128;
    let cells = give_cells(ped, pistol, 2244);
    assert_eq!(cells[0], 0x5555_6666_7777_8888);
    assert_eq!(cells[1], 0x1111_2222_3333_4444);
    assert_eq!(cells[2..4], [0, 0]);
    // +0x10 key, +0x14 preset; +0x18 mode, +0x1C amount; +0x20, +0x24 reason.
    assert_eq!(cells[4], u64::from(pistol));
    assert_eq!(cells[5], 2 | 0xFFFF_FFFF << 32);
    assert_eq!(cells[6], u64::from(GIVE_REASON) << 32);
    assert_eq!(cells[7], 0);
    assert_eq!((cells[8], cells[9]), (0, 2244));
    assert_eq!(
        romevi_session_cells("VI_GIVE_ITEM_TO_PED_ASYNC"),
        (GIVE_ITEM.0, GIVE_ITEM.1, 10)
    );
}

#[test]
fn the_animation_block_is_laid_out_as_the_native_reads_it() {
    assert_eq!(std::mem::size_of::<ScriptedAnim>(), 0x90);
    assert_eq!(std::mem::align_of::<ScriptedAnim>(), 16);
    let flags = AnimFlags {
        anim: anim_flags::LOOPING,
        ai: 0,
        ik: 1 << 15,
        physics: physics_flags::OVERRIDE_PHYSICS,
    };
    let block = ScriptedAnim::new(joaat("dict"), joaat("clip"), flags);
    let dword = |at: usize| u32::from_le_bytes(block.0[at..at + 4].try_into().unwrap());
    let qword = |at: usize| u64::from_le_bytes(block.0[at..at + 8].try_into().unwrap());
    let float = |at: usize| f32::from_bits(dword(at));
    // The handler hands the task constructor `block + 8`; these are its reads.
    let read = |field: usize| field - 8;
    assert_eq!(read(anim_field::DICTIONARY), 0x00);
    assert_eq!(read(anim_field::CLIP), 0x04);
    assert_eq!(read(anim_field::SPEED), 0x0C);
    assert_eq!(read(anim_field::DURATION), 0x20);
    assert_eq!(read(anim_field::BLEND_IN), 0x18);
    assert_eq!(read(anim_field::PHYSICS_FLAGS), 0x2C);
    assert_eq!(read(anim_field::ANIM_FLAGS), 0x30);
    assert_eq!(read(anim_field::AI_FLAGS), 0x38);
    assert_eq!(read(anim_field::IK_FLAGS), 0x40);
    assert_eq!(read(anim_field::BLEND_THIRD), 0x48);
    assert_eq!(read(anim_field::POSITION), 0x50);
    assert_eq!(read(anim_field::ROTATION), 0x60);
    assert_eq!(read(anim_field::SECOND_CLIP), 0x70);
    assert_eq!(read(anim_field::LAST), 0x80);
    // The worker reads the secondary and physics bits at +0x40 and +0x34 of the block.
    assert_eq!(anim_field::AI_FLAGS, 0x40);
    assert_eq!(anim_field::PHYSICS_FLAGS, 0x34);
    assert_eq!(qword(0), 0);
    assert_eq!(dword(anim_field::DICTIONARY), joaat("dict"));
    assert_eq!(dword(anim_field::CLIP), joaat("clip"));
    assert_eq!(float(anim_field::PHASE), 0.0);
    for blend in [
        anim_field::BLEND_IN,
        anim_field::BLEND_OUT,
        anim_field::BLEND_THIRD,
    ] {
        assert_eq!(float(blend), 8.0);
    }
    assert_eq!(dword(anim_field::PHYSICS_FLAGS), 1);
    assert_eq!(qword(anim_field::ANIM_FLAGS), 1);
    assert_eq!(qword(anim_field::AI_FLAGS), 0);
    assert_eq!(qword(anim_field::IK_FLAGS), 1 << 15);
    assert!(block.0[anim_field::POSITION..].iter().all(|b| *b == 0));
    assert_eq!(block.task_id(), SCRIPTED_ANIM_TASK);
    let secondary = ScriptedAnim::new(
        1,
        2,
        AnimFlags {
            ai: ai_flags::SECONDARY,
            ..AnimFlags::default()
        },
    );
    assert!(secondary.secondary());
    assert_eq!(secondary.task_id(), SECONDARY_ANIM_TASK);
    // The table takes the entity and one pointer.
    assert_eq!(romevi_session_cells("PLAY_ENTITY_SCRIPTED_ANIM").2, 3);
}

#[test]
fn the_animation_block_holds_the_speed_length_and_flags_where_the_game_reads_them() {
    // As seen in the game: the speed at +0x14, 1.0 at +0x18 and +0x1C, the length in ms at
    // +0x28 (0xFFFFFFFF for none), the flags at +0x38.
    assert_eq!(
        (
            anim_field::SPEED,
            anim_field::UNKNOWN_ONE,
            anim_field::UNKNOWN_TWO
        ),
        (0x14, 0x18, 0x1C)
    );
    assert_eq!((anim_field::DURATION, anim_field::ANIM_FLAGS), (0x28, 0x38));
    let flags = AnimFlags::anim(anim_flags::HOLD_LAST_FRAME);
    let block = ScriptedAnim::new(1, 2, flags);
    let dword = |block: &ScriptedAnim, at: usize| {
        u32::from_le_bytes(block.0[at..at + 4].try_into().unwrap())
    };
    let float = |block: &ScriptedAnim, at: usize| f32::from_bits(dword(block, at));
    for field in [
        anim_field::SPEED,
        anim_field::UNKNOWN_ONE,
        anim_field::UNKNOWN_TWO,
    ] {
        assert_eq!(float(&block, field), 1.0);
    }
    assert_eq!(dword(&block, anim_field::DURATION), 0xFFFF_FFFF);
    assert_eq!(dword(&block, anim_field::ANIM_FLAGS), 2);
    // A rate goes to the speed, and nowhere else; a length to the duration.
    let timed = block.at(0.25, 0.5).lasting(Some(1500));
    assert_eq!(float(&timed, anim_field::SPEED), 0.5);
    assert_eq!(float(&timed, anim_field::UNKNOWN_ONE), 1.0);
    assert_eq!(float(&timed, anim_field::UNKNOWN_TWO), 1.0);
    assert_eq!(float(&timed, anim_field::PHASE), 0.25);
    assert_eq!(dword(&timed, anim_field::DURATION), 1500);
    let endless = timed.lasting(None);
    assert_eq!(
        dword(&endless, anim_field::DURATION),
        ScriptedAnim::NO_DURATION
    );
}

#[test]
fn a_bone_filter_goes_at_0x1c_and_no_filter_leaves_the_block_as_it_was() {
    assert_eq!(anim_field::FILTER, 0x1C);
    let block = ScriptedAnim::new(1, 2, AnimFlags::anim(anim_flags::LOOPING)).blending(0.25, 0.5);
    // No filter: the block is byte for byte what it was, 1.0 at +0x1C.
    assert_eq!(block.filtered(0), block);
    let filter = joaat("a_filter");
    let filtered = block.filtered(filter);
    let dword = |at: usize| u32::from_le_bytes(filtered.0[at..at + 4].try_into().unwrap());
    assert_eq!(dword(anim_field::FILTER), filter);
    // Nothing else changes.
    let mut expected = block;
    expected.0[anim_field::FILTER..anim_field::FILTER + 4].copy_from_slice(&filter.to_le_bytes());
    assert_eq!(filtered, expected);
    assert_eq!(dword(anim_field::UNKNOWN_ONE), ScriptedAnim::ONE.to_bits());
}

#[test]
fn a_resource_s_flags_are_the_game_s_own_animation_flags() {
    // Nothing translates them: what a resource gives is the game's eAnimFlags as it is.
    assert_eq!(AnimFlags::anim(0), AnimFlags::default());
    let flags = anim_flags::LOOPING | anim_flags::TAG_SYNC_IN;
    assert_eq!(
        AnimFlags::anim(flags),
        AnimFlags {
            anim: flags,
            ..AnimFlags::default()
        }
    );
    // The second set, the task's AI flags, as it is too: bit 0 plays it as the secondary task.
    let block = ScriptedAnim::new(1, 2, AnimFlags::anim_ai(flags, ai_flags::SECONDARY));
    assert_eq!(
        u64::from_le_bytes(
            block.0[anim_field::ANIM_FLAGS..anim_field::ANIM_FLAGS + 8]
                .try_into()
                .unwrap()
        ),
        flags
    );
    assert!(block.secondary());
    assert_eq!(block.task_id(), SECONDARY_ANIM_TASK);
    assert_eq!(AnimFlags::anim_ai(flags, 0), AnimFlags::anim(flags));
}

/// The hash, handler and cells the natives table has for `name`.
fn romevi_session_cells(name: &str) -> (u64, u64, usize) {
    let table = include_str!("../../../../romevi-natives/data/natives.tsv");
    let line = table
        .lines()
        .find(|line| line.split('\t').nth(3) == Some(name))
        .expect("in the table");
    let fields: Vec<&str> = line.split('\t').collect();
    let cells = fields[6]
        .split(',')
        .map(|parameter| match parameter.rsplit(':').next() {
            Some("Vector3" | "Entity" | "Ped" | "Vehicle" | "Object") => 2,
            _ => 1,
        })
        .sum();
    (
        u64::from_str_radix(fields[0], 16).unwrap(),
        u64::from_str_radix(fields[1], 16).unwrap(),
        cells,
    )
}

#[test]
fn a_script_s_ik_flags_and_blends_go_where_the_task_reads_them() {
    // The IK set, as it is, at +0x48; the upper-body bits are the game's bit numbers.
    assert_eq!(
        (ik_flags::UPPERBODY, ik_flags::UPPERBODY_TAGS),
        (0x8000, 0x1_0000)
    );
    let flags = AnimFlags::scripted(
        anim_flags::LOOPING,
        ai_flags::SECONDARY,
        ik_flags::UPPERBODY,
    );
    assert_eq!(
        flags,
        AnimFlags {
            ik: ik_flags::UPPERBODY,
            ..AnimFlags::anim_ai(anim_flags::LOOPING, ai_flags::SECONDARY)
        }
    );
    let block = ScriptedAnim::new(1, 2, flags).blending(0.25, 0.5);
    let dword = |at: usize| u32::from_le_bytes(block.0[at..at + 4].try_into().unwrap());
    let float = |at: usize| f32::from_bits(dword(at));
    assert_eq!(
        u64::from_le_bytes(
            block.0[anim_field::IK_FLAGS..anim_field::IK_FLAGS + 8]
                .try_into()
                .unwrap()
        ),
        ik_flags::UPPERBODY
    );
    // Blend in and out as given, the third as the game's scripts give it.
    assert_eq!(float(anim_field::BLEND_IN), 0.25);
    assert_eq!(float(anim_field::BLEND_OUT), 0.5);
    assert_eq!(float(anim_field::BLEND_THIRD), -1.0);
    // No time is shorter than none.
    let instant = ScriptedAnim::new(1, 2, flags).blending(-1.0, 0.0);
    let read = |at: usize| f32::from_le_bytes(instant.0[at..at + 4].try_into().unwrap());
    assert_eq!(
        (read(anim_field::BLEND_IN), read(anim_field::BLEND_OUT)),
        (0.0, 0.0)
    );
}
