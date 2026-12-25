// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 5d596d1:
// `mods/sixm/src/stock_world.rs` (the reach box and the bounds watcher only: `LOW`, `HIGH`,
// `WATCH`, `STATE`, `SET_WATCH`, their entries of `CODE`, `WORLD`, `MARGIN`, `Game`, `Held`,
// `valid`, `inside`, `union`, `with_room`, `apply`'s reach and bounds steps). Changed by the ROME
// VI contributors, 2026: what is wanted comes from the boxes the server declares for resources'
// maps (`Map.SetBounds`), not from a world file; the box is widened and the watcher held only for
// a map that reaches outside the game's own world; the game is read through the game image ROME
// VI attached; the map and collision streamers' type words, the sea and the `stock` command are
// not taken. The setter's guard and the live game are in `far_world_live.rs`.

//! The game's own rules that end at the edge of its world, held off for a map outside it.
//!
//! While the server declares a map box (`Order::MapBounds`) that reaches outside the game's own
//! world, seen from above:
//!
//! 1. **Thrown and fired things live there.** The game takes away a thrown or fired thing whose
//!    next place is outside the box at title+0x9E71460 (low corner, [`LOW`]) and title+0x9E71470
//!    (high, [`HIGH`]): the union of the stock map's parts. That box is widened to take in each
//!    declared box with [`MARGIN`] around it, its whole height, inside the game's own limits
//!    ([`WORLD`]); it is put back when no such box is declared.
//! 2. **The out-of-bounds death is held off.** One object of the game's (its pointer at
//!    title+0x78B0B50, [`WATCH`]) holds at +40h ([`STATE`]) whether the player is in its bounds
//!    (0) or further out (1, 2); 60 s after state 2 began it kills, then every 5 s, and from
//!    state 1 on it changes the car the player sits in. Its setter (title+0x5BB0550,
//!    [`SET_WATCH`]) is guarded: while the guard is on, 1 and 2 are dropped, so the state never
//!    leaves 0; called with 0 it is the game's own way back, which is used once when the guard
//!    goes on while the state is not 0.
//!
//! The addresses and bytes are FasterMP's findings for this build ([`CODE`]). All of them must
//! be this build's, or nothing here touches the game and the log says so once. Nothing is done
//! for a server that declares no box outside the game's world. Whether the game's map triggers
//! that set states 1 and 2 run at all under the framework is not known: if the state never
//! leaves 0, the guard changes nothing.

use std::sync::{Mutex, PoisonError};

use crate::image::Image;

#[path = "far_world_live.rs"]
mod live;

/// A box: its low corner and its high corner, in metres (east, north, up).
pub type Box3 = [[f32; 3]; 2];

/// The low corner of the box thrown and fired things live in (title+0x9E71460), three floats.
pub const LOW: usize = 0x9E7_1460;
/// Its high corner (title+0x9E71470).
pub const HIGH: usize = 0x9E7_1470;
/// The pointer to the object that watches the game's bounds (title+0x78B0B50).
pub const WATCH: usize = 0x78B_0B50;
/// Where that object keeps its state: 0 in bounds, 1 and 2 further out (a u32).
pub const STATE: usize = 0x40;
/// The watcher's setter, `set(state in ecx)` (title+0x5BB0550).
pub const SET_WATCH: usize = 0x5BB_0550;

/// The setter's first bytes: `push rsi; push rdi; sub rsp, 28h; mov rsi, [WATCH]; test rsi,
/// rsi; jz ...; add rsi, 8; mov edi, ecx`.
pub const SETTER_HEAD: [u8; 24] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x35, 0xF3, 0x05, 0xD0, 0x01, 0x48, 0x85, 0xF6,
    0x74, 0x2E, 0x48, 0x83, 0xC6, 0x08, 0x89, 0xCF,
];
/// Where the setter's `mov rsi, [rip+...]` names [`WATCH`]: its 32-bit displacement, and the end
/// of the instruction it counts from.
pub const SETTER_WATCH_DISPLACEMENT: usize = 9;
pub const SETTER_WATCH_END: usize = 13;
/// The low corner's read in the thrown things' check (title+0x2982345): `vmovaps xmm2, [LOW]`.
pub const READ_LOW_AT: usize = 0x298_2345;
/// The high corner's read just before it (title+0x298233D): `vmovaps xmm1, [HIGH]`.
pub const READ_HIGH_AT: usize = 0x298_233D;
/// Where a `vmovaps xmm, [rip+...]` keeps its displacement, and its length.
pub const READ_DISPLACEMENT: usize = 4;
pub const READ_LEN: usize = 8;

