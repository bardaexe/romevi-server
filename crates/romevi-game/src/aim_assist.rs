// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's aim help on a server: how strong it is, how long its lock holds, and whether shots
//! that pass close are bent onto the target. (Which of the game's lock-on modes is in force is the
//! game's own to force, with `SET_PLAYER_TARGETING_MODE`.)
//!
//! Three functions of the game answer these, and nine calls to them are replaced:
//!
//! - the strength (`+0xE9F1F0`, 0.0 to 1.0, from the player's setting): all six callers;
//! - the time a player's own setting adds to the lock (`+0x3518D00`): its one caller;
//! - the preset in force (`+0x52E3B10`), only at the two places that go on to read its
//!   `EnableBulletBending` and nothing else of it.
//!
//! A part counts only once each of its calls is replaced; until then, and off a server, every call
//! gets the game's own answer. No setting and no data of the game is written. Read in the image's
//! code.

use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};

use crate::image::Image;

/// `() -> f32`: the strength.
pub const STRENGTH: u64 = 0xE9_F1F0;
/// `() -> block`: the data of the preset in force.
pub const PRESET: u64 = 0x52E_3B10;
/// `(ped) -> f32`: the seconds the player's setting adds to the lock.
pub const LOCK_TIME: u64 = 0x351_8D00;

/// The first bytes of the three, as read in the image.
const STRENGTH_BYTES: [u8; 12] = [
    0x48, 0x83, 0xEC, 0x28, 0xE8, 0x27, 0x00, 0x00, 0x00, 0x83, 0xF8, 0x03,
];
const PRESET_BYTES: [u8; 14] = [
    0x48, 0x83, 0xEC, 0x28, 0xE8, 0x27, 0x00, 0x00, 0x00, 0x83, 0xF8, 0x03, 0x75, 0x11,
];
const LOCK_TIME_BYTES: [u8; 10] = [0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x20];

/// The calls to each, and the distance (`rel32`) each `call` holds.
const STRENGTH_SITES: [(u64, i32); 6] = [
    (0xB_3B2E, 0xDE_B6BD),
    (0xC4_700D, 0x25_81DE),
    (0xE9_EFE8, 0x203),
    (0x422_B537, -0x338_C34C),
    (0x422_F2E6, -0x339_00FB),
    (0x422_FDB4, -0x339_0BC9),
];
const PRESET_SITES: [(u64, i32); 2] = [(0x252_81F2, 0x2DB_B919), (0x352_FA86, 0x1DB_4085)];
const LOCK_TIME_SITES: [(u64, i32); 1] = [(0x351_80E5, 0xC16)];

/// The bytes of a `call rel32`, and its first.
const CALL_BYTES: usize = 5;
const CALL: u8 = 0xE8;
/// What follows each of [`PRESET_SITES`]: `cmp byte [rax+7], 1`, the test of
/// `EnableBulletBending`.
const BENDING_TEST: [u8; 4] = [0x80, 0x78, 0x07, 0x01];
/// The bytes of a preset's data (`CTargettingDifficultyInfo`).
const PRESET_SIZE: usize = 1064;
/// The answer of [`install`] when the bytes above are others.
const OTHER_BYTES: i32 = -1;

/// The whole strength, in percent.
const WHOLE: f32 = 100.0;

/// Who says how much help there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Says {
    /// The player's own settings.
    Player,
    /// The player's own settings, their strength at this percent.
    Scaled(u8),
    /// No help.
    Off,
    /// This strength, in percent, for everyone.
    Preset(u8),
}

/// [`Says`] as one number: the kind in the high byte, the percent in the low one.
const KIND_SHIFT: u32 = 8;
const KIND_PLAYER: u16 = 0;
const KIND_SCALED: u16 = 1;
const KIND_OFF: u16 = 2;
const KIND_PRESET: u16 = 3;

impl Says {
    const fn packed(self) -> u16 {
        let (kind, percent) = match self {
            Self::Player => (KIND_PLAYER, 0),
            Self::Scaled(percent) => (KIND_SCALED, percent),
            Self::Off => (KIND_OFF, 0),
            Self::Preset(percent) => (KIND_PRESET, percent),
        };
        kind << KIND_SHIFT | percent as u16
    }

    const fn unpacked(packed: u16) -> Self {
        let percent = packed as u8;
        match packed >> KIND_SHIFT {
            KIND_SCALED => Self::Scaled(percent),
            KIND_OFF => Self::Off,
            KIND_PRESET => Self::Preset(percent),
            _ => Self::Player,
        }
    }

