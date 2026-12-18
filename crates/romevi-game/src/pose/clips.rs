// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/anim.rs` (`SLOTS`, `EVALUATE`, `NETWORK`, `COMPONENTS`, `MOST`, `GONE_MS`,
// `evaluated`, `hook`, `networks`, `main_component`, `capture`, `Drive`, `DRIVE_WINDOW_MS`).
// Changed by the ROME VI contributors, 2026: the vtable entries are written once at attach
// with `crate::callhook::write_slot`; the main thread reads with guarded reads; a clip is
// named by its dictionary and its own hash; playing a clip on a stand-in is the framework's
// (it has the natives); named constants; tests.

//! The clips a body plays: the local player's read to be sent, and a stand-in's held to the
//! time its player's game showed.
//!
//! A ped's animation runs in networks (class at [`NETWORK`]) under the animation components at
//! its entity's [`COMPONENTS`] (a network's `+0x98` is its component; the main ones at
//! `*(*(component + 0x18) + 0x78)` and under `component + 0x538`). A clip's instance (classes
//! whose vtables hold [`EVALUATE`] at [`SLOTS`]) keeps its network at `+0x38` and its record at
//! `+0x40`: the record's first word is the clip's definition (whose `+0x58` is the clip's key,
//! the dictionary's hash above the clip's), `+0x30` the clip's length and `+0x38`, `+0x3C` and
//! `+0x40` the time in it, in seconds. The game evaluates every instance each frame through
//! that entry; ours notes the local player's records, and writes a stand-in's clip time right
//! before the game uses it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

use crate::image::{HEAP, Image};

/// The two clip instance classes' vtable entries for their evaluation.
pub const SLOTS: [u64; 2] = [0x667_7CD8, 0x668_BB88];
/// The evaluation both entries hold in this build.
pub const EVALUATE: u64 = 0x4FB_AE10;
/// An animation network's vtable.
pub const NETWORK: u64 = 0x633_D070;
/// Where an entity keeps its animation components.
pub const COMPONENTS: [u64; 3] = [0xD8, 0x1D8, 0x7D8];
/// The most clips read of a body.
pub const MOST: usize = 3;
/// A record not evaluated for this long is gone.
const GONE: Duration = Duration::from_millis(250);
/// A stand-in's clip is held to its player's time for this long after the pose came.
pub const DRIVE_WINDOW: Duration = Duration::from_millis(501);
/// The most records of the local player's kept at once.
const MOST_RECORDS: usize = 256;
/// The longest clip believed, in seconds.
const LONGEST: f32 = 3600.0;
/// Where an instance keeps its network and its record.
const INSTANCE_NETWORK: u64 = 0x38;
const INSTANCE_RECORD: u64 = 0x40;
/// Where a network keeps its component.
const NETWORK_COMPONENT: u64 = 0x98;
/// Where a component keeps the two holders of its networks, and where they keep them.
const COMPONENT_MAIN: u64 = 0x18;
const COMPONENT_MORE: u64 = 0x538;
const HOLDER_NETWORK: u64 = 0x78;
const HOLDER_SECOND: u64 = 0xD0;
/// Where a record keeps its length and its time (three copies), and a definition its key.
const RECORD_LENGTH: u64 = 0x30;
const RECORD_TIMES: [u64; 3] = [0x38, 0x3C, 0x40];
const DEFINITION_KEY: u64 = 0x58;
/// The bits of the key above the clip's hash.
const DICTIONARY_SHIFT: u32 = 32;

/// A clip a body plays: its dictionary's and its own hash, the time in it and its length (s).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playing {
    pub dictionary: u32,
    pub clip: u32,
    pub time: f32,
    pub length: f32,
}

impl Playing {
    fn key(&self) -> u64 {
        key(self.dictionary, self.clip)
    }
}

/// A clip's key: its dictionary's hash above its own.
fn key(dictionary: u32, clip: u32) -> u64 {
    u64::from(dictionary) << DICTIONARY_SHIFT | u64::from(clip)
}

/// A clip a stand-in is held to: how far through it its player's body was (0 to 1) and how fast
/// it played (1: the clip's own speed). The length is the stand-in's own record's: the same clip
/// is as long in every game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub dictionary: u32,
    pub clip: u32,
    pub phase: f32,
    pub rate: f32,
}

/// A stand-in's clip held to its player's time.
#[derive(Clone, Copy, Debug)]
struct Drive {
    component: u64,
    held: Held,
    at: Instant,
}

/// The evaluation the entries held: what ours goes on to.
static ORIGINAL: AtomicU64 = AtomicU64::new(0);
/// The local player's networks: their records are noted.
static OWN: RwLock<Vec<u64>> = RwLock::new(Vec::new());
/// The local player's records and when each was last evaluated.
static SEEN: Mutex<Vec<(u64, Instant)>> = Mutex::new(Vec::new());
/// The stand-ins' clips held.
static DRIVES: RwLock<Vec<Drive>> = RwLock::new(Vec::new());
/// When each driven component's clip was last written: it still runs.
static WRITTEN: Mutex<Vec<(u64, Instant)>> = Mutex::new(Vec::new());

