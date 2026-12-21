// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own population refused where it is made, an experiment behind the developer
//! switch `ROMEVI_POPULATION_AT_SOURCE` (off: nothing here is patched).
//!
//! Both creators of the game's population have a "cannot be made now" path that returns null
//! and that their callers take every day (a model not loaded, a full pool). Answering "not now"
//! there uses the game's own path: nothing is created, and nothing has to be deleted. Static
//! analysis of build 1.0.2.1:
//!
//! - **Peds:** the creator `fn(params, queued: bool) -> ped` ([`PED_CREATOR`], first bytes
//!   `56 57 53 48 83 EC 40 8B 79 0C 48 89 CE 89 D3`; its first step loads the model,
//!   `+0x5F30E0([params+0xC])`, and returns null when it cannot) has two direct callers and no
//!   address taken ([`PED_CREATOR_CALLS`]: in `+0xC638F0` with `dl = 1`, the queue; in
//!   `+0x23639A0` with `edx = 0`, at once). Both handle null. Its params hold the place as a
//!   matrix at `+0x10`, the position row at [`field::PED_POSITION`] (`+0xB4A36F` to `+0xB4A3D9`
//!   store it to the entity), and, **not proven statically**, the population type at
//!   [`field::PED_POPULATION`]: every ped let through is read back and compared, and peds are
//!   refused only once that comparison held ([`peds_proven`]).
//! - **Vehicles:** the creator `fn(params) -> vehicle` (`+0x2363CB0`, first bytes
//!   `56 48 83 EC 20 48 89 CE E8 D3 FF FF FF 84 C0 74 4C`) first calls "may be made"
//!   ([`VEHICLE_MAY_BE_MADE`]: model checks in `+0x2363BA0`, then room in the pool
//!   `+0x2363C40`) at [`VEHICLE_MAY_BE_MADE_CALL`] and returns null when it says no. Its params
//!   hold the population type at [`field::VEHICLE_POPULATION`] (`+0xF3DEB6`:
//!   `mov eax, [params+0x638]; and eax, 0xF`, merged into the entity's population word) and the
//!   position row of its matrix at [`field::VEHICLE_POSITION`] (`+0xF3EF83` to `+0xF3EFF1`).
//!
//! The framework sets the [`Rule`] ([`set_rule`]); the hooks read the params with guarded
//! reads, decide under a short lock, never call the game while holding it, and let the call
//! through on a panic. Every call is counted ([`tally`]).

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::hooks::decode::Memory;
use crate::image::Image;
use crate::player::{POSE_LEN, decode};
use crate::pools;

/// The ped creator, `fn(params, queued: bool) -> ped`.
pub const PED_CREATOR: u64 = 0xDC_3F60;
/// Its two direct calls (`callers.py`: the only two; `ripxref.py`: no address of it taken).
pub const PED_CREATOR_CALLS: [u64; 2] = [0xC6_3992, 0x236_39AC];
/// The bytes at each of [`PED_CREATOR_CALLS`]: `call rel32` to [`PED_CREATOR`].
pub const PED_CREATOR_CALL_BYTES: [[u8; 5]; 2] = [
    [0xE8, 0xC9, 0x05, 0x16, 0x00],
    [0xE8, 0xAF, 0x05, 0xA6, 0xFE],
];
/// The vehicle creator's "may be made" check, `fn(params) -> bool`.
pub const VEHICLE_MAY_BE_MADE: u64 = 0x236_3C90;
/// Its call, the vehicle creator's first step (its one direct caller is `+0xC2FA66`, no
/// address taken).
pub const VEHICLE_MAY_BE_MADE_CALL: u64 = 0x236_3CB8;
/// The bytes at [`VEHICLE_MAY_BE_MADE_CALL`]: `call rel32` to [`VEHICLE_MAY_BE_MADE`].
pub const VEHICLE_MAY_BE_MADE_BYTES: [u8; 5] = [0xE8, 0xD3, 0xFF, 0xFF, 0xFF];

/// Fields of the creators' params.
pub mod field {
    /// A ped's population type (u32; not proven statically, see [`super::peds_proven`]).
    pub const PED_POPULATION: u64 = 0x04;
    /// A ped's position, the last row of its matrix at `+0x10`.
    pub const PED_POSITION: u64 = 0x40;
    /// A vehicle's population type (u32, the low four bits).
    pub const VEHICLE_POPULATION: u64 = 0x638;
    /// A vehicle's position, the last row of its matrix at `+0x650`.
    pub const VEHICLE_POSITION: u64 = 0x680;
}