    /// The strength; `own` is the game's own answer, asked only when it counts.
    fn strength(self, own: impl FnOnce() -> f32) -> f32 {
        match self {
            Self::Player => own(),
            Self::Scaled(percent) => own() * f32::from(percent) / WHOLE,
            Self::Off => 0.0,
            Self::Preset(percent) => f32::from(percent) / WHOLE,
        }
    }

    /// What the player's setting adds to the lock: nothing where the server says how it is.
    fn lock_time(self, own: impl FnOnce() -> f32) -> f32 {
        match self {
            Self::Player | Self::Scaled(_) => own(),
            Self::Off | Self::Preset(_) => 0.0,
        }
    }

    /// Whether shots are bent as the game's preset says.
    fn bends(self) -> bool {
        self != Self::Off
    }
}

static SAYS: AtomicU16 = AtomicU16::new(Says::Player.packed());

/// One of the three functions: where it is in the running game, and whether all its calls are
/// replaced.
struct Replaced {
    at: AtomicU64,
    whole: AtomicBool,
}

impl Replaced {
    const fn new() -> Self {
        Self {
            at: AtomicU64::new(0),
            whole: AtomicBool::new(false),
        }
    }

    /// Who says for this function now.
    fn says(&self) -> Says {
        if self.whole.load(Ordering::Acquire) {
            Says::unpacked(SAYS.load(Ordering::Relaxed))
        } else {
            Says::Player
        }
    }
}

static STRENGTH_CALLS: Replaced = Replaced::new();
static PRESET_CALLS: Replaced = Replaced::new();
static LOCK_TIME_CALLS: Replaced = Replaced::new();

/// A preset's data with everything zero, `EnableBulletBending` among it.
#[repr(C, align(16))]
struct NoPreset([u8; PRESET_SIZE]);
static NO_PRESET: NoPreset = NoPreset([0; PRESET_SIZE]);

/// What the calls for the strength reach.
extern "C" fn strength() -> f32 {
    STRENGTH_CALLS.says().strength(|| {
        // SAFETY: set to the game's function, whose first bytes were checked, before a call was
        // replaced; asked on the thread the game asks on.
        unsafe {
            let own: unsafe extern "C" fn() -> f32 =
                std::mem::transmute(STRENGTH_CALLS.at.load(Ordering::Acquire) as usize);
            own()
        }
    })
}

/// What the two calls before a test of `EnableBulletBending` reach.
extern "C" fn preset() -> u64 {
    if !PRESET_CALLS.says().bends() {
        return NO_PRESET.0.as_ptr() as u64;
    }
    // SAFETY: as in `strength`.
    unsafe {
        let own: unsafe extern "C" fn() -> u64 =
            std::mem::transmute(PRESET_CALLS.at.load(Ordering::Acquire) as usize);
        own()
    }
}

/// What the call for the lock's added time reaches.
extern "C" fn lock_time(ped: u64) -> f32 {
    LOCK_TIME_CALLS.says().lock_time(|| {
        // SAFETY: as in `strength`, with the caller's argument.
        unsafe {
            let own: unsafe extern "C" fn(u64) -> f32 =
                std::mem::transmute(LOCK_TIME_CALLS.at.load(Ordering::Acquire) as usize);
            own(ped)
        }
    })
}

/// The bytes of a call that goes `rel` far.
fn call(rel: i32) -> [u8; CALL_BYTES] {
    let [first, second, third, fourth] = rel.to_le_bytes();
    [CALL, first, second, third, fourth]
}

/// Whether every call of `sites` is there as read.
fn as_read(image: &Image, sites: &[(u64, i32)]) -> bool {
    sites
        .iter()
        .all(|(site, rel)| image.read(image.at(*site)) == Some(call(*rel)))
}

/// Replace every call of `sites` to `target` by one to `replacement`; the part counts once all are.
/// The first answer of the runtime that is not 0, or -1 without asking it unless `known`.
fn replace(
    image: &Image,
    part: &Replaced,
    target: u64,
    sites: &[(u64, i32)],
    known: bool,
    replacement: *const (),
) -> i32 {
    if !known || !as_read(image, sites) {
        return OTHER_BYTES;
    }
    part.at.store(image.at(target), Ordering::Release);
    for (site, _) in sites {
        // SAFETY: the call at the site goes to the target, which was read just now and which the
        // runtime checks again; the replacement takes its arguments and gives its result.
        let code = unsafe {
            (image.host().replace)(image.at(*site), image.at(target), replacement as u64)
        };
        if code != 0 {
            return code;
        }
    }
    part.whole.store(true, Ordering::Release);
    0
}

