// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 5d596d1: the reach box's
// and the bounds watcher's tests of `mods/sixm/src/stock_world.rs`. Changed by the ROME VI
// contributors, 2026: the wishes are declared boxes; the addresses' displacements are checked
// against each other; the setter's guard is run on a page of our own.

//! The far world's steps against a stand-in game, and the setter's guard run.

use super::live::{STOLEN, SWITCH_AT, guard_code};
use super::*;

/// The game's own box: about the stock map's land.
const OWN: Box3 = [[-4_000.0, -4_500.0, -200.0], [4_500.0, 8_000.0, 1_500.0]];
/// A map far out at sea.
const ISLAND: Box3 = [[27_000.0, -29_000.0, -50.0], [29_500.0, -26_000.0, 800.0]];
/// A map within the game's own world.
const TOWN: Box3 = [[100.0, 100.0, 0.0], [500.0, 500.0, 100.0]];

/// A stand-in for the game: its box, its watcher's state and what was done to it.
#[derive(Default)]
struct Fake {
    reach: Option<Box3>,
    out: Option<u32>,
    told_in: usize,
    keep_in: Vec<bool>,
    set: usize,
}

impl Game for Fake {
    fn reach(&mut self) -> Option<Box3> {
        self.reach
    }
    fn set_reach(&mut self, reach: Box3) {
        self.reach = Some(reach);
        self.set += 1;
    }
    fn out(&mut self) -> Option<u32> {
        self.out
    }
    fn back_in(&mut self) {
        self.told_in += 1;
        self.out = Some(0);
    }
    fn keep_in(&mut self, on: bool) {
        self.keep_in.push(on);
    }
    fn log(&mut self, _text: &str) {}
}

#[test]
fn boxes_are_grown_by_the_margin_and_kept_inside_the_game_s_limits() {
    let room = with_room(&ISLAND);
    assert_eq!(room[0][0], ISLAND[0][0] - MARGIN);
    assert_eq!(room[1][1], ISLAND[1][1] + MARGIN);
    assert_eq!(
        [room[0][2], room[1][2]],
        [WORLD[0][2], WORLD[1][2]],
        "its whole height"
    );
    let edge = [[31_000.0, -32_500.0, 0.0], [32_500.0, -31_000.0, 10.0]];
    let room = with_room(&edge);
    assert_eq!(room[1][0], WORLD[1][0]);
    assert_eq!(room[0][1], WORLD[0][1]);
    let both = union(&OWN, &with_room(&ISLAND));
    assert_eq!(both[0], [OWN[0][0], ISLAND[0][1] - MARGIN, WORLD[0][2]]);
    assert_eq!(both[1], [ISLAND[1][0] + MARGIN, OWN[1][1], WORLD[1][2]]);
}

#[test]
fn only_a_map_that_reaches_outside_the_game_s_world_is_wanted() {
    assert_eq!(wanted(&[], Some(OWN)), Want::default());
    assert_eq!(wanted(&[TOWN], Some(OWN)), Want::default());
    assert_eq!(
        wanted(&[ISLAND], None),
        Want::default(),
        "no own box: nothing"
    );
    let far = wanted(&[TOWN, ISLAND], Some(OWN));
    assert_eq!(far.reach, Some(with_room(&ISLAND)));
    assert!(far.keep_in);
    let upside_down = [[5.0, 5.0, 0.0], [0.0, 0.0, 0.0]];
    assert_eq!(wanted(&[upside_down], Some(OWN)), Want::default());
}

#[test]
fn the_box_is_widened_and_put_back_only_while_it_is_still_ours() {
    let mut game = Fake {
        reach: Some(OWN),
        ..Fake::default()
    };
    let mut held = Held::new();
    let want = wanted(&[ISLAND], game.reach);
    apply(&mut game, &mut held, want);
    let ours = union(&OWN, &with_room(&ISLAND));
    assert_eq!(game.reach, Some(ours));
    apply(&mut game, &mut held, want);
    assert_eq!(game.set, 1, "set once");
    apply(&mut game, &mut held, Want::default());
    assert_eq!(game.reach, Some(OWN), "nothing wanted: the game's own");
    assert!(!held.any());
    // The game made its box anew meanwhile: that one is its own, and stays.
    apply(&mut game, &mut held, want);
    let anew = [[-1.0; 3], [1.0; 3]];
    game.reach = Some(anew);
    apply(&mut game, &mut held, Want::default());
    assert_eq!(game.reach, Some(anew));
}

#[test]
fn an_empty_box_of_the_game_is_left_alone() {
    let empty = [[1.0; 3], [-1.0; 3]];
    let mut game = Fake {
        reach: Some(empty),
        ..Fake::default()
    };
    let mut held = Held::new();
    apply(&mut game, &mut held, wanted(&[ISLAND], Some(OWN)));
    assert_eq!(game.reach, Some(empty));
    assert_eq!(game.set, 0);
    assert_eq!(held.reach, None);
}