/// The entries written at attach; whether both were.
pub(super) fn install(image: &Image) -> bool {
    let evaluate = image.at(EVALUATE);
    if !SLOTS
        .iter()
        .all(|&slot| image.read_u64(image.at(slot)) == Some(evaluate))
    {
        return false;
    }
    ORIGINAL.store(evaluate, Ordering::Release);
    SLOTS.iter().all(|&slot| {
        // SAFETY: the vtable entry, checked to hold the evaluation; ours takes the same
        // arguments and goes on to it.
        unsafe {
            crate::callhook::write_slot(image.at(slot) as usize, evaluated as *const () as usize)
        }
        .is_ok()
    })
}

extern "system" fn evaluated(instance: u64, b: u64, c: u64, d: u64) -> u64 {
    let _ = std::panic::catch_unwind(|| {
        if super::enabled() {
            // SAFETY: the game's own instance, about to be evaluated.
            unsafe { observe(instance) };
        }
    });
    // SAFETY: the evaluation the entries held, with the arguments the game gave.
    let original: extern "system" fn(u64, u64, u64, u64) -> u64 =
        unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire) as usize) };
    original(instance, b, c, d)
}

/// The instance's record noted when it is the local player's, and its time written when a
/// stand-in's clip is held.
///
/// # Safety
/// `instance` is a clip instance the game is about to evaluate.
unsafe fn observe(instance: u64) {
    // SAFETY: the caller's promise: an instance holds its network and its record.
    let network = unsafe { *((instance + INSTANCE_NETWORK) as *const u64) };
    let record = instance + INSTANCE_RECORD;
    if OWN.read().is_ok_and(|own| own.contains(&network))
        && let Ok(mut seen) = SEEN.try_lock()
    {
        let now = Instant::now();
        if let Some(entry) = seen.iter_mut().find(|(at, _)| *at == record) {
            entry.1 = now;
        } else if seen.len() < MOST_RECORDS {
            seen.push((record, now));
        }
    }
    let Ok(drives) = DRIVES.read() else { return };
    if drives.is_empty() || !HEAP.contains(&network) {
        return;
    }
    // SAFETY: a live network keeps its component.
    let component = unsafe { *((network + NETWORK_COMPONENT) as *const u64) };
    let now = Instant::now();
    let Some(drive) = drives.iter().find(|drive| {
        drive.component == component && now.saturating_duration_since(drive.at) < DRIVE_WINDOW
    }) else {
        return;
    };
    // SAFETY: the record's first word is its definition.
    let definition = unsafe { *(record as *const u64) };
    let held = drive.held;
    // SAFETY: a definition keeps its key.
    if !HEAP.contains(&definition)
        || unsafe { *((definition + DEFINITION_KEY) as *const u64) }
            != key(held.dictionary, held.clip)
    {
        return;
    }
    // SAFETY: the record's length.
    let length = unsafe { *((record + RECORD_LENGTH) as *const f32) };
    if !(length > 0.0 && length < LONGEST) {
        return;
    }
    let time = time_now(&held, length, now.saturating_duration_since(drive.at));
    for at in RECORD_TIMES {
        // SAFETY: the record's time, which the game reads right after this.
        unsafe { *((record + at) as *mut f32) = time };
    }
    if let Ok(mut written) = WRITTEN.try_lock() {
        match written.iter_mut().find(|entry| entry.0 == component) {
            Some(entry) => entry.1 = now,
            None => written.push((component, now)),
        }
    }
}

/// Where a held clip of `length` seconds is `since` after it was at its phase, round again past
/// its end (either way).
pub fn time_now(held: &Held, length: f32, since: Duration) -> f32 {
    let time = held.phase * length + since.as_secs_f32() * held.rate;
    if length > 0.0 {
        time.rem_euclid(length)
    } else {
        time
    }
}

/// A word of the game's, read with a guarded read; 0 when unreadable.
fn read(image: &Image, at: u64) -> u64 {
    image.read_u64(at).unwrap_or(0)
}

/// The animation networks of the entity at `entity`.
pub fn networks(image: &Image, entity: u64) -> Vec<u64> {
    let network_class = image.at(NETWORK);
    let mut out = Vec::new();
    for slot in COMPONENTS {
        let component = read(image, entity + slot);
        if component == 0 {
            continue;
        }
        let main = read(image, component + COMPONENT_MAIN);
        let more = read(image, component + COMPONENT_MORE);
        let candidates = [
            read(image, main + HOLDER_NETWORK),
            read(image, more + HOLDER_NETWORK),
            read(image, more + HOLDER_SECOND),
        ];
        for network in candidates {
            if network != 0
                && read(image, network) == network_class
                && read(image, network + NETWORK_COMPONENT) == component
                && !out.contains(&network)
            {
                out.push(network);
            }
        }
    }
    out
}