/// The population type's bits in a params field (`and eax, 0xF` at `+0xF3DEB6`).
const POPULATION_BITS: u32 = 0xF;
/// Population types there are (four bits).
pub const TYPES: usize = 16;
/// The peds' types refused: the game's own population ([`pools::ambient`]).
pub const REFUSED_PED_TYPES: std::ops::RangeInclusive<u8> = 2..=5;
/// The vehicles' types refused. The lead this came from reports that a refused car of the map's
/// parked-car generators (types 4 and 5) leaves its far-away stand-in on screen, a white car
/// without texture, so those stay with the streets' sweep until the probe shows otherwise. The
/// experiment's dial.
pub const REFUSED_VEHICLE_TYPES: [u8; 2] = [2, 3];
/// Peds read back before the ped's population field counts as proven.
pub const PEDS_TO_PROVE: u32 = 50;
/// How far a ped made may stand from its params' position and still be where it was asked,
/// in metres (the game may put it on the ground).
pub const PLACE_TOLERANCE: f32 = 2.0;

/// What the framework asks of the hooks. The default refuses nothing (it only counts).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rule {
    /// False: count only.
    pub refuse: bool,
    /// The routing bucket has no population, or the owner set the density to 0, by kind.
    pub peds_off: bool,
    pub vehicles_off: bool,
    /// The streets' cells of this game and their size; none: no rule by place.
    pub cells: Option<(f32, BTreeSet<(i32, i32)>)>,
}

/// Whether `rule` refuses a population entity of type `population` at `position`: only when
/// it refuses at all, the type is refused for its kind, and either the kind is off or the
/// position's cell is not this game's.
pub fn refuses(rule: &Rule, vehicle: bool, population: u8, position: [f32; 3]) -> bool {
    if !rule.refuse {
        return false;
    }
    let (refused_type, off) = if vehicle {
        (
            REFUSED_VEHICLE_TYPES.contains(&population),
            rule.vehicles_off,
        )
    } else {
        (REFUSED_PED_TYPES.contains(&population), rule.peds_off)
    };
    if !refused_type {
        return false;
    }
    off || rule.cells.as_ref().is_some_and(|(size, cells)| {
        let cell = (
            (position[0] / size).floor() as i32,
            (position[1] / size).floor() as i32,
        );
        !cells.contains(&cell)
    })
}

/// Whether the peds' population field proved itself: enough peds read back, none whose own
/// type differed from the params'.
pub fn peds_proven(checked: u32, mismatches: u32) -> bool {
    checked >= PEDS_TO_PROVE && mismatches == 0
}

/// The kinds counted, as the counters' first index.
const PEDS: usize = 0;
const VEHICLES: usize = 1;

/// What the hooks did since the process started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// By kind ([`Tally::peds`], [`Tally::vehicles`]) and population type: let through.
    pub made: [[u32; TYPES]; 2],
    /// Refused.
    pub refused: [[u32; TYPES]; 2],
    /// Peds let through and read back, and those whose own population type or place differed
    /// from their params'.
    pub peds_checked: u32,
    pub ped_type_mismatch: u32,
    pub ped_place_mismatch: u32,
}

impl Tally {
    pub const PEDS: usize = PEDS;
    pub const VEHICLES: usize = VEHICLES;
}

static MADE: [[AtomicU32; TYPES]; 2] = [const { [const { AtomicU32::new(0) }; TYPES] }; 2];
static REFUSED: [[AtomicU32; TYPES]; 2] = [const { [const { AtomicU32::new(0) }; TYPES] }; 2];
static PEDS_CHECKED: AtomicU32 = AtomicU32::new(0);
static PED_TYPE_MISMATCH: AtomicU32 = AtomicU32::new(0);
static PED_PLACE_MISMATCH: AtomicU32 = AtomicU32::new(0);
/// The rule the hooks follow.
static RULE: Mutex<Rule> = Mutex::new(Rule {
    refuse: false,
    peds_off: false,
    vehicles_off: false,
    cells: None,
});
/// Whether each kind's every call was replaced: a kind with a refused site is only passed on.
static PEDS_FILTERED: AtomicBool = AtomicBool::new(false);
static VEHICLES_FILTERED: AtomicBool = AtomicBool::new(false);
static PED_CREATOR_AT: AtomicU64 = AtomicU64::new(0);
static MAY_BE_MADE_AT: AtomicU64 = AtomicU64::new(0);
static INSTALLED: OnceLock<()> = OnceLock::new();