#[test]
fn keeping_in_tells_the_game_once_when_the_player_is_out_and_lets_go_after() {
    let mut game = Fake {
        reach: Some(OWN),
        out: Some(2),
        ..Fake::default()
    };
    let mut held = Held::new();
    let want = wanted(&[ISLAND], Some(OWN));
    apply(&mut game, &mut held, want);
    assert_eq!(game.keep_in, [true]);
    assert_eq!(game.told_in, 1);
    apply(&mut game, &mut held, want);
    assert_eq!(game.told_in, 1, "in now: told once");
    game.out = Some(1);
    apply(&mut game, &mut held, want);
    assert_eq!(game.told_in, 2, "out again without a guard: told again");
    apply(&mut game, &mut held, Want::default());
    assert_eq!(game.keep_in, [true, false]);
    assert!(!held.any());
    game.out = Some(2);
    apply(&mut game, &mut held, Want::default());
    assert_eq!(game.told_in, 2, "not kept in: the game's own bounds");
}

/// The 32-bit displacement at `at` of `code`, read from the instruction's end at `end`.
fn target(base: usize, code: &[u8], at: usize, end: usize) -> usize {
    let displacement = i32::from_le_bytes(code[at..at + 4].try_into().unwrap());
    (base + end).wrapping_add_signed(displacement as isize)
}

#[test]
fn the_checked_code_names_the_addresses_used() {
    assert_eq!(
        target(
            SET_WATCH,
            &SETTER_HEAD,
            SETTER_WATCH_DISPLACEMENT,
            SETTER_WATCH_END
        ),
        WATCH
    );
    let read = |at: usize| CODE.iter().find(|(place, _)| *place == at).unwrap().1;
    let high = read(READ_HIGH_AT);
    let low = read(READ_LOW_AT);
    assert_eq!(
        target(READ_HIGH_AT, high, READ_DISPLACEMENT, READ_LEN),
        HIGH
    );
    assert_eq!(target(READ_LOW_AT, low, READ_DISPLACEMENT, READ_LEN), LOW);
}

#[test]
fn the_guard_runs_the_stolen_instructions_and_names_its_switch() {
    let stub = guard_code(0x1122_3344_5566_7788, 0x0A0B_0C0D, 0x4000);
    let named = u64::from_le_bytes(stub[SWITCH_AT..SWITCH_AT + 8].try_into().unwrap());
    assert_eq!(named, 0x1122_3344_5566_7788);
    // Its two branches land on the setter's own first instructions.
    let own = stub
        .windows(6)
        .position(|bytes| bytes == &SETTER_HEAD[..6])
        .unwrap();
    assert_eq!(4 + usize::from(stub[3]), own, "jz own");
    let je_end = own - 1;
    assert_eq!(je_end + usize::from(stub[je_end - 1]), own, "je own");
    assert!(
        SETTER_HEAD[STOLEN..].starts_with(&[0x74]),
        "the setter goes on at its jz"
    );
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod run {
    use super::super::super::kernel::{self, EXECUTE_READWRITE};
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    const PAGE: usize = 4096;
    /// Where on the page the stand-in for the setter's rest goes.
    const BACK_AT: usize = 0x800;

    /// How often the stand-in for the setter's rest ran.
    static PASSED: AtomicU32 = AtomicU32::new(0);
    /// The watcher's pointer as the game keeps it: any object.
    static WATCHER: u64 = 0x1234;

    /// The setter's rest: counts, undoes the stolen frame and returns.
    fn rest(counter: usize) -> Vec<u8> {
        let mut code = vec![0x48, 0xB8]; // mov rax, counter
        code.extend((counter as u64).to_le_bytes());
        code.extend([0xF0, 0xFF, 0x00]); // lock inc dword ptr [rax]
        code.extend([0x48, 0x83, 0xC4, 0x28]); // add rsp, 28h
        code.extend([0x5F, 0x5E, 0xC3]); // pop rdi; pop rsi; ret
        code
    }

    #[test]
    fn the_guard_drops_states_out_while_on_and_passes_the_rest() {
        let switch = AtomicU32::new(0);
        // SAFETY: a page of our own, with the guard and a stand-in for where it goes on.
        unsafe {
            let page = kernel::allocate(PAGE, EXECUTE_READWRITE);
            assert!(!page.is_null());
            let back = page as usize + BACK_AT;
            let stub = guard_code(
                switch.as_ptr() as usize,
                std::ptr::addr_of!(WATCHER) as usize,
                back,
            );
            let rest = rest(PASSED.as_ptr() as usize);
            std::ptr::copy_nonoverlapping(stub.as_ptr(), page, stub.len());
            std::ptr::copy_nonoverlapping(rest.as_ptr(), back as *mut u8, rest.len());
            kernel::flush(page, PAGE);
            let set: extern "win64" fn(u32) = std::mem::transmute(page);
            let passed = || PASSED.load(Ordering::SeqCst);
            set(2);
            set(0);
            assert_eq!(passed(), 2, "off: every state passes");
            switch.store(1, Ordering::SeqCst);
            set(1);
            set(2);
            assert_eq!(passed(), 2, "on: out is dropped");
            set(0);
            assert_eq!(passed(), 3, "on: back in passes");
            kernel::free(page);
        }
    }
}