/// The component a clip played on the entity at `entity` runs under.
pub fn main_component(image: &Image, entity: u64) -> Option<u64> {
    Some(read(image, entity + COMPONENTS[0])).filter(|&component| component != 0)
}

/// The clips the local player's body (the entity at `entity`) plays, at most [`MOST`], the
/// earliest in its clip first. Its networks are looked up anew each time: the game makes new
/// ones often.
pub fn capture(image: &Image, entity: u64) -> Vec<Playing> {
    if ORIGINAL.load(Ordering::Acquire) == 0 {
        return Vec::new();
    }
    if let Ok(mut own) = OWN.write() {
        *own = networks(image, entity);
    }
    let records: Vec<u64> = SEEN
        .lock()
        .map(|mut seen| {
            seen.retain(|entry| entry.1.elapsed() < GONE);
            seen.iter().map(|entry| entry.0).collect()
        })
        .unwrap_or_default();
    let mut clips: Vec<Playing> = Vec::new();
    for record in records {
        let Some(playing) = read_record(image, record) else {
            continue;
        };
        if !clips.iter().any(|clip| clip.key() == playing.key()) {
            clips.push(playing);
        }
    }
    clips.sort_by(|a, b| a.time.total_cmp(&b.time));
    clips.truncate(MOST);
    clips
}

/// A record's clip, with guarded reads; none when it is not one.
fn read_record(image: &Image, record: u64) -> Option<Playing> {
    let definition = image.read_u64(record)?;
    let length = f32::from_bits(image.read_u32(record + RECORD_LENGTH)?);
    let time = f32::from_bits(image.read_u32(record + RECORD_TIMES[0])?);
    let key = image.read_u64(definition + DEFINITION_KEY)?;
    let believable =
        key != 0 && length > 0.0 && length < LONGEST && (0.0..=length + 1.0).contains(&time);
    believable.then_some(Playing {
        dictionary: (key >> DICTIONARY_SHIFT) as u32,
        clip: key as u32,
        time,
        length,
    })
}

/// Hold the clip under `component` to `held`, which its player's game showed at `at`.
pub fn drive(component: u64, held: Held, at: Instant) {
    if let Ok(mut drives) = DRIVES.write() {
        drives.retain(|drive| drive.component != component);
        drives.push(Drive {
            component,
            held,
            at,
        });
    }
}

/// Stop holding the clip under `component`.
pub fn release(component: u64) {
    if let Ok(mut drives) = DRIVES.write() {
        drives.retain(|drive| drive.component != component);
    }
}

/// Whether the game still runs the clip held under `component` (its time was written lately).
pub fn running(component: u64, now: Instant) -> bool {
    WRITTEN.lock().is_ok_and(|written| {
        written.iter().any(|entry| {
            entry.0 == component && now.saturating_duration_since(entry.1) < DRIVE_WINDOW
        })
    })
}

/// Holds past their window, and old notes, forgotten.
pub fn tidy(now: Instant) {
    if let Ok(mut drives) = DRIVES.try_write() {
        drives.retain(|drive| now.saturating_duration_since(drive.at) < DRIVE_WINDOW);
    }
    if let Ok(mut written) = WRITTEN.try_lock() {
        written.retain(|entry| now.saturating_duration_since(entry.1) < DRIVE_WINDOW);
    }
}

/// Whether the entries were written.
pub fn installed() -> bool {
    ORIGINAL.load(Ordering::Acquire) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELD: Held = Held {
        dictionary: 1,
        clip: 2,
        phase: 0.25,
        rate: 1.0,
    };

    #[test]
    fn a_clip_goes_on_from_its_phase_and_round_again() {
        assert_eq!(key(1, 2), 0x1_0000_0002);
        assert_eq!(time_now(&HELD, 2.0, Duration::from_millis(500)), 1.0);
        assert_eq!(time_now(&HELD, 2.0, Duration::from_millis(2000)), 0.5);
        let back = Held { rate: -1.0, ..HELD };
        assert_eq!(time_now(&back, 2.0, Duration::from_millis(1000)), 1.5);
        assert_eq!(time_now(&HELD, 0.0, Duration::from_secs(3)), 3.0);
    }

    #[test]
    fn a_held_clip_is_let_go_after_its_window() {
        let now = Instant::now();
        drive(0x5000, HELD, now);
        assert_eq!(DRIVES.read().unwrap().len(), 1);
        tidy(now + DRIVE_WINDOW);
        assert!(DRIVES.read().unwrap().is_empty());
        drive(0x5000, HELD, now);
        release(0x5000);
        assert!(DRIVES.read().unwrap().is_empty());
        assert!(!running(0x5000, now));
    }
}