/// What the hooks did since the process started.
pub fn tally() -> Tally {
    let read = |counters: &[[AtomicU32; TYPES]; 2]| {
        counters
            .each_ref()
            .map(|kind| kind.each_ref().map(|c| c.load(Ordering::Relaxed)))
    };
    Tally {
        made: read(&MADE),
        refused: read(&REFUSED),
        peds_checked: PEDS_CHECKED.load(Ordering::Relaxed),
        ped_type_mismatch: PED_TYPE_MISMATCH.load(Ordering::Relaxed),
        ped_place_mismatch: PED_PLACE_MISMATCH.load(Ordering::Relaxed),
    }
}

/// The rule the hooks follow from now on. Do not call into the game while giving it.
pub fn set_rule(rule: Rule) {
    if let Ok(mut held) = RULE.lock() {
        *held = rule;
    }
}

/// What [`install`] replaced, and the sites the runtime (or the byte check) refused, with its
/// answer (-1: the bytes there were not the expected call).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub peds: bool,
    pub vehicles: bool,
    pub refused: Vec<(&'static str, u64, i32)>,
}

/// Replace the three calls. Only while the runtime is attaching the framework; once (a second
/// call reports nothing replaced). A kind with any refused site stays unfiltered.
pub fn install(image: &Image) -> Report {
    let mut report = Report::default();
    if INSTALLED.set(()).is_err() {
        return report;
    }
    PED_CREATOR_AT.store(image.at(PED_CREATOR), Ordering::Release);
    MAY_BE_MADE_AT.store(image.at(VEHICLE_MAY_BE_MADE), Ordering::Release);
    let mut peds = true;
    for (site, bytes) in PED_CREATOR_CALLS.into_iter().zip(PED_CREATOR_CALL_BYTES) {
        let code = replace(image, site, bytes, PED_CREATOR, ped as *const () as u64);
        if code != 0 {
            peds = false;
            report.refused.push(("ped creator", site, code));
        }
    }
    let vehicles = match replace(
        image,
        VEHICLE_MAY_BE_MADE_CALL,
        VEHICLE_MAY_BE_MADE_BYTES,
        VEHICLE_MAY_BE_MADE,
        vehicle_may_be_made as *const () as u64,
    ) {
        0 => true,
        code => {
            report
                .refused
                .push(("vehicle may be made", VEHICLE_MAY_BE_MADE_CALL, code));
            false
        }
    };
    PEDS_FILTERED.store(peds, Ordering::Release);
    VEHICLES_FILTERED.store(vehicles, Ordering::Release);
    report.peds = peds;
    report.vehicles = vehicles;
    report
}

/// One call replaced, when its bytes are the expected call: the runtime's answer, or -1.
fn replace(image: &Image, site: u64, bytes: [u8; 5], target: u64, replacement: u64) -> i32 {
    if image.read::<5>(image.at(site)) != Some(bytes) {
        return -1;
    }
    let host = image.host();
    // SAFETY: the runtime checks the call at `site` goes to `target`; each replacement has the
    // target's arguments and result and calls it unless the rule refuses.
    unsafe { (host.replace)(image.at(site), image.at(target), replacement) }
}

/// A params field's population type.
fn population_at(memory: &impl Memory, address: u64) -> Option<u8> {
    memory
        .u32(address)
        .map(|word| (word & POPULATION_BITS) as u8)
}

/// The population type of the entity of these params, with [`REFUSED_FLAG`] set when the rule
/// refuses it; none when they cannot be read (the call is then passed on, uncounted).
fn decide(memory: &impl Memory, rule: &Mutex<Rule>, params: u64, vehicle: bool) -> Option<u8> {
    let (population, position) = if vehicle {
        (field::VEHICLE_POPULATION, field::VEHICLE_POSITION)
    } else {
        (field::PED_POPULATION, field::PED_POSITION)
    };
    let population = population_at(memory, params + population)?;
    let position = memory.vec3(params + position)?;
    let refused = rule
        .lock()
        .is_ok_and(|rule| refuses(&rule, vehicle, population, position));
    Some(population | if refused { REFUSED_FLAG } else { 0 })
}