/// The code each address was read from. All must be there, or nothing here is touched.
pub const CODE: [(usize, &[u8]); 7] = [
    (SET_WATCH, &SETTER_HEAD),
    // The setter's store: mov edx, [rcx+40h]; mov [rcx+40h], edi.
    (0x5BB_0577, &[0x8B, 0x51, 0x40, 0x89, 0x79, 0x40]),
    // Its step for 0: mov byte ptr [rdi+28h], 0.
    (0x5BB_05C5, &[0xC6, 0x47, 0x28, 0x00]),
    // The watcher's update: mov ecx, [clock]; sub ecx, [rdi+44h]; cmp ecx, 60000; jl; mov byte
    // ptr [rdi+28h], 1.
    (
        0x285_3AA9,
        &[
            0x8B, 0x0D, 0xB9, 0xFC, 0x0E, 0x08, 0x2B, 0x4F, 0x44, 0x81, 0xF9, 0x60, 0xEA, 0x00,
            0x00, 0x7C, 0x04, 0xC6, 0x47, 0x28, 0x01,
        ],
    ),
    // cmp dword ptr [rdi+40h], 2.
    (0x285_3A69, &[0x83, 0x7F, 0x40, 0x02]),
    (
        READ_HIGH_AT,
        &[0xC5, 0xF8, 0x28, 0x0D, 0x2B, 0xF1, 0x4E, 0x07],
    ),
    (
        READ_LOW_AT,
        &[0xC5, 0xF8, 0x28, 0x15, 0x13, 0xF1, 0x4E, 0x07],
    ),
];

/// The game's own limits for places, which the box never needs to pass: 32,768 m each way
/// across, -1,700 to 2,700 m up (FasterMP's reading of the game's place checks).
pub const WORLD: Box3 = [
    [-32_768.0, -32_768.0, -1_700.0],
    [32_768.0, 32_768.0, 2_700.0],
];
/// Room around a declared map in which thrown and fired things live on, in metres.
pub const MARGIN: f32 = 1_000.0;

/// What the game's values should be now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Want {
    /// The box thrown things must also live in; none: the game's own.
    pub reach: Option<Box3>,
    /// Whether the player is kept in the game's bounds.
    pub keep_in: bool,
}

/// The game's values, so the steps are tested without it.
pub(crate) trait Game {
    /// The box thrown things live in; none when it can't be read.
    fn reach(&mut self) -> Option<Box3>;
    fn set_reach(&mut self, reach: Box3);
    /// How far out of its bounds the game has the player (0: in them); none before the game
    /// made its watcher.
    fn out(&mut self) -> Option<u32>;
    /// Tells the game the player is in its bounds (its setter, with 0).
    fn back_in(&mut self);
    /// Whether the game may count the player out: off, it always may.
    fn keep_in(&mut self, on: bool);
    fn log(&mut self, text: &str);
}

/// What was changed, with what goes back.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Held {
    /// The game's box, and the one put there.
    pub(crate) reach: Option<(Box3, Box3)>,
    /// The game may not count the player out now.
    pub(crate) kept_in: bool,
    /// Whether the first time out of bounds was said. Nothing goes back for it: a state put back
    /// would kill a player who is in the city again by then.
    pub(crate) said_out: bool,
}

impl Held {
    pub(crate) const fn new() -> Self {
        Self {
            reach: None,
            kept_in: false,
            said_out: false,
        }
    }

    pub(crate) fn any(&self) -> bool {
        self.reach.is_some() || self.kept_in || self.said_out
    }
}

/// Whether `bounds` is a box: finite corners, low at or under high on every axis.
pub(crate) fn valid(bounds: &Box3) -> bool {
    (0..3).all(|axis| {
        bounds[0][axis].is_finite()
            && bounds[1][axis].is_finite()
            && bounds[0][axis] <= bounds[1][axis]
    })
}