/// Replace the calls, each part on its own, and say what came of each (0: in). Only while the
/// runtime is attaching the framework; once. A part whose functions or calls are not as read here
/// is left as the game has it.
pub fn install(image: &Image) -> [(&'static str, i32); 3] {
    let strength_known = image.read(image.at(STRENGTH)) == Some(STRENGTH_BYTES);
    let lock_time_known = image.read(image.at(LOCK_TIME)) == Some(LOCK_TIME_BYTES);
    let bending_known = image.read(image.at(PRESET)) == Some(PRESET_BYTES)
        && PRESET_SITES
            .iter()
            .all(|(site, _)| image.read(image.at(site + CALL_BYTES as u64)) == Some(BENDING_TEST));
    [
        (
            "strength",
            replace(
                image,
                &STRENGTH_CALLS,
                STRENGTH,
                &STRENGTH_SITES,
                strength_known,
                strength as *const (),
            ),
        ),
        (
            "lock time",
            replace(
                image,
                &LOCK_TIME_CALLS,
                LOCK_TIME,
                &LOCK_TIME_SITES,
                lock_time_known,
                lock_time as *const (),
            ),
        ),
        (
            "bullet bending",
            replace(
                image,
                &PRESET_CALLS,
                PRESET,
                &PRESET_SITES,
                bending_known,
                preset as *const (),
            ),
        ),
    ]
}

/// Which parts are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    pub strength: bool,
    pub lock_time: bool,
    pub bending: bool,
}

/// Which parts are in this game.
pub fn parts() -> Parts {
    let whole = |part: &Replaced| part.whole.load(Ordering::Acquire);
    Parts {
        strength: whole(&STRENGTH_CALLS),
        lock_time: whole(&LOCK_TIME_CALLS),
        bending: whole(&PRESET_CALLS),
    }
}

/// Who says from now on.
pub fn set(says: Says) {
    SAYS.store(says.packed(), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::code::file_bytes;

    /// Every call, with the function it goes to.
    fn sites() -> impl Iterator<Item = (u64, i32, u64)> {
        let to = |target| move |(site, rel): (u64, i32)| (site, rel, target);
        STRENGTH_SITES
            .into_iter()
            .map(to(STRENGTH))
            .chain(PRESET_SITES.into_iter().map(to(PRESET)))
            .chain(LOCK_TIME_SITES.into_iter().map(to(LOCK_TIME)))
    }

    #[test]
    fn each_word_gives_its_strength_lock_and_bending() {
        let own = 0.5;
        for (says, strength, lock_time, bends) in [
            (Says::Player, own, own, true),
            (Says::Scaled(40), 0.2, own, true),
            (Says::Scaled(0), 0.0, own, true),
            (Says::Off, 0.0, 0.0, false),
            (Says::Preset(50), 0.5, 0.0, true),
            (Says::Preset(100), 1.0, 0.0, true),
        ] {
            assert_eq!(says.strength(|| own), strength, "{says:?}");
            assert_eq!(says.lock_time(|| own), lock_time, "{says:?}");
            assert_eq!(says.bends(), bends, "{says:?}");
            assert_eq!(Says::unpacked(says.packed()), says);
        }
    }

    #[test]
    fn a_part_that_is_not_in_keeps_the_game_s_own_answer() {
        let part = Replaced::new();
        set(Says::Off);
        assert_eq!(part.says(), Says::Player);
        part.whole.store(true, Ordering::Release);
        assert_eq!(part.says(), Says::Off);
        set(Says::Player);
        assert_eq!(part.says(), Says::Player);
    }

    #[test]
    fn each_site_calls_its_function() {
        for (site, rel, target) in sites() {
            let next = site + CALL_BYTES as u64;
            assert_eq!(next.wrapping_add_signed(rel.into()), target, "+{site:#X}");
        }
    }

    /// Against the image file of the supported build: set `ROMEVI_GAME_IMAGE` to its path (skipped
    /// without it, as in CI).
    #[test]
    fn the_image_file_has_the_functions_and_their_calls() {
        let Some(path) = std::env::var_os("ROMEVI_GAME_IMAGE") else {
            eprintln!("ROMEVI_GAME_IMAGE is not set: the image file check is skipped");
            return;
        };
        let file = std::fs::read(&path).expect("the image file named by ROMEVI_GAME_IMAGE");
        let holds = |rva, bytes: &[u8]| {
            assert_eq!(
                file_bytes(&file, rva, bytes.len()),
                Some(bytes),
                "+{rva:#X}"
            );
        };
        holds(STRENGTH, &STRENGTH_BYTES);
        holds(PRESET, &PRESET_BYTES);
        holds(LOCK_TIME, &LOCK_TIME_BYTES);
        for (site, rel, _) in sites() {
            holds(site, &call(rel));
        }
        for (site, _) in PRESET_SITES {
            holds(site + CALL_BYTES as u64, &BENDING_TEST);
        }
    }
}