/// Set in [`decide`]'s answer when the rule refuses.
const REFUSED_FLAG: u8 = 0x80;

fn count(counters: &[[AtomicU32; TYPES]; 2], kind: usize, population: u8) {
    counters[kind][usize::from(population) % TYPES].fetch_add(1, Ordering::Relaxed);
}

/// A ped made, read back against its params: its own population type and place.
fn check_ped(memory: &impl Memory, params: u64, ped: u64) {
    let asked = population_at(memory, params + field::PED_POPULATION);
    let own = memory
        .u32(ped + pools::field::POPULATION)
        .map(pools::population);
    let (Some(asked), Some(own)) = (asked, own) else {
        return;
    };
    PEDS_CHECKED.fetch_add(1, Ordering::Relaxed);
    if asked != own {
        PED_TYPE_MISMATCH.fetch_add(1, Ordering::Relaxed);
    }
    let asked_at = memory.vec3(params + field::PED_POSITION);
    let pose = memory.bytes::<POSE_LEN>(ped + pools::field::POSE);
    if let (Some(asked_at), Some(pose)) = (asked_at, pose.as_ref().and_then(decode)) {
        let off = (0..3)
            .map(|i| (asked_at[i] - pose.position[i]).powi(2))
            .sum::<f32>();
        if off.sqrt() > PLACE_TOLERANCE {
            PED_PLACE_MISMATCH.fetch_add(1, Ordering::Relaxed);
        }
    }
}

type PedCreator = unsafe extern "C" fn(u64, u64) -> u64;
type MayBeMade = unsafe extern "C" fn(u64) -> u8;

/// Replaces the ped creator at its two calls: null (the game's "not now") when refused, else
/// the creator's ped, read back.
extern "C" fn ped(params: u64, queued: u64) -> u64 {
    let decided = Image::get()
        .filter(|_| PEDS_FILTERED.load(Ordering::Acquire))
        .and_then(|image| {
            std::panic::catch_unwind(|| decide(image, &RULE, params, false))
                .ok()
                .flatten()
        });
    if let Some(decided) = decided
        && decided & REFUSED_FLAG != 0
        && peds_proven(
            PEDS_CHECKED.load(Ordering::Relaxed),
            PED_TYPE_MISMATCH.load(Ordering::Relaxed),
        )
    {
        count(&REFUSED, PEDS, decided & !REFUSED_FLAG);
        return 0;
    }
    let creator = PED_CREATOR_AT.load(Ordering::Acquire);
    // SAFETY: the game's creator, stored before the calls were replaced, with the caller's own
    // arguments.
    let made = unsafe {
        let creator: PedCreator = std::mem::transmute(creator as usize);
        creator(params, queued)
    };
    if made != 0
        && let Some(decided) = decided
        && let Some(image) = Image::get()
    {
        count(&MADE, PEDS, decided & !REFUSED_FLAG);
        let _ = std::panic::catch_unwind(|| check_ped(image, params, made));
    }
    made
}

/// Replaces "may be made" in the vehicle creator: false (the game's "not now") when refused,
/// else the game's own answer.
extern "C" fn vehicle_may_be_made(params: u64) -> u8 {
    let decided = Image::get()
        .filter(|_| VEHICLES_FILTERED.load(Ordering::Acquire))
        .and_then(|image| {
            std::panic::catch_unwind(|| decide(image, &RULE, params, true))
                .ok()
                .flatten()
        });
    if let Some(decided) = decided
        && decided & REFUSED_FLAG != 0
    {
        count(&REFUSED, VEHICLES, decided & !REFUSED_FLAG);
        return 0;
    }
    let check = MAY_BE_MADE_AT.load(Ordering::Acquire);
    // SAFETY: the game's check, stored before the call was replaced, with the caller's params.
    let answer = unsafe {
        let check: MayBeMade = std::mem::transmute(check as usize);
        check(params)
    };
    if answer != 0
        && let Some(decided) = decided
    {
        count(&MADE, VEHICLES, decided & !REFUSED_FLAG);
    }
    answer
}

#[cfg(test)]
#[path = "population_tests.rs"]
mod tests;