/// Whether `inner` lies within `outer`, seen from above.
pub(crate) fn inside(inner: &Box3, outer: &Box3) -> bool {
    (0..2).all(|axis| outer[0][axis] <= inner[0][axis] && inner[1][axis] <= outer[1][axis])
}

pub(crate) fn union(first: &Box3, second: &Box3) -> Box3 {
    [
        std::array::from_fn(|axis| first[0][axis].min(second[0][axis])),
        std::array::from_fn(|axis| first[1][axis].max(second[1][axis])),
    ]
}

/// `map` with [`MARGIN`] around it, inside the game's limits: its whole height, for what is
/// thrown up.
pub(crate) fn with_room(map: &Box3) -> Box3 {
    let mut room = WORLD;
    for axis in 0..2 {
        room[0][axis] = (map[0][axis] - MARGIN).clamp(WORLD[0][axis], WORLD[1][axis]);
        room[1][axis] = (map[1][axis] + MARGIN).clamp(WORLD[0][axis], WORLD[1][axis]);
    }
    room
}

/// What the declared boxes come to. `own`: the game's own box (none when it can't be read: then
/// nothing is wanted). Only boxes that reach outside it, seen from above, count.
pub(crate) fn wanted(declared: &[Box3], own: Option<Box3>) -> Want {
    let Some(own) = own.filter(valid) else {
        return Want::default();
    };
    let reach = declared
        .iter()
        .filter(|map| valid(map) && !inside(map, &own))
        .map(with_room)
        .reduce(|first, second| union(&first, &second));
    Want {
        reach,
        keep_in: reach.is_some(),
    }
}

/// The reach box brought to what is wanted, or back.
fn apply_reach(game: &mut impl Game, held: &mut Held, want: Option<Box3>) {
    if want.is_none() && held.reach.is_none() {
        return;
    }
    let Some(now) = game.reach() else {
        return;
    };
    // A box that isn't ours any more was made anew by the game: that one is its own now.
    let was = held
        .reach
        .filter(|(_, ours)| *ours == now)
        .map_or(now, |(was, _)| was);
    match want.filter(valid) {
        // An empty box (low over high) lets everything live: nothing to widen.
        Some(_) if !valid(&was) => held.reach = None,
        Some(more) => {
            let ours = union(&was, &more);
            if ours != now {
                game.set_reach(ours);
                game.log("far map: thrown and fired things live out to the declared maps");
            }
            held.reach = Some((was, ours));
        }
        None => {
            if was != now {
                game.set_reach(was);
                game.log("far map: the game's own reach for thrown and fired things is back");
            }
            held.reach = None;
        }
    }
}

/// The bounds watcher held at 0 while `keep_in`, or let go.
fn apply_keep_in(game: &mut impl Game, held: &mut Held, keep_in: bool) {
    if keep_in != held.kept_in {
        game.keep_in(keep_in);
        held.kept_in = keep_in;
    }
    if !keep_in {
        held.said_out = false;
    } else if let Some(out @ 1..=2) = game.out() {
        // Out before the guard went on, or there is no guard: told each frame then, from 1 on,
        // so the car they drive isn't changed for longer than that.
        game.back_in();
        if !std::mem::replace(&mut held.said_out, true) {
            game.log(&format!(
                "far map: out of the game's bounds (state {out}): told it the player is in"
            ));
        }
    }
}

/// One look: the game's values brought to what is wanted, or back.
pub(crate) fn apply(game: &mut impl Game, held: &mut Held, want: Want) {
    apply_reach(game, held, want.reach);
    apply_keep_in(game, held, want.keep_in);
}

/// What was changed, for the whole game run.
static HELD: Mutex<Held> = Mutex::new(Held::new());

/// Once a frame on the game's main thread, with the boxes the server declares (none: off the
/// server, or a server without far maps): the game's rules brought to them, or back.
pub fn step(image: &Image, declared: &[Box3]) {
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    if declared.is_empty() && !held.any() {
        return;
    }
    let Some(mut game) = live::Live::here(image) else {
        return;
    };
    let own = held.reach.map(|(was, _)| was).or_else(|| game.reach());
    apply(&mut game, &mut held, wanted(declared, own));
}

/// Whether anything of the game is still changed.
pub fn holds() -> bool {
    HELD.lock().unwrap_or_else(PoisonError::into_inner).any()
}

#[cfg(test)]
#[path = "far_world_tests.rs"]
mod tests;
